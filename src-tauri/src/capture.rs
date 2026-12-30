use anyhow::{bail, ensure, Context, Result};
use image::{imageops, RgbaImage};
use serde::{Deserialize, Serialize};
use std::{thread, time::Duration};
use tauri::AppHandle;
use xcap::{Monitor, Window};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    const SCREEN: Self = Self {
        x: 0.,
        y: 0.,
        w: 1.,
        h: 1.,
    };
    fn intersect(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let w = (self.x + self.w).min(other.x + other.w) - x;
        let h = (self.y + self.h).min(other.y + other.h) - y;
        (w > 0. && h > 0.).then_some(Self { x, y, w, h })
    }

    fn subtract(self, cover: Self, pieces: &mut Vec<Self>) -> Option<Self> {
        let Some(i) = self.intersect(cover) else {
            pieces.push(self);
            return None;
        };
        for r in [
            Self {
                h: i.y - self.y,
                ..self
            },
            Self {
                y: i.y + i.h,
                h: self.y + self.h - i.y - i.h,
                ..self
            },
            Self {
                x: self.x,
                w: i.x - self.x,
                ..i
            },
            Self {
                x: i.x + i.w,
                w: self.x + self.w - i.x - i.w,
                ..i
            },
        ] {
            if r.w > 0. && r.h > 0. {
                pieces.push(r);
            }
        }
        Some(i)
    }
}

#[derive(Clone, Serialize)]
pub struct Target {
    id: u32,
    #[serde(skip)]
    pid: u32,
    #[serde(skip)]
    clipped: bool,
    title: String,
    app: String,
    rect: Rect,
}

#[derive(Clone, Serialize)]
pub struct FrameInfo {
    pub mac: bool,
    windows: Vec<Target>,
    width: u32,
    height: u32,
}

pub struct Frame {
    pub info: FrameInfo,
    pub monitor: tauri::Monitor,
    #[cfg(not(target_os = "macos"))]
    pixels: RgbaImage,
    pub preview: Vec<u8>,
}

pub struct Shot {
    pub pixels: RgbaImage,
    pub title: String,
    pub app: String,
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum Selection {
    Screen,
    Region { rect: Rect },
    Window { id: u32 },
    Freeform { points: Vec<Point> },
}

impl Selection {
    pub fn mode(&self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Region { .. } => "region",
            Self::Window { .. } => "window",
            Self::Freeform { .. } => "freeform",
        }
    }
}

pub fn pointer_monitor(app: &AppHandle) -> Result<tauri::Monitor> {
    let point = app.cursor_position()?;
    // On macOS Tao reports the cursor in primary-display pixels, while Quartz hit-tests in points.
    let scale = if cfg!(target_os = "macos") {
        app.primary_monitor()?.map_or(1., |m| m.scale_factor())
    } else {
        1.
    };
    app.monitor_from_point(point.x / scale, point.y / scale)?
        .or(app.primary_monitor()?)
        .context("화면을 찾을 수 없습니다.")
}

pub fn wait_for_desktop() {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "dwmapi")]
        extern "system" {
            fn DwmFlush() -> i32;
        }
        // Wait for the compositor after the window thread has processed the hide requests.
        if unsafe { DwmFlush() } >= 0 {
            return;
        }
    }
    thread::sleep(Duration::from_millis(170));
}

#[cfg(target_os = "macos")]
fn mac_png(selector: String) -> Result<Vec<u8>> {
    // Use the system capture tool on modern macOS, including systems that disable CGWindowListCreateImage.
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("frame.png");
    let status = std::process::Command::new("/usr/sbin/screencapture")
        .args(["-x", "-o", "-t", "png", &selector])
        .arg(&path)
        .status()?;
    ensure!(
        status.success() && path.is_file(),
        "시스템 설정 → 개인정보 보호 및 보안에서 화면 기록 권한을 허용한 뒤 다시 시도하세요."
    );
    Ok(std::fs::read(path)?)
}

