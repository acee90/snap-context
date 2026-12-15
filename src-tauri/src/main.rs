#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod library;
mod ocr;
mod sharing;
mod shortcuts;

use anyhow::{anyhow, ensure, Context, Result};
use arboard::{Clipboard, ImageData};
use capture::{Frame, FrameInfo, Selection};
use library::{now, Capture, Library};
use parking_lot::Mutex;
use serde::{Serialize, Serializer};
use shortcuts::{Bindings, Keys};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use tauri::{
    AppHandle, Emitter, LogicalSize, LogicalUnit, Manager, PhysicalPosition, PhysicalSize, State,
    WebviewWindow, WebviewWindowBuilder, WindowEvent, WindowSizeConstraints,
};
use tauri_plugin_global_shortcut::ShortcutState;

struct UiError(anyhow::Error);
impl<E: Into<anyhow::Error>> From<E> for UiError {
    fn from(e: E) -> Self {
        Self(e.into())
    }
}
impl Serialize for UiError {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&format!("{:#}", self.0))
    }
}
type Ui<T> = std::result::Result<T, UiError>;

enum Stage {
    Idle,
    Loading(u64),
    Picking(Picker),
    Saving { queued: bool },
}

const CAPTURE_WINDOW: &str = "capture";
const CAPTURE_WINDOW_PREFIX: &str = "capture-";

struct Picker {
    token: u64,
    mode: String,
    frames: HashMap<String, Frame>,
    ready: HashSet<String>,
    focus: String,
}

#[derive(Serialize)]
struct CaptureInfo {
    token: u64,
    mode: String,
    #[serde(flatten)]
    frame: FrameInfo,
}

#[derive(Clone, Serialize)]
struct Toast {
    id: i64,
    name: String,
    #[serde(skip)]
    size: LogicalSize<u32>,
    #[serde(skip)]
    monitor: tauri::Monitor,
}

struct Desktop {
    library: Mutex<Library>,
    bindings: Mutex<Bindings>,
    stage: Mutex<Stage>,
    capture_preparation: Mutex<()>,
    sequence: AtomicU64,
    clipboard: Mutex<Option<Clipboard>>,
    toast: Mutex<Option<Toast>>,
    toast_hover: Mutex<(bool, u64)>,
    layouts: Mutex<VecDeque<(String, Vec<ocr::TextBox>)>>,
    preview: Mutex<Option<Capture>>,
    editing: Mutex<Option<Vec<Capture>>>,
    dragging: Mutex<Option<sharing::ActiveDrag>>,
    ocr_tx: mpsc::Sender<i64>,
}

fn window(app: &AppHandle, label: &str) -> Result<WebviewWindow> {
    app.get_webview_window(label)
        .with_context(|| format!("창을 찾을 수 없습니다 ({label})."))
}

fn locate(w: &WebviewWindow, m: &tauri::Monitor, p: PhysicalPosition<i32>) -> Result<()> {
    // Use global points on macOS so moving between Retina and 1× displays uses the target scale.
    if cfg!(target_os = "macos") {
        w.set_position(p.to_logical::<f64>(m.scale_factor()))?;
    } else {
        w.set_position(p)?;
    }
    Ok(())
}

fn corner(w: &WebviewWindow, m: &tauri::Monitor) -> Result<()> {
    let size = w
        .outer_size()?
        .to_logical::<f64>(w.scale_factor()?)
        .to_physical::<u32>(m.scale_factor());
    corner_with_size(w, m, size)
}

fn corner_with_size(w: &WebviewWindow, m: &tauri::Monitor, size: PhysicalSize<u32>) -> Result<()> {
    let area = m.work_area();
    let pad = (16. * m.scale_factor()).round() as u32;
    locate(
        w,
        m,
        PhysicalPosition::new(
            area.position.x + area.size.width.saturating_sub(size.width + pad) as i32,
            area.position.y + area.size.height.saturating_sub(size.height + pad) as i32,
        ),
    )
}

fn center_on_monitor(w: &WebviewWindow, m: &tauri::Monitor) -> Result<()> {
    let size = w
        .outer_size()?
        .to_logical::<f64>(w.scale_factor()?)
        .to_physical::<u32>(m.scale_factor());
    let area = m.work_area();
    let x = area.position.x + (area.size.width.saturating_sub(size.width) / 2) as i32;
    let y = area.position.y + (area.size.height.saturating_sub(size.height) / 2) as i32;
    locate(w, m, PhysicalPosition::new(x, y))
}

fn window_config<'a>(
    app: &'a AppHandle,
    label: &str,
) -> Result<&'a tauri::utils::config::WindowConfig> {
    app.config()
        .app
        .windows
        .iter()
        .find(|w| w.label == label)
        .with_context(|| format!("창 설정을 찾을 수 없습니다 ({label})."))
}

fn capture_window_labels(app: &AppHandle, count: usize) -> Result<Vec<String>> {
    let mut config = window_config(app, CAPTURE_WINDOW)?.clone();
    let mut labels = vec![config.label.clone()];
    for index in 1..count {
        config.label = format!("{CAPTURE_WINDOW_PREFIX}{index}");
        if app.get_webview_window(&config.label).is_none() {
            WebviewWindowBuilder::from_config(app, &config)?.build()?;
        }
        labels.push(config.label.clone());
    }
    Ok(labels)
}

fn hide_picker(app: &AppHandle, picker: &Picker) -> Result<()> {
    for label in picker.frames.keys() {
        window(app, label)?.hide()?;
    }
    Ok(())
}

