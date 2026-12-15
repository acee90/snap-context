use anyhow::Result;
use std::path::Path;

// Coordinates are fractions of the unpadded image, measured from the top left.
#[derive(Debug, Clone, serde::Serialize)]
pub struct TextBox {
    pub text: String,
    pub line: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone)]
pub enum OcrOutcome {
    Text(String, Vec<TextBox>),
    Unavailable(String),
}

pub fn normalize_ocr_text(raw: &str) -> String {
    let normalized_breaks = raw.replace("\r\n", "\n").replace('\r', "\n");
    let cleaned: String = normalized_breaks
        .chars()
        .filter_map(|c| {
            if c == '\n' {
                Some('\n')
            } else if c == '\t' {
                Some(' ')
            } else if c.is_control()
                || matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}')
            {
                None
            } else {
                Some(c)
            }
        })
        .collect();
    cleaned
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn recognize_png(png_bytes: &[u8]) -> Result<OcrOutcome> {
    if png_bytes.is_empty() {
        return Ok(OcrOutcome::Text(String::new(), Vec::new()));
    }
    #[cfg(target_os = "macos")]
    {
        macos::recognize_png(png_bytes)
    }
    #[cfg(target_os = "windows")]
    {
        windows_ocr::recognize_png(png_bytes)
    }
    #[cfg(target_os = "linux")]
    {
        linux_ocr::recognize_png(png_bytes)
    }
}

pub fn recognize_path(path: &Path) -> Result<OcrOutcome> {
    #[cfg(target_os = "linux")]
    {
        linux_ocr::recognize_path(path)
    }
    #[cfg(not(target_os = "linux"))]
    {
        use anyhow::Context;
        let bytes = std::fs::read(path)
            .with_context(|| format!("이미지 파일을 읽을 수 없습니다: {}", path.display()))?;
        recognize_png(&bytes)
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{normalize_ocr_text, OcrOutcome};
    use anyhow::{anyhow, Result};
    use std::{ffi::CStr, os::raw::c_char, ptr};

    extern "C" {
        fn snap_ocr_macos_recognize(
            png_bytes: *const u8,
            png_len: usize,
            out_text: *mut *mut c_char,
            out_error: *mut *mut c_char,
            context: *mut std::ffi::c_void,
            on_line: extern "C" fn(*mut std::ffi::c_void, *const c_char, f64, f64, f64, f64),
        ) -> i32;
        fn snap_ocr_macos_free(ptr: *mut c_char);
    }

    extern "C" fn collect_line(
        context: *mut std::ffi::c_void,
        raw: *const c_char,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    ) {
        // Vision invokes this synchronously while recognize_png owns the vector.
        let boxes = unsafe { &mut *context.cast::<Vec<super::TextBox>>() };
        let text = normalize_ocr_text(&unsafe { CStr::from_ptr(raw) }.to_string_lossy());
        boxes.push(super::TextBox {
            text,
            line: boxes.len() as u32,
            x: x as f32,
            y: y as f32,
            width: width as f32,
            height: height as f32,
        });
    }

    struct CStringGuard(*mut c_char);
    impl CStringGuard {
        fn into_lossy_string(self) -> String {
            if self.0.is_null() {
                String::new()
            } else {
                unsafe { CStr::from_ptr(self.0) }
                    .to_string_lossy()
                    .into_owned()
            }
        }
    }
    impl Drop for CStringGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { snap_ocr_macos_free(self.0) };
                self.0 = ptr::null_mut();
            }
        }
    }

    pub fn recognize_png(png_bytes: &[u8]) -> Result<OcrOutcome> {
        let mut out_text: *mut c_char = ptr::null_mut();
        let mut out_error: *mut c_char = ptr::null_mut();
        let mut boxes = Vec::<super::TextBox>::new();
        let status = unsafe {
            snap_ocr_macos_recognize(
                png_bytes.as_ptr(),
                png_bytes.len(),
                &mut out_text,
                &mut out_error,
                (&mut boxes as *mut Vec<super::TextBox>).cast(),
                collect_line,
            )
        };
        let text_guard = CStringGuard(out_text);
        let err_guard = CStringGuard(out_error);
        if status != 0 {
            let detail = err_guard.into_lossy_string();
            return Err(anyhow!(
                "{}",
                if detail.trim().is_empty() {
                    "Apple Vision OCR 실행에 실패했습니다."
                } else {
                    detail.trim()
                }
            ));
        }
        Ok(OcrOutcome::Text(
            normalize_ocr_text(&text_guard.into_lossy_string()),
            boxes,
        ))
    }
}