#[cfg(target_os = "macos")]
fn check_permission() -> Result<()> {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }
    // These Quartz functions take no pointers and only query/request the app's capture permission.
    ensure!(unsafe { CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess() },
            "시스템 설정 → 개인정보 보호 및 보안 → 화면 및 시스템 오디오 기록에서 Captr를 허용하고 앱을 다시 여세요.");
    Ok(())
}

fn target(window: &Window, desktop: Rect) -> Option<Target> {
    let pid = window.pid().unwrap_or(0);
    if pid == std::process::id() || window.is_minimized().unwrap_or(false) {
        return None;
    }
    let bounds = Rect {
        x: window.x().ok()? as f64,
        y: window.y().ok()? as f64,
        w: window.width().ok()? as f64,
        h: window.height().ok()? as f64,
    };
    let r = desktop.intersect(bounds)?;
    Some(Target {
        id: window.id().ok()?,
        pid,
        clipped: r.w < bounds.w || r.h < bounds.h,
        title: window.title().unwrap_or_default(),
        app: window.app_name().unwrap_or_default(),
        rect: Rect {
            x: (r.x - desktop.x) / desktop.w,
            y: (r.y - desktop.y) / desktop.h,
            w: r.w / desktop.w,
            h: r.h / desktop.h,
        },
    })
}

fn encode_preview(pixels: &RgbaImage) -> Result<Vec<u8>> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::{ExtendedColorType, ImageEncoder};

    // The picker covers the monitor at native resolution. Keep single-pixel
    // strokes intact and avoid adaptive filtering on the capture hot path.
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, FilterType::Sub)
        .write_image(pixels, pixels.width(), pixels.height(), ExtendedColorType::Rgba8)?;
    Ok(bytes)
}