fn cancel(app: &AppHandle, token: Option<u64>) -> Result<bool> {
    let state = app.state::<Desktop>();
    let closed = {
        let mut stage = state.stage.lock();
        if token.is_some_and(|t| !matches!(&*stage, Stage::Picking(p) if p.token == t)) {
            return Ok(false);
        }
        if let Stage::Saving { queued } = &mut *stage {
            *queued = false;
            return Ok(false);
        }
        if let Stage::Picking(picker) = &*stage {
            hide_picker(app, picker)?;
        }
        if let Stage::Picking(picker) = std::mem::replace(&mut *stage, Stage::Idle) {
            Some(picker.token)
        } else {
            None
        }
    };
    if let Some(token) = closed {
        app.emit("capture-closed", token)?;
    }
    Ok(closed.is_some())
}

#[cfg(target_os = "macos")]
fn configure_spaces(app: &AppHandle) -> Result<()> {
    use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior as Behavior};

    for label in ["main", "toast"] {
        let webview = window(app, label)?;
        // Setup runs on the main thread. The webview owns its NSWindow throughout this call.
        let native = unsafe { &*webview.ns_window()?.cast::<NSWindow>() };
        let mut behavior = native.collectionBehavior();
        behavior.remove(
            Behavior::FullScreenPrimary | Behavior::FullScreenNone |
            Behavior::CanJoinAllSpaces | Behavior::MoveToActiveSpace,
        );
        behavior.insert(Behavior::FullScreenAuxiliary);
        behavior.insert(if label == "main" {
            Behavior::MoveToActiveSpace
        } else {
            Behavior::CanJoinAllSpaces
        });
        native.setCollectionBehavior(behavior);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn show_picker(w: &WebviewWindow) -> Result<()> {
    use objc2_app_kit::{NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior as Behavior};

    // A synchronous Tauri command runs on the main thread. Keep the owner alive during AppKit calls.
    let _main = objc2::MainThreadMarker::new().context("캡처 창은 메인 스레드에서 열어야 합니다.")?;
    let native = unsafe { &*w.ns_window()?.cast::<NSWindow>() };
    let mut behavior = native.collectionBehavior();
    behavior.remove(Behavior::CanJoinAllSpaces | Behavior::FullScreenPrimary | Behavior::FullScreenNone);
    behavior.insert(Behavior::MoveToActiveSpace | Behavior::FullScreenAuxiliary);
    if objc2::available!(macos = 13.0) {
        behavior.remove(Behavior::Primary | Behavior::Auxiliary);
        behavior.insert(Behavior::CanJoinAllApplications);
    }
    native.setCollectionBehavior(behavior);
    native.setLevel(NSStatusWindowLevel);
    // Order the picker before activating the app so macOS does not follow its previous key window.
    native.orderFrontRegardless();
    if !native.isOnActiveSpace() {
        behavior.remove(Behavior::MoveToActiveSpace);
        behavior.insert(Behavior::CanJoinAllSpaces);
        native.setCollectionBehavior(behavior);
        native.orderFrontRegardless();
    }
    #[cfg(debug_assertions)]
    eprintln!("[capture] picker id={} activeSpace={} visible={}", native.windowNumber(), native.isOnActiveSpace(), native.isVisible());
    ensure!(native.isOnActiveSpace(), "현재 데스크탑에 캡처 창을 표시할 수 없습니다.");

    Ok(())
}

fn history(app: &AppHandle) -> Result<()> {
    show_history(app, &capture::pointer_monitor(app)?, None)
}

fn show_history(app: &AppHandle, monitor: &tauri::Monitor, capture_id: Option<i64>) -> Result<()> {
    cancel(app, None)?;
    dismiss_toast(app, None)?;
    hide_preview(app)?;
    let w = window(app, "main")?;
    corner(&w, monitor)?;
    w.show()?;
    corner(&w, monitor)?;
    w.set_focus()?;
    app.emit_to("main", "show-history", capture_id)?;
    Ok(())
}

fn notice(app: &AppHandle, message: String) {
    let _ = app.emit_to("main", "notice", &message);
    eprintln!("{message}");
}

fn report(app: &AppHandle, error: anyhow::Error) {
    let _ = history(app);
    notice(app, format!("{error:#}"));
}

fn begin(app: &AppHandle) -> Result<()> {
    let state = app.state::<Desktop>();
    let token = state.sequence.fetch_add(1, Ordering::Relaxed) + 1;
    {
        let mut stage = state.stage.lock();
        match &mut *stage {
            Stage::Saving { queued } => {
                *queued = true;
                return Ok(());
            }
            Stage::Idle => *stage = Stage::Loading(token),
            _ => return Ok(()),
        }
    }
    let start = (|| -> Result<()> {
        // Window creation can block on the main thread. Serialize preparation without locking the picker.
        let _preparation = state.capture_preparation.lock();
        let monitors = app.available_monitors()?;
        ensure!(!monitors.is_empty(), "화면을 찾을 수 없습니다.");
        let focus = capture::pointer_monitor(app)
            .ok()
            .and_then(|pointed| {
                monitors
                    .iter()
                    .position(|m| m.position() == pointed.position())
            })
            .unwrap_or(0);
        let mode = state
            .library
            .lock()
            .setting("mode")?
            .unwrap_or_else(|| "region".into());
        let labels = capture_window_labels(app, monitors.len())?;
        let main = window(app, "main")?;
        let visible = main.is_visible()? || window(app, "toast")?.is_visible()?
            || app.get_webview_window("editor").is_some_and(|w| w.is_visible().unwrap_or(true));
        {
            let stage = state.stage.lock();
            if !matches!(*stage, Stage::Loading(t) if t == token) {
                return Ok(());
            }
            dismiss_toast(app, None)?;
            main.hide()?;
            hide_preview(app)?;
            if let Some(editor) = app.get_webview_window("editor") {
                let _ = editor.hide();
            }
        }
        // A synchronous window query lets the event loop process queued hide requests first.
        main.is_visible()?;
        if let Some(editor) = app.get_webview_window("editor") {
            let _ = editor.is_visible();
        }
        if !matches!(*state.stage.lock(), Stage::Loading(t) if t == token) {
            return Ok(());
        }
        if visible {
            capture::wait_for_desktop();
        }
        let frames = Frame::grab_all(monitors)?;
        let focus = labels[focus].clone();
        {
            let mut stage = state.stage.lock();
            if !matches!(*stage,Stage::Loading(t) if t==token) {
                return Ok(());
            }
            *stage = Stage::Picking(Picker {
                token,
                mode,
                frames: labels.into_iter().zip(frames).collect(),
                ready: HashSet::new(),
                focus,
            });
        }
        app.emit("capture-ready", token)?;
        Ok(())
    })();
    if let Err(error) = start {
        let mut stage = state.stage.lock();
        let current = match &*stage {
            Stage::Loading(t) => *t == token,
            Stage::Picking(picker) => picker.token == token,
            _ => false,
        };
        if current {
            if let Stage::Picking(picker) = &*stage {
                let _ = hide_picker(app, picker);
            }
            *stage = Stage::Idle;
            return Err(error);
        }
    }
    Ok(())
}

fn trigger_capture(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = begin(&app) {
            report(&app, e);
        }
    });
}