#[cfg(target_os = "windows")]
mod windows_ocr {
    use super::{normalize_ocr_text, OcrOutcome};
    use anyhow::{Context, Result};
    use image::{imageops::FilterType, ImageFormat, Rgba, RgbaImage};
    use windows::{
        Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::DataWriter,
        Win32::Foundation::RPC_E_CHANGED_MODE,
        Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
    };

    const MISSING_PACK_MSG: &str = "Windows OCR 언어 팩이 설치되어 있지 않습니다. 설정 > 시간 및 언어 > 언어 및 지역에서 한국어 또는 영어 OCR 기능을 설치하세요.";

    struct WinRtGuard {
        should_uninit: bool,
    }
    impl WinRtGuard {
        fn enter() -> Result<Self> {
            match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
                Ok(()) => Ok(Self {
                    should_uninit: true,
                }),
                Err(err) if err.code() == RPC_E_CHANGED_MODE => Ok(Self {
                    should_uninit: false,
                }),
                Err(err) => Err(err.into()),
            }
        }
    }
    impl Drop for WinRtGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe { RoUninitialize() };
            }
        }
    }

    fn create_engine() -> Result<Option<OcrEngine>> {
        let available = OcrEngine::AvailableRecognizerLanguages()?;
        let count = available.Size()?;
        let mut preferred_ko = None;
        let mut first_available = None;
        for index in 0..count {
            let lang = available.GetAt(index)?;
            let tag = lang.LanguageTag()?.to_string_lossy().to_ascii_lowercase();
            if tag == "ko" || tag.starts_with("ko-") {
                preferred_ko = Some(lang);
                break;
            }
            if first_available.is_none() {
                first_available = Some(lang);
            }
        }
        if let Some(lang) = preferred_ko {
            if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                return Ok(Some(engine));
            }
        }
        if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
            return Ok(Some(engine));
        }
        if let Some(lang) = first_available {
            if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                return Ok(Some(engine));
            }
        }
        Ok(None)
    }

    pub fn recognize_png(png_bytes: &[u8]) -> Result<OcrOutcome> {
        let _guard = WinRtGuard::enter()?;
        let Some(engine) = create_engine()? else {
            return Ok(OcrOutcome::Unavailable(MISSING_PACK_MSG.into()));
        };

        let mut img = image::load_from_memory_with_format(png_bytes, ImageFormat::Png)
            .context("OCR용 PNG 이미지를 디코딩할 수 없습니다.")?;
        let max_dim = OcrEngine::MaxImageDimension().unwrap_or(2600).max(1);
        if img.width() > max_dim || img.height() > max_dim {
            img = img.resize(max_dim, max_dim, FilterType::Triangle);
        }

        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        if w == 0 || h == 0 {
            return Ok(OcrOutcome::Text(String::new(), Vec::new()));
        }

        let padded = if w < 40 || h < 40 {
            let pw = w.max(40);
            let ph = h.max(40);
            let mut canvas = RgbaImage::from_pixel(pw, ph, Rgba([255, 255, 255, 255]));
            let ox = i64::from((pw - w) / 2);
            let oy = i64::from((ph - h) / 2);
            image::imageops::overlay(&mut canvas, &rgba, ox, oy);
            canvas
        } else {
            rgba
        };

        let (bw, bh) = padded.dimensions();
        let mut bgra = Vec::with_capacity((bw as usize) * (bh as usize) * 4);
        for px in padded.pixels() {
            let [r, g, b, a] = px.0;
            let alpha = u16::from(a);
            let inv = 255 - alpha;
            let blend = |c: u8| -> u8 { ((u16::from(c) * alpha + 255 * inv) / 255) as u8 };
            bgra.push(blend(b));
            bgra.push(blend(g));
            bgra.push(blend(r));
            bgra.push(255);
        }

        let width_i32 = i32::try_from(bw).context("이미지 너비가 너무 큽니다.")?;
        let height_i32 = i32::try_from(bh).context("이미지 높이가 너무 큽니다.")?;
        let writer = DataWriter::new()?;
        writer.WriteBytes(&bgra)?;
        let buffer = writer.DetachBuffer()?;
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &buffer,
            BitmapPixelFormat::Bgra8,
            width_i32,
            height_i32,
            BitmapAlphaMode::Ignore,
        )?;
        let result = engine.RecognizeAsync(&bitmap)?.join();
        let _ = bitmap.Close();
        let result = result?;

        let lines = result.Lines()?;
        let line_count = lines.Size()?;
        let mut collected = Vec::with_capacity(line_count as usize);
        let mut boxes = Vec::new();
        for index in 0..line_count {
            let line = lines.GetAt(index)?;
            collected.push(line.Text()?.to_string_lossy());
            let words = line.Words()?;
            for n in 0..words.Size()? {
                let word = words.GetAt(n)?;
                let rect = word.BoundingRect()?;
                boxes.push(super::TextBox {
                    text: normalize_ocr_text(&word.Text()?.to_string_lossy()),
                    line: index,
                    x: (rect.X - ((bw - w) / 2) as f32) / w as f32,
                    y: (rect.Y - ((bh - h) / 2) as f32) / h as f32,
                    width: rect.Width / w as f32,
                    height: rect.Height / h as f32,
                });
            }
        }
        Ok(OcrOutcome::Text(
            normalize_ocr_text(&collected.join("\n")),
            boxes,
        ))
    }
}