#[cfg(target_os = "linux")]
pub fn is_wayland() -> bool {
    std::env::var("XDG_SESSION_TYPE").is_ok_and(|kind| kind == "wayland")
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

impl Frame {
    pub fn grab_all(monitors: Vec<tauri::Monitor>) -> Result<Vec<Self>> {
        #[cfg(target_os = "macos")]
        check_permission()?;
        let windows = Window::all().unwrap_or_default();
        #[cfg(target_os = "macos")]
        return monitors.into_iter().map(|monitor| Self::grab(monitor, &windows)).collect();
        #[cfg(not(target_os = "macos"))]
        thread::scope(|scope| {
            let mut previews = Vec::with_capacity(monitors.len());
            for monitor in monitors {
                let frame = Self::grab(monitor, &windows)?;
                previews.push(scope.spawn(move || frame.with_preview()));
            }
            previews
                .into_iter()
                .map(|preview| {
                    preview
                        .join()
                        .map_err(|_| anyhow::anyhow!("캡처 미리보기를 만들 수 없습니다."))?
                })
                .collect()
        })
    }

    fn grab(monitor: tauri::Monitor, windows: &[Window]) -> Result<Self> {
        let scale = if cfg!(target_os = "macos") {
            monitor.scale_factor()
        } else {
            1.
        };
        let x = (monitor.position().x as f64 + monitor.size().width as f64 / 2.) / scale;
        let y = (monitor.position().y as f64 + monitor.size().height as f64 / 2.) / scale;
        let source = Monitor::from_point(x as i32, y as i32)?;
        let desktop = Rect {
            x: source.x()? as f64,
            y: source.y()? as f64,
            w: source.width()? as f64,
            h: source.height()? as f64,
        };
        let windows = windows.iter().filter_map(|w| target(w, desktop)).collect();
        #[cfg(target_os = "macos")]
        let preview = mac_png(format!(
            "-R{},{},{},{}",
            desktop.x, desktop.y, desktop.w, desktop.h
        ))?;
        #[cfg(not(target_os = "macos"))]
        let pixels = source
            .capture_image()
            .map_err(|error| {
                #[cfg(target_os = "linux")]
                if is_wayland() {
                    eprintln!("Wayland capture failed: {error}");
                    return anyhow::anyhow!(
                        "화면 캡처 권한이 없어요. README의 Linux 안내에서 권한을 다시 켜는 방법을 확인하세요."
                    );
                }
                anyhow::Error::new(error)
                    .context("화면을 읽을 수 없습니다. 화면 캡처 권한을 확인하세요.")
            })?;
        #[cfg(target_os = "macos")]
        let (width, height) = image::ImageReader::with_format(
            std::io::Cursor::new(&preview), image::ImageFormat::Png,
        ).into_dimensions()?;
        #[cfg(not(target_os = "macos"))]
        let (width, height) = pixels.dimensions();
        ensure!(width > 0 && height > 0, "빈 화면이 반환되었습니다.");
        let info = FrameInfo {
            mac: cfg!(target_os = "macos"),
            windows,
            width,
            height,
        };
        Ok(Self {
            #[cfg(not(target_os = "macos"))]
            pixels,
            monitor,
            info,
            #[cfg(target_os = "macos")]
            preview,
            #[cfg(not(target_os = "macos"))]
            preview: Vec::new(),
        })
    }

    #[cfg(not(target_os = "macos"))]
    fn with_preview(mut self) -> Result<Self> {
        self.preview = encode_preview(&self.pixels)?;
        Ok(self)
    }

    fn take_window(&self, id: u32) -> Result<Shot> {
        let index = self
            .info
            .windows
            .iter()
            .position(|t| t.id == id)
            .context("창을 다시 선택하세요.")?;
        let target = &self.info.windows[index];
        let r = target.rect;
        let covered = self.info.windows[..index]
            .iter()
            .any(|w| w.rect.intersect(r).is_some());
        let pixels = if !covered && !target.clipped {
            // An exposed window is already in the frozen frame. Re-reading a compositor surface
            // just after hiding the picker can otherwise produce a blank or different frame.
            let (sw, sh) = (self.info.width as f64, self.info.height as f64);
            let (x, y) = ((r.x * sw).round() as u32, (r.y * sh).round() as u32);
            let (right, bottom) = (
                ((r.x + r.w) * sw).round() as u32,
                ((r.y + r.h) * sh).round() as u32,
            );
            ensure!(right > x && bottom > y, "창 크기를 확인할 수 없습니다.");
            #[cfg(target_os = "macos")]
            let source = &image::load_from_memory(&self.preview)?.into_rgba8();
            #[cfg(not(target_os = "macos"))]
            let source = &self.pixels;
            imageops::crop_imm(source, x, y, right - x, bottom - y).to_image()
        } else {
            let window = Window::all()?
                .into_iter()
                .find(|w| w.id().ok() == Some(id) && w.pid().unwrap_or(0) == target.pid)
                .context("선택한 창이 닫혔습니다.")?;
            #[cfg(target_os = "macos")]
            let image = image::load_from_memory(&mac_png(format!("-l{}", window.id()?))?)?.into_rgba8();
            #[cfg(not(target_os = "macos"))]
            let image = window
                .capture_image()
                .context("선택한 창을 읽을 수 없습니다.")?;
            image
        };
        Ok(Shot {
            pixels,
            title: target.title.clone(),
            app: target.app.clone(),
        })
    }

    pub fn finish(self, selection: Selection) -> Result<Shot> {
        let (rect, polygon) = match selection {
            Selection::Window { id } => return self.take_window(id),
            Selection::Screen => (Rect::SCREEN, None),
            Selection::Region { rect } => {
                ensure!(
                    [rect.x, rect.y, rect.w, rect.h]
                        .iter()
                        .all(|v| v.is_finite()),
                    "영역 좌표가 잘못되었습니다."
                );
                (
                    Rect::SCREEN
                        .intersect(rect)
                        .context("영역을 드래그하세요.")?,
                    None,
                )
            }
            Selection::Freeform { points } => {
                ensure!(
                    (3..=16384).contains(&points.len()),
                    "자유형 영역을 다시 그려 주세요."
                );
                ensure!(
                    points
                        .iter()
                        .all(|p| (0.0..=1.).contains(&p.x) && (0.0..=1.).contains(&p.y)),
                    "자유형 좌표가 잘못되었습니다."
                );
                let x = points.iter().map(|p| p.x).fold(1., f64::min);
                let y = points.iter().map(|p| p.y).fold(1., f64::min);
                let right = points.iter().map(|p| p.x).fold(0., f64::max);
                let bottom = points.iter().map(|p| p.y).fold(0., f64::max);
                (
                    Rect {
                        x,
                        y,
                        w: right - x,
                        h: bottom - y,
                    },
                    Some(points),
                )
            }
        };
        let (width, height) = (self.info.width, self.info.height);
        let (x, y, w, h) = crop(rect, width, height);
        ensure!(w > 0 && h > 0, "영역을 드래그하세요.");
        #[cfg(target_os = "macos")]
        let source = image::load_from_memory(&self.preview)?.into_rgba8();
        #[cfg(not(target_os = "macos"))]
        let source = self.pixels;
        let mut pixels = if (x, y, w, h) == (0, 0, width, height) {
            source
        } else {
            imageops::crop_imm(&source, x, y, w, h).to_image()
        };
        if let Some(ref points) = polygon {
            mask_polygon(&mut pixels, points, x, y, width, height)?;
        }
        let visible_area = |r: Rect| {
            if polygon.is_none() {
                return r.w * r.h;
            }
            // For freeform captures count only selected pixel centers in this exposed rectangle.
            let to_crop = |v: f64, scale: u32, origin: u32, limit: u32| {
                (((v * scale as f64 - 0.5).ceil() as i64 - origin as i64).clamp(0, limit as i64))
                    as u32
            };
            let left = to_crop(r.x, width, x, w);
            let right = to_crop(r.x + r.w, width, x, w);
            let top = to_crop(r.y, height, y, h);
            let bottom = to_crop(r.y + r.h, height, y, h);
            (top..bottom)
                .map(|row| {
                    (left..right)
                        .filter(|&col| pixels.get_pixel(col, row)[3] != 0)
                        .count()
                })
                .sum::<usize>() as f64
        };
        let subject = dominant_window(&self.info.windows, rect, visible_area);
        Ok(Shot {
            pixels,
            title: subject.map_or_else(String::new, |t| t.title.clone()),
            app: subject.map_or_else(String::new, |t| t.app.clone()),
        })
    }
}

/// The pixels a selection touches, as x, y, width and height.
fn crop(rect: Rect, width: u32, height: u32) -> (u32, u32, u32, u32) {
    // A corner on a window edge is a whole pixel. Fractions carry it slightly off, which must
    // not add a row or column from outside the window.
    const NOISE: f64 = 1e-6;
    let first = |v: f64, size: u32| (v * size as f64 + NOISE).floor() as u32;
    let last = |v: f64, size: u32| ((v * size as f64 - NOISE).ceil() as u32).min(size);
    let (x, y) = (first(rect.x, width), first(rect.y, height));
    (
        x,
        y,
        last(rect.x + rect.w, width).saturating_sub(x),
        last(rect.y + rect.h, height).saturating_sub(y),
    )
}

// Subtract frontmost windows before measuring the windows behind them.
fn dominant_window(
    windows: &[Target],
    selection: Rect,
    area: impl Fn(Rect) -> f64,
) -> Option<&Target> {
    let mut remaining = vec![selection];
    let mut best = None;
    let mut largest = 0.;
    for window in windows {
        let mut next = Vec::new();
        let visible = remaining
            .into_iter()
            .filter_map(|r| r.subtract(window.rect, &mut next))
            .map(&area)
            .sum::<f64>();
        if visible > largest {
            largest = visible;
            best = Some(window);
        }
        if next.is_empty() {
            break;
        }
        remaining = next;
    }
    best
}

fn mask_polygon(
    image: &mut RgbaImage,
    points: &[Point],
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> Result<()> {
    // Even/odd scanline fill also handles paths that cross themselves.
    let vertices: Vec<_> = points
        .iter()
        .map(|p| {
            (
                p.x * width as f64 - x as f64,
                p.y * height as f64 - y as f64,
            )
        })
        .collect();
    let mut visible = false;
    let mut crossings = Vec::new();
    for row in 0..image.height() {
        crossings.clear();
        let scan = row as f64 + 0.5;
        for (a, b) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
            if (a.1 > scan) != (b.1 > scan) {
                crossings.push(a.0 + (scan - a.1) * (b.0 - a.0) / (b.1 - a.1));
            }
        }
        crossings.sort_by(f64::total_cmp);
        let mut edge = 0;
        for col in 0..image.width() {
            while edge < crossings.len() && crossings[edge] <= col as f64 + 0.5 {
                edge += 1;
            }
            if edge % 2 == 0 {
                image.get_pixel_mut(col, row).0 = [0; 4];
            } else {
                visible = true;
            }
        }
    }
    if !visible {
        bail!("자유형 영역을 다시 그려 주세요.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_preserves_native_pixels_on_wide_and_tall_displays() {
        for (width, height) in [(3840, 64), (64, 2160)] {
            let pixels = RgbaImage::from_fn(width, height, |x, y| {
                let v = if (x + y) % 2 == 0 { 0 } else { 255 };
                image::Rgba([v, 255 - v, v, 255])
            });
            let png = encode_preview(&pixels).unwrap();
            let decoded = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
                .unwrap()
                .into_rgba8();
            assert_eq!(decoded.dimensions(), (width, height));
            assert_eq!(decoded, pixels);
        }
    }

    fn window(id: u32, x: f64, w: f64) -> Target {
        Target {
            id,
            pid: 0,
            clipped: false,
            title: String::new(),
            app: String::new(),
            rect: Rect { x, y: 0., w, h: 1. },
        }
    }

    #[test]
    fn name_uses_exposed_area_in_front_to_back_order() {
        let windows = [
            window(1, 0., 0.35),
            window(2, 0.35, 0.3),
            window(3, 0., 0.85),
        ];
        assert_eq!(
            dominant_window(&windows, Rect::SCREEN, |r| r.w * r.h)
                .unwrap()
                .id,
            1
        );
        let region = Rect {
            x: 0.7,
            y: 0.1,
            w: 0.12,
            h: 0.2,
        };
        assert_eq!(
            dominant_window(&windows, region, |r| r.w * r.h).unwrap().id,
            3
        );
    }

    #[test]
    fn selection_on_window_edges_crops_exactly_that_window() {
        for size in [1366, 1920, 2560, 3440] {
            for left in 0..size - 1 {
                for right in [left + 1, (left + 641).min(size), size] {
                    let (a, b) = (left as f64 / size as f64, right as f64 / size as f64);
                    let rect = Rect { x: a, y: a, w: b - a, h: b - a };
                    let n = right - left;
                    assert_eq!(crop(rect, size, size), (left, left, n, n));
                }
            }
        }
        // Anywhere else, a partly covered pixel still counts.
        let rect = Rect { x: 0.15, y: 0.1, w: 0.1, h: 0.25 };
        assert_eq!(crop(rect, 10, 10), (1, 1, 2, 3));
    }

    #[test]
    fn freeform_has_transparent_exterior_and_keeps_source_pixels() {
        let mut pixels = RgbaImage::from_pixel(10, 10, image::Rgba([15, 50, 80, 255]));
        let path = [
            Point { x: 0.25, y: 0.25 },
            Point { x: 0.75, y: 0.25 },
            Point { x: 0.25, y: 0.75 },
        ];
        mask_polygon(&mut pixels, &path, 5, 5, 20, 20).unwrap();
        assert_eq!(pixels.get_pixel(0, 0).0, [15, 50, 80, 255]);
        assert_eq!(pixels.get_pixel(9, 9).0, [0; 4]);
    }
}