fn cleanup(app: &AppHandle) -> Result<()> {
    let state = app.state::<Desktop>();
    let drag = state.dragging.lock();
    if drag.is_some() {
        return Ok(());
    }
    let result = state.library.lock().clean(now())?;
    drop(drag);
    if result.changed {
        app.emit_to("main", "library-changed", ())?;
    }
    if let Some(e) = result.errors.first() {
        notice(app, e.clone());
    }
    Ok(())
}

fn copy_pixels(state: &Desktop, pixels: &image::RgbaImage) -> Result<()> {
    let mut holder = state.clipboard.lock();
    if holder.is_none() {
        *holder = Some(Clipboard::new()?);
    }
    let data = ImageData {
        width: pixels.width() as usize,
        height: pixels.height() as usize,
        bytes: Cow::Borrowed(pixels.as_raw()),
    };
    holder
        .as_mut()
        .context("클립보드를 열 수 없습니다.")?
        .set_image(data)?;
    Ok(())
}

fn copy_text(state: &Desktop, text: &str) -> Result<()> {
    let mut holder = state.clipboard.lock();
    if holder.is_none() {
        *holder = Some(Clipboard::new()?);
    }
    holder
        .as_mut()
        .context("클립보드를 열 수 없습니다.")?
        .set_text(text.to_owned())?;
    Ok(())
}

fn remember_layout(state: &Desktop, digest: &str, boxes: Vec<ocr::TextBox>) {
    if boxes.is_empty() {
        return;
    }
    let mut cache = state.layouts.lock();
    cache.retain(|(key, _)| key != digest);
    cache.push_front((digest.to_owned(), boxes));
    cache.truncate(8);
}

#[tauri::command]
async fn preview_text(app: AppHandle, id: i64) -> Ui<Vec<ocr::TextBox>> {
    Ok(tauri::async_runtime::spawn_blocking(move || -> Result<_> {
        let state = app.state::<Desktop>();
        let (path, digest) = state.library.lock().ocr_target(id)?;
        if let Some((_, boxes)) = state.layouts.lock().iter().find(|(key, _)| *key == digest) {
            return Ok(boxes.clone());
        }
        #[cfg(target_os = "linux")]
        let result = ocr::recognize_tesseract(&path, true)?;
        #[cfg(not(target_os = "linux"))]
        let result = ocr::recognize_path(&path)?;
        match result {
            ocr::OcrOutcome::Text(_, boxes) => {
                remember_layout(&state, &digest, boxes.clone());
                Ok(boxes)
            }
            ocr::OcrOutcome::Unavailable(reason) => Err(anyhow!(reason)),
        }
    }).await??)
}

#[tauri::command]
fn copy_selected_text(state: State<Desktop>, text: String) -> Ui<()> {
    Ok(copy_text(&state, &text)?)
}

fn run_ocr_for_capture(app: &AppHandle, id: i64) {
    let state = app.state::<Desktop>();
    let (path, digest) = {
        let library = state.library.lock();
        let Ok((status, _, _)) = library.ocr_state(id) else {
            return;
        };
        if status == "done" {
            return;
        }
        match library.ocr_target(id) {
            Ok(target) => target,
            Err(_) => return,
        }
    };

    let (status, text) = match ocr::recognize_path(&path) {
        Ok(ocr::OcrOutcome::Text(text, boxes)) => {
            remember_layout(&state, &digest, boxes);
            ("done", text)
        }
        Ok(ocr::OcrOutcome::Unavailable(_)) => ("unavailable", String::new()),
        Err(error) => {
            eprintln!("OCR failed for capture {id}: {error:#}");
            ("failed", String::new())
        }
    };

    let updated = state
        .library
        .lock()
        .set_ocr_result(id, &digest, status, &text)
        .unwrap_or(false);
    if updated {
        let _ = app.emit_to("main", "library-changed", ());
    }
}

fn preview_size(width: u32, height: u32) -> LogicalSize<u32> {
    // Fit the full image inside 196 × 126 points while leaving room for the hover OCR/edit pills.
    let scale = (196.0 / f64::from(width.max(1)))
        .min(126.0 / f64::from(height.max(1)))
        .min(1.0);
    let w = (f64::from(width) * scale).round().max(168.0) as u32 + 6;
    let h = (f64::from(height) * scale).round().max(68.0) as u32 + 6;
    LogicalSize::new(w, h)
}