#[cfg(target_os = "linux")]
mod linux_ocr {
    use super::{normalize_ocr_text, select_tesseract_lang, OcrOutcome};
    use anyhow::{anyhow, Context, Result};
    use std::{io::ErrorKind, io::Write, path::Path, process::Command};
    use tempfile::NamedTempFile;

    const UNAVAILABLE_MSG: &str = "Linux에서는 tesseract-ocr 패키지가 설치되어 있어야 텍스트를 추출할 수 있어요. (예: sudo apt install tesseract-ocr tesseract-ocr-kor)";

    #[allow(dead_code)]
    pub fn recognize_png(png_bytes: &[u8]) -> Result<OcrOutcome> {
        let mut temp = NamedTempFile::new()?;
        temp.write_all(png_bytes)?;
        temp.flush()?;
        recognize_path(temp.path())
    }

    pub fn recognize_path(path: &Path) -> Result<OcrOutcome> {
        run(path, false)
    }

    pub fn run(path: &Path, layout: bool) -> Result<OcrOutcome> {
        let langs_output = match Command::new("tesseract").arg("--list-langs").output() {
            Ok(output) => output,
            Err(err) if err.kind() == ErrorKind::NotFound => {
                return Ok(OcrOutcome::Unavailable(UNAVAILABLE_MSG.into()));
            }
            Err(err) => {
                return Err(err).context("tesseract 실행에 실패했습니다.");
            }
        };
        let lang_arg = if langs_output.status.success() {
            select_tesseract_lang(&String::from_utf8_lossy(&langs_output.stdout))
        } else {
            None
        };

        let mut cmd = Command::new("tesseract");
        cmd.arg(path).arg("stdout");
        if let Some(lang) = lang_arg {
            cmd.arg("-l").arg(lang);
        }
        if layout {
            cmd.arg("tsv");
        }
        let output = match cmd.output() {
            Ok(output) => output,
            Err(err) if err.kind() == ErrorKind::NotFound => {
                return Ok(OcrOutcome::Unavailable(UNAVAILABLE_MSG.into()));
            }
            Err(err) => {
                return Err(err).context("tesseract OCR 실행에 실패했습니다.");
            }
        };
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(anyhow!(
                "tesseract OCR 실패: {}",
                if stderr.is_empty() {
                    format!("종료 코드 {:?}", output.status.code())
                } else {
                    stderr
                }
            ));
        }
        let output = String::from_utf8_lossy(&output.stdout);
        if layout {
            return Ok(OcrOutcome::Text(String::new(), super::parse_tsv(&output)));
        }
        Ok(OcrOutcome::Text(normalize_ocr_text(&output), Vec::new()))
    }
}