fn dismiss_toast(app: &AppHandle, expected_id: Option<i64>) -> Result<()> {
    let state = app.state::<Desktop>();
    let mut pending = state.toast.lock();
    if expected_id.is_none_or(|id| pending.as_ref().is_some_and(|t| t.id == id)) {
        pending.take();
        let mut hover = state.toast_hover.lock();
        hover.0 = false;
        hover.1 = hover.1.wrapping_add(1);
        window(app, "toast")?.hide()?;
    }
    Ok(())
}

fn schedule_toast_dismiss(app: &AppHandle, id: i64, delay: Duration) {
    let target_gen = {
        let state = app.state::<Desktop>();
        let mut hover = state.toast_hover.lock();
        hover.1 = hover.1.wrapping_add(1);
        hover.1
    };
    let handle = app.clone();
    thread::spawn(move || {
        thread::sleep(delay);
        let app_ref = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let state = app_ref.state::<Desktop>();
            let (hovered, gen) = *state.toast_hover.lock();
            let dragging_toast = state
                .dragging
                .lock()
                .as_ref()
                .and_then(|drag| drag.toast_id);
            if !hovered && gen == target_gen && dragging_toast != Some(id) {
                let _ = dismiss_toast(&app_ref, Some(id));
            }
        });
    });
}

fn queue_toast(app: &AppHandle, info: Toast) -> Result<()> {
    *app.state::<Desktop>().toast.lock() = Some(info.clone());
    app.emit_to("toast", "saved", info)?;
    Ok(())
}

#[tauri::command]
fn present_toast(app: AppHandle, id: i64) -> Ui<()> {
    let state = app.state::<Desktop>();
    let pending = state.toast.lock();
    let Some(info) = pending.as_ref().filter(|t| t.id == id) else {
        return Ok(());
    };
    let toast = window(&app, "toast")?;
    let size = info.size;
    let width = Some(LogicalUnit(f64::from(size.width)).into());
    let height = Some(LogicalUnit(f64::from(size.height)).into());
    toast.set_size_constraints(WindowSizeConstraints {
        min_width: width,
        max_width: width,
        min_height: height,
        max_height: height,
    })?;
    toast.set_size(size)?;
    // Resolve at display time so a change of primary display takes effect immediately.
    let primary = app.primary_monitor().ok().flatten();
    let monitor = primary.as_ref().unwrap_or(&info.monitor);
    let physical = size.to_physical(monitor.scale_factor());
    corner_with_size(&toast, monitor, physical)?;
    toast.show()?;
    // Some window managers choose their own position when mapping a window for the first time.
    corner_with_size(&toast, monitor, physical)?;
    state.toast_hover.lock().0 = false;
    drop(pending);
    schedule_toast_dismiss(&app, id, Duration::from_secs(5));
    Ok(())
}

#[tauri::command]
fn set_toast_hover(app: AppHandle, id: i64, hovered: bool) -> Ui<()> {
    let state = app.state::<Desktop>();
    if !state.toast.lock().as_ref().is_some_and(|t| t.id == id) {
        return Ok(());
    }
    if hovered {
        let mut hover = state.toast_hover.lock();
        hover.0 = true;
        hover.1 = hover.1.wrapping_add(1);
    } else {
        state.toast_hover.lock().0 = false;
        schedule_toast_dismiss(&app, id, Duration::from_millis(2500));
    }
    Ok(())
}

#[tauri::command]
async fn start_capture(app: AppHandle) -> Ui<()> {
    let result = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || begin(&app)
    })
    .await?;
    if let Err(e) = result {
        let _ = history(&app);
        return Err(e.into());
    }
    Ok(())
}

#[tauri::command]
fn capture_info(w: WebviewWindow, state: State<Desktop>) -> Option<CaptureInfo> {
    match &*state.stage.lock() {
        Stage::Picking(picker) => picker.frames.get(w.label()).map(|frame| CaptureInfo {
            token: picker.token,
            mode: picker.mode.clone(),
            frame: frame.info.clone(),
        }),
        _ => None,
    }
}

#[tauri::command]
fn capture_preview(
    w: WebviewWindow,
    state: State<Desktop>,
    token: u64,
) -> Ui<tauri::ipc::Response> {
    let stage = state.stage.lock();
    let frame = match &*stage {
        Stage::Picking(picker) if picker.token == token => picker.frames.get(w.label()),
        _ => None,
    }
    .context("이미 닫힌 캡처입니다.")?;
    Ok(tauri::ipc::Response::new(frame.preview.clone()))
}

#[tauri::command]
fn reveal_capture(app: AppHandle, w: WebviewWindow, token: u64) -> Ui<()> {
    let state = app.state::<Desktop>();
    let mut stage = state.stage.lock();
    let Stage::Picking(picker) = &mut *stage else {
        return Ok(());
    };
    if picker.token != token || !picker.frames.contains_key(w.label()) {
        return Ok(());
    }
    if !picker.ready.insert(w.label().into()) || picker.ready.len() != picker.frames.len() {
        return Ok(());
    }
    for (label, frame) in &picker.frames {
        let w = window(&app, label)?;
        let m = &frame.monitor;
        locate(&w, m, *m.position())?;
        if cfg!(target_os = "macos") {
            w.set_size(m.size().to_logical::<f64>(m.scale_factor()))?;
        } else {
            w.set_size(*m.size())?;
        }
        #[cfg(target_os = "macos")]
        show_picker(&w)?;
        #[cfg(not(target_os = "macos"))]
        w.show()?;
    }
    window(&app, &picker.focus)?.set_focus()?;
    Ok(())
}

#[tauri::command]
fn set_capture_mode(app: AppHandle, w: WebviewWindow, token: u64, mode: String) -> Ui<()> {
    if !matches!(mode.as_str(), "region" | "window" | "screen" | "freeform") {
        return Err(anyhow!("지원하지 않는 캡처 모드입니다.").into());
    }
    let state = app.state::<Desktop>();
    {
        let mut stage = state.stage.lock();
        let Stage::Picking(picker) = &mut *stage else {
            return Ok(());
        };
        if picker.token != token || !picker.frames.contains_key(w.label()) || picker.mode == mode {
            return Ok(());
        }
        picker.mode.clone_from(&mode);
    }
    Ok(app.emit("capture-mode", (token, mode))?)
}

#[tauri::command]
fn cancel_capture(app: AppHandle, token: u64) -> Ui<()> {
    cancel(&app, Some(token))?;
    Ok(())
}

fn finish(app: &AppHandle, label: &str, token: u64, selection: Selection) -> Result<()> {
    let state = app.state::<Desktop>();
    let frame = {
        let mut stage = state.stage.lock();
        let Stage::Picking(picker) = &*stage else {
            return Ok(());
        };
        if picker.token != token || !picker.frames.contains_key(label) {
            return Ok(());
        }
        hide_picker(app, picker)?;
        let Stage::Picking(mut picker) =
            std::mem::replace(&mut *stage, Stage::Saving { queued: false })
        else {
            unreachable!()
        };
        picker.frames.remove(label).expect("capture frame exists")
    };
    let result = (|| -> Result<()> {
        app.emit("capture-closed", token)?;
        let monitor = frame.monitor.clone();
        let mode = selection.mode();
        let shot = frame.finish(selection)?;
        let (id, name) = {
            let mut library = state.library.lock();
            let id = library.save(&shot.pixels, &shot.title, &shot.app, now())?;
            let path = library.path(id)?;
            library.settings(&[("mode", mode)])?;
            (
                id,
                path.file_name()
                    .context("파일 이름 오류")?
                    .to_string_lossy()
                    .into_owned(),
            )
        };
        app.emit_to("main", "library-changed", ())?;
        let _ = state.ocr_tx.send(id);
        cleanup(app)?;
        if let Err(e) = copy_pixels(&state, &shot.pixels) {
            history(app)?;
            notice(app, format!("PNG를 저장했습니다. 클립보드 복사 실패 · {e}"));
        } else if !matches!(*state.stage.lock(), Stage::Saving { queued: true })
            && !window(app, "main")?.is_visible()?
        {
            queue_toast(
                app,
                Toast {
                    id,
                    name,
                    size: preview_size(shot.pixels.width(), shot.pixels.height()),
                    monitor,
                },
            )?;
        }
        Ok(())
    })();
    let previous = std::mem::replace(&mut *state.stage.lock(), Stage::Idle);
    if result.is_ok() && matches!(previous, Stage::Saving { queued: true }) {
        trigger_capture(app);
    }
    result
}

#[tauri::command]
async fn finish_capture(
    app: AppHandle,
    w: WebviewWindow,
    token: u64,
    selection: Selection,
) -> Ui<()> {
    let result = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || finish(&app, w.label(), token, selection)
    })
    .await?;
    if let Err(e) = result {
        report(&app, e);
    }
    Ok(())
}

#[tauri::command]
fn capture_failed(app: AppHandle, token: u64, message: String) -> Ui<()> {
    if cancel(&app, Some(token))? {
        report(&app, anyhow!("캡처 미리보기를 열 수 없습니다. {message}"));
    }
    Ok(())
}

#[tauri::command]
fn open_history(app: AppHandle, capture_id: Option<i64>, copy_ids: Option<Vec<i64>>) -> Ui<()> {
    if let Some(ids) = copy_ids {
        cleanup(&app)?;
        history(&app)?;
        app.emit_to("main", "select-copies", ids)?;
        return Ok(());
    }
    let monitor = capture::pointer_monitor(&app)?;
    Ok(show_history(&app, &monitor, capture_id)?)
}

#[tauri::command]
fn hide_history(app: AppHandle) -> Ui<()> {
    hide_preview(&app)?;
    Ok(window(&app, "main")?.hide()?)
}

#[tauri::command]
fn last_toast(state: State<Desktop>) -> Option<Toast> {
    state.toast.lock().clone()
}

#[tauri::command]
async fn list_captures(state: State<'_, Desktop>) -> Ui<Vec<Capture>> {
    Ok(state.library.lock().list()?)
}

#[tauri::command]
async fn thumbnail(state: State<'_, Desktop>, id: i64) -> Ui<tauri::ipc::Response> {
    Ok(tauri::ipc::Response::new(
        state.library.lock().thumbnail(id)?,
    ))
}

#[tauri::command]
async fn preview_capture(state: State<'_, Desktop>, id: i64) -> Ui<tauri::ipc::Response> {
    let path = state.library.lock().path(id)?;
    let png = std::fs::read(path)?;
    Ok(tauri::ipc::Response::new(png))
}

#[tauri::command]
fn open_capture(state: State<Desktop>, id: i64) -> Ui<()> {
    let path = state.library.lock().path(id)?;
    Ok(open::that_detached(path).context("캡처를 기본 앱으로 열 수 없습니다.")?)
}

#[tauri::command]
async fn copy_capture(state: State<'_, Desktop>, id: i64) -> Ui<()> {
    let path = state.library.lock().path(id)?;
    Ok(copy_pixels(&state, &image::open(path)?.into_rgba8())?)
}