#[cfg(target_os = "linux")]
pub use linux_ocr::run as recognize_tesseract;

#[cfg(any(target_os = "linux", test))]
fn parse_tsv(data: &str) -> Vec<TextBox> {
    let mut boxes = Vec::new();
    let mut page = (0., 0.);
    let mut line = 0;
    for row in data.lines() {
        let fields: Vec<_> = row.splitn(12, '\t').collect();
        if fields.len() != 12 {
            continue;
        }
        let number = |i: usize| fields[i].parse::<f32>().unwrap_or_default();
        match fields[0] {
            "1" => page = (number(8), number(9)),
            "4" => line += 1,
            "5" if page.0 > 0. && page.1 > 0. => boxes.push(TextBox {
                text: normalize_ocr_text(fields[11]),
                line,
                x: number(6) / page.0,
                y: number(7) / page.1,
                width: number(8) / page.0,
                height: number(9) / page.1,
            }),
            _ => {}
        }
    }
    boxes
}

#[cfg(any(target_os = "linux", test))]
fn select_tesseract_lang(list_langs_stdout: &str) -> Option<&'static str> {
    let mut has_kor = false;
    let mut has_eng = false;
    for line in list_langs_stdout.lines() {
        let lang = line.trim();
        if lang == "kor" {
            has_kor = true;
        } else if lang == "eng" {
            has_eng = true;
        }
    }
    match (has_kor, has_eng) {
        (true, true) => Some("kor+eng"),
        (true, false) => Some("kor"),
        (false, true) => Some("eng"),
        (false, false) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_ocr_whitespace_and_control_characters() {
        let raw = "\u{FEFF}  첫 번째 줄\r\n\r\n\t두\u{200B} 번째 줄  \r  \n  \x07셋\t째 줄 \n";
        assert_eq!(normalize_ocr_text(raw), "첫 번째 줄\n두 번째 줄\n셋 째 줄");
        assert_eq!(normalize_ocr_text("  \r\n\t \n"), "");
    }

    #[test]
    fn reads_tesseract_positions_and_line_breaks() {
        let boxes = parse_tsv(concat!(
            "1\t1\t0\t0\t0\t0\t0\t0\t200\t100\t-1\t\n",
            "4\t1\t1\t1\t1\t0\t0\t0\t200\t30\t-1\t\n",
            "5\t1\t1\t1\t1\t1\t20\t10\t80\t20\t95\t안녕\n",
            "4\t1\t1\t1\t2\t0\t0\t50\t200\t30\t-1\t\n",
            "5\t1\t1\t1\t2\t1\t20\t60\t80\t20\t95\tworld\n"
        ));
        assert_eq!(boxes.len(), 2);
        assert_eq!(boxes[0].text, "안녕");
        assert_eq!((boxes[0].x, boxes[0].height), (0.1, 0.2));
        assert_ne!(boxes[0].line, boxes[1].line);
    }

    #[test]
    fn picks_best_tesseract_languages() {
        let both = "List of available languages in \"/usr/share/tesseract-ocr/5/tessdata/\" (3):\neng\nkor\nosd\n";
        assert_eq!(select_tesseract_lang(both), Some("kor+eng"));
        assert_eq!(select_tesseract_lang("kor\nosd\n"), Some("kor"));
        assert_eq!(select_tesseract_lang("eng\n"), Some("eng"));
        assert_eq!(select_tesseract_lang("jpn\n"), None);
    }
}