#[tauri::command]
async fn copy_capture_text(app: AppHandle, id: i64) -> Ui<usize> {
    let count = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || -> Result<usize> {
            let state = app.state::<Desktop>();
            let text = {
                let (status, cached_text, _) = state.library.lock().ocr_state(id)?;
                if status == "done" {
                    cached_text
                } else {
                    let (path, digest) = state.library.lock().ocr_target(id)?;
                    match ocr::recognize_path(&path)? {
                        ocr::OcrOutcome::Unavailable(reason) => {
                            let _ = state.library.lock().set_ocr_result(
                                id,
                                &digest,
                                "unavailable",
                                "",
                            );
                            return Err(anyhow!(reason));
                        }
                        ocr::OcrOutcome::Text(extracted, boxes) => {
                            remember_layout(&state, &digest, boxes);
                            if state
                                .library
                                .lock()
                                .set_ocr_result(id, &digest, "done", &extracted)
                                .unwrap_or(false)
                            {
                                let _ = app.emit_to("main", "library-changed", ());
                            }
                            extracted
                        }
                    }
                }
            };
            ensure!(
                !text.trim().is_empty(),
                "이미지에서 인식된 텍스트가 없어요."
            );
            copy_text(&state, &text)?;
            Ok(text.chars().count())
        }
    })
    .await??;
    Ok(count)
}

#[tauri::command]
async fn search_capture_texts(
    state: State<'_, Desktop>,
    query: String,
) -> Ui<HashMap<i64, String>> {
    Ok(state.library.lock().search_ocr(&query)?)
}

#[tauri::command]
async fn set_capture_kept(app: AppHandle, ids: Vec<i64>, kept: bool) -> Ui<()> {
    app.state::<Desktop>()
        .library
        .lock()
        .set_kept(&ids, kept, now())?;
    app.emit_to("main", "library-changed", ())?;
    Ok(())
}

#[tauri::command]
async fn rename_capture(app: AppHandle, id: i64, name: String) -> Ui<String> {
    let renamed = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || -> Result<String> {
            let state = app.state::<Desktop>();
            let drag = state.dragging.lock();
            if drag.is_some() {
                return Err(anyhow!("파일을 끌어 놓은 뒤 이름을 변경하세요."));
            }
            let renamed = state.library.lock().rename(id, &name)?;
            if let Some(toast) = state.toast.lock().as_mut() {
                if toast.id == id {
                    toast.name.clone_from(&renamed);
                }
            }
            Ok(renamed)
        }
    })
    .await??;
    app.emit_to("main", "library-changed", ())?;
    Ok(renamed)
}

#[tauri::command]
async fn open_preview(app: AppHandle, id: i64) -> Ui<()> {
    let state = app.state::<Desktop>();
    let item = state.library.lock().get(id)?;
    let monitor = match window(&app, "main")?.current_monitor()? {
        Some(monitor) => monitor,
        None => capture::pointer_monitor(&app)?,
    };
    let area = monitor
        .work_area()
        .size
        .to_logical::<f64>(monitor.scale_factor());
    let (w, size) = match app.get_webview_window("preview") {
        Some(existing) => {
            let size = existing.inner_size()?.to_logical::<f64>(existing.scale_factor()?);
            (existing, size)
        }
        None => (
            WebviewWindowBuilder::from_config(&app, window_config(&app, "preview")?)?.build()?,
            LogicalSize::new((area.width * 0.85).min(1200.), (area.height * 0.85).min(900.)),
        ),
    };
    if !w.is_maximized()? {
        w.set_size(LogicalSize::new(
            size.width.min(area.width - 24.),
            size.height.min(area.height - 24.),
        ))?;
    }
    center_on_monitor(&w, &monitor)?;
    *state.preview.lock() = Some(item.clone());
    app.emit_to("preview", "preview-changed", item)?;
    w.show()?;
    center_on_monitor(&w, &monitor)?;
    w.set_focus()?;
    Ok(())
}

#[tauri::command]
fn current_preview(state: State<Desktop>) -> Option<Capture> {
    state.preview.lock().clone()
}

#[tauri::command]
fn close_preview(app: AppHandle) -> Ui<()> {
    hide_preview(&app)?;
    let main = window(&app, "main")?;
    if main.is_visible()? {
        main.set_focus()?;
    }
    Ok(())
}

fn hide_preview(app: &AppHandle) -> Result<()> {
    if let Some(w) = app.get_webview_window("preview") {
        w.hide()?;
        *app.state::<Desktop>().preview.lock() = None;
        app.emit_to("preview", "preview-changed", ())?;
    }
    Ok(())
}

#[tauri::command]
async fn open_editor(
    app: AppHandle,
    capture_id: Option<i64>,
    capture_ids: Option<Vec<i64>>,
) -> Ui<()> {
    let state = app.state::<Desktop>();
    let mut ids = capture_ids.unwrap_or_else(|| capture_id.into_iter().collect());
    let mut seen = std::collections::HashSet::new();
    ids.retain(|id| seen.insert(*id));
    if ids.is_empty() {
        return Err(anyhow!("편집할 캡처를 선택하세요.").into());
    }
    let captures = {
        let library = state.library.lock();
        ids.into_iter()
            .map(|id| library.get(id))
            .collect::<Result<Vec<_>>>()?
    };
    cancel(&app, None)?;
    dismiss_toast(&app, None)?;
    *state.editing.lock() = Some(captures.clone());
    let w = match app.get_webview_window("editor") {
        Some(existing) => existing,
        None => WebviewWindowBuilder::from_config(&app, window_config(&app, "editor")?)?.build()?,
    };
    let monitor = capture::pointer_monitor(&app)?;
    center_on_monitor(&w, &monitor)?;
    w.show()?;
    center_on_monitor(&w, &monitor)?;
    w.set_focus()?;
    app.emit_to("editor", "edit-capture", captures)?;
    hide_preview(&app)?;
    Ok(())
}

#[tauri::command]
fn current_edit_capture(state: State<Desktop>) -> Option<Vec<Capture>> {
    state.editing.lock().clone()
}

#[tauri::command]
fn close_editor(app: AppHandle) -> Ui<()> {
    *app.state::<Desktop>().editing.lock() = None;
    if let Some(w) = app.get_webview_window("editor") {
        w.hide()?;
    }
    Ok(())
}

#[tauri::command]
async fn save_annotated_capture(app: AppHandle, request: tauri::ipc::Request<'_>) -> Ui<Capture> {
    let id: i64 = request
        .headers()
        .get("x-capture-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok())
        .context("편집할 캡처 ID가 잘못되었습니다.")?;
    let mode = request
        .headers()
        .get("x-save-mode")
        .and_then(|v| v.to_str().ok())
        .context("저장 방식이 필요합니다.")?;
    let batch = mode == "batch-copy";
    let as_copy = matches!(mode, "copy" | "batch-copy");
    if !as_copy && mode != "overwrite" {
        return Err(anyhow!("지원하지 않는 저장 방식입니다.").into());
    }
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(anyhow!("이미지 데이터가 비어 있습니다.").into());
    };
    let png_bytes = bytes.to_vec();
    let (saved, clipboard_err) = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || -> Result<(Capture, Option<String>)> {
            ensure!(!png_bytes.is_empty(), "이미지 데이터가 비어 있습니다.");
            let state = app.state::<Desktop>();
            let drag = state.dragging.lock();
            if drag.is_some() {
                return Err(anyhow!("파일을 끌어 놓은 뒤 다시 저장하세요."));
            }
            let image = image::load_from_memory_with_format(&png_bytes, image::ImageFormat::Png)
                .context("편집한 이미지를 읽을 수 없습니다.")?;
            ensure!(
                image.width() > 0 && image.height() > 0,
                "이미지 크기가 올바르지 않습니다."
            );
            let saved = {
                let mut library = state.library.lock();
                if as_copy {
                    library.save_copy(id, &png_bytes, &image, now())?
                } else {
                    library.overwrite(id, &png_bytes, &image)?
                }
            };
            drop(drag);
            if let Some(toast) = state.toast.lock().as_mut() {
                if toast.id == saved.id {
                    toast.name.clone_from(&saved.name);
                }
            }
            if batch {
                return Ok((saved, None));
            }
            let clipboard_err = copy_pixels(&state, &image.to_rgba8())
                .err()
                .map(|e| e.to_string());
            Ok((saved, clipboard_err))
        }
    })
    .await??;
    if batch {
        let _ = app.state::<Desktop>().ocr_tx.send(saved.id);
        return Ok(saved);
    }
    if as_copy {
        cleanup(&app)?;
    }
    app.emit_to("main", "library-changed", ())?;
    let _ = app.state::<Desktop>().ocr_tx.send(saved.id);
    if let Some(e) = clipboard_err {
        notice(
            &app,
            format!("편집한 PNG를 저장했습니다. 클립보드 복사 실패 · {e}"),
        );
    } else {
        notice(
            &app,
            format!("'{}' 저장 및 클립보드에 복사했어요.", saved.name),
        );
    }
    Ok(saved)
}

#[tauri::command]
async fn delete_captures(app: AppHandle, ids: Vec<i64>) -> Ui<()> {
    let result = {
        let state = app.state::<Desktop>();
        let drag = state.dragging.lock();
        if drag.is_some() {
            return Err(anyhow!("파일을 끌어 놓은 뒤 다시 삭제하세요.").into());
        }
        let result = state.library.lock().trash_selected(&ids, now())?;
        result
    };
    app.emit_to("main", "library-changed", ())?;
    if let Some(error) = result.errors.first() {
        return Err(anyhow!("휴지통으로 보내지 못한 캡처가 있어요. {error}").into());
    }
    Ok(())
}

#[tauri::command]
fn open_folder(state: State<Desktop>) -> Ui<()> {
    let root = state.library.lock().root.clone();
    #[cfg(target_os = "macos")]
    let opener = "/usr/bin/open";
    #[cfg(target_os = "windows")]
    let opener = "explorer.exe";
    #[cfg(target_os = "linux")]
    let opener = "xdg-open";
    std::process::Command::new(opener).arg(root).spawn()?;
    Ok(())
}

#[tauri::command]
fn drag_files(w: WebviewWindow, ids: Vec<i64>) -> Ui<()> {
    Ok(sharing::start(&w, &ids)?)
}

#[derive(Serialize)]
struct Preferences {
    keys: Keys,
    warning: String,
    mac: bool,
}
#[tauri::command]
fn preferences(state: State<Desktop>) -> Preferences {
    let b = state.bindings.lock();
    Preferences {
        keys: b.keys.clone(),
        warning: b.warning.clone(),
        mac: cfg!(target_os = "macos"),
    }
}
#[tauri::command]
fn set_shortcuts(app: AppHandle, keys: Keys) -> Ui<()> {
    shortcuts::configure(&app, keys.clone())?;
    let items = app.state::<TrayActions>();
    items.history.set_accelerator(Some(keys.history))?;
    items.capture.set_accelerator(Some(keys.capture))?;
    Ok(())
}

struct TrayActions {
    history: tauri::menu::MenuItem<tauri::Wry>,
    capture: tauri::menu::MenuItem<tauri::Wry>,
}

fn tray(app: &AppHandle) -> Result<()> {
    use tauri::menu::{MenuBuilder, MenuItem};
    let (history_key, capture_key) = app.state::<Desktop>().bindings.lock().tray_shortcuts();
    let items = TrayActions {
        history: MenuItem::with_id(app, "history", "SnapContext 열기", true, history_key)?,
        capture: MenuItem::with_id(app, "capture", "새 캡처", true, capture_key)?,
    };
    let menu = MenuBuilder::new(app)
        .item(&items.history)
        .item(&items.capture)
        .separator()
        .text("quit", "종료")
        .build()?;
    app.manage(items);
    tauri::tray::TrayIconBuilder::with_id("snapcontext")
        .icon(tauri::image::Image::from_bytes(include_bytes!(
            "../icons/32x32.png"
        ))?)
        .tooltip("SnapContext")
        .menu(&menu)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "capture" => trigger_capture(app),
            "history" => {
                if let Err(e) = history(app) {
                    notice(app, e.to_string());
                }
            }
            "quit" => app.exit(0),
            _ => (),
        })
        .build(app)?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let _ = history(app);
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, key, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let Some(state) = app.try_state::<Desktop>() else {
                        return;
                    };
                    let capture = state.bindings.lock().is_capture(key);
                    if capture {
                        trigger_capture(app);
                    } else if let Err(e) = history(app) {
                        notice(app, e.to_string());
                    }
                })
                .build(),
        )
        .setup(|app| {
            let paths = app.path();
            let pictures = paths.picture_dir()
                .or_else(|_| paths.home_dir().map(|p| p.join("Pictures")))?;
            #[cfg(target_os = "macos")]
            let destination = paths.desktop_dir()?;
            #[cfg(not(target_os = "macos"))]
            let destination = pictures.join("Screenshots");
            let lib = Library::open_at(pictures.join("SnapContext"), destination, &paths.app_local_data_dir()?)?;
            let defaults = Keys::defaults();
            let keys = Keys {
                capture: lib.setting("capture_key")?.unwrap_or(defaults.capture),
                history: lib.setting("history_key")?.unwrap_or(defaults.history),
            };
            let (ocr_tx, ocr_rx) = mpsc::channel::<i64>();
            app.manage(Desktop {
                library: Mutex::new(lib),
                bindings: Mutex::new(Bindings {
                    keys,
                    active: Vec::new(),
                    warning: String::new(),
                }),
                stage: Mutex::new(Stage::Idle),
                capture_preparation: Mutex::new(()),
                sequence: AtomicU64::new(0),
                clipboard: Mutex::new(None),
                toast: Mutex::new(None),
                toast_hover: Mutex::new((false, 0)),
                layouts: Mutex::new(VecDeque::new()),
                preview: Mutex::new(None),
                editing: Mutex::new(None),
                dragging: Mutex::new(None),
                ocr_tx,
            });
            shortcuts::initial(app.handle());
            WebviewWindowBuilder::from_config(app.handle(), window_config(app.handle(), "main")?)?
                .build()?;
            #[cfg(target_os = "macos")]
            configure_spaces(app.handle())?;
            #[cfg(target_os = "linux")]
            for label in ["main", "toast"] {
                sharing::connect_gtk(&window(app.handle(), label)?)?;
            }
            tray(app.handle())?;
            if let Some(primary) = app.primary_monitor()? {
                show_history(app.handle(), &primary, None)?;
            } else {
                history(app.handle())?;
            }
            let handle = app.handle().clone();
            tauri::async_runtime::spawn_blocking(move || -> Result<()> {
                let state = handle.state::<Desktop>();
                let _preparation = state.capture_preparation.lock();
                capture_window_labels(&handle, handle.available_monitors()?.len())?;
                Ok(())
            });
            let handle = app.handle().clone();
            thread::spawn(move || loop {
                if let Err(e) = cleanup(&handle) {
                    notice(&handle, e.to_string());
                }
                thread::sleep(Duration::from_secs(15));
            });
            let ocr_handle = app.handle().clone();
            let _ = thread::Builder::new().name("snap-ocr".into()).spawn(move || {
                let mut queue = VecDeque::new();
                let mut queued = HashSet::new();
                while let Ok(first) = ocr_rx.recv() {
                    if queued.insert(first) {
                        queue.push_back(first);
                    }
                    while let Ok(more) = ocr_rx.try_recv() {
                        if queued.insert(more) {
                            queue.push_back(more);
                        }
                    }
                    while let Some(id) = queue.pop_front() {
                        queued.remove(&id);
                        run_ocr_for_capture(&ocr_handle, id);
                        while let Ok(more) = ocr_rx.try_recv() {
                            if queued.insert(more) {
                                queue.push_back(more);
                            }
                        }
                        thread::sleep(Duration::from_millis(50));
                    }
                }
            });
            let state = app.state::<Desktop>();
            if let Ok(pending_ids) = state.library.lock().pending_ocr_ids(200) {
                for id in pending_ids {
                    let _ = state.ocr_tx.send(id);
                }
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                if w.label() == CAPTURE_WINDOW || w.label().starts_with(CAPTURE_WINDOW_PREFIX) {
                    let _ = cancel(w.app_handle(), None);
                } else {
                    if w.label() == "preview" {
                        let _ = hide_preview(w.app_handle());
                        return;
                    }
                    if w.label() == "editor" {
                        *w.app_handle().state::<Desktop>().editing.lock() = None;
                    }
                    let _ = w.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            start_capture,
            capture_info,
            capture_preview,
            reveal_capture,
            set_capture_mode,
            cancel_capture,
            finish_capture,
            capture_failed,
            open_history,
            hide_history,
            last_toast,
            present_toast,
            set_toast_hover,
            list_captures,
            thumbnail,
            preview_capture,
            preview_text,
            copy_selected_text,
            open_capture,
            copy_capture,
            copy_capture_text,
            search_capture_texts,
            set_capture_kept,
            rename_capture,
            open_preview,
            current_preview,
            close_preview,
            open_editor,
            current_edit_capture,
            close_editor,
            save_annotated_capture,
            delete_captures,
            open_folder,
            drag_files,
            preferences,
            set_shortcuts
        ])
        .run(tauri::generate_context!())
        .expect("SnapContext 실행 실패");
}
