#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod library;
#[cfg(target_os = "macos")]
mod mac_spaces;
mod ocr;
mod sharing;
mod shortcuts;
mod tagging;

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

/// The bottom-right window: the latest capture, or a short note after copying without saving.
#[derive(Default)]
struct Toast {
    id: Option<i64>,
    copied: bool,
    monitor: Option<tauri::Monitor>,
    revision: u64,
}

#[derive(Clone, Serialize)]
struct ToastView {
    revision: u64,
    item: Option<Capture>,
    copied: bool,
}

#[derive(Clone, Serialize)]
struct Preview {
    items: Vec<Capture>,
    edit: bool,
}

struct Desktop {
    library: Mutex<Library>,
    bindings: Mutex<Bindings>,
    stage: Mutex<Stage>,
    capture_preparation: Mutex<()>,
    sequence: AtomicU64,
    clipboard: Mutex<Option<Clipboard>>,
    toast: Mutex<Toast>,
    toast_hover: Mutex<(bool, u64)>,
    layouts: Mutex<VecDeque<(String, Vec<ocr::TextBox>)>>,
    preview: Mutex<Option<Preview>>,
    dragging: Mutex<Option<sharing::ActiveDrag>>,
    ocr_tx: mpsc::Sender<i64>,
    tagger: tagging::Tagger,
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
        let w = window(app, label)?;
        w.hide()?;
        #[cfg(target_os = "linux")]
        w.set_fullscreen(false)?;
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
fn present_on_desktop(w: &WebviewWindow) -> Result<()> {
    fn order(w: &WebviewWindow, main: objc2::MainThreadMarker) -> Result<()> {
        // The webview owns the NSWindow throughout this main-thread call.
        let native = unsafe { &*w.ns_window()?.cast::<objc2_app_kit::NSWindow>() };
        let picker = w.label() == CAPTURE_WINDOW || w.label().starts_with(CAPTURE_WINDOW_PREFIX);
        ensure!(
            mac_spaces::present(native, picker, main),
            "현재 데스크탑에 창을 표시할 수 없습니다."
        );
        Ok(())
    }

    if let Some(main) = objc2::MainThreadMarker::new() {
        return order(w, main);
    }
    // Preview creation runs on worker threads. Finish ordering
    // before the caller requests focus or sends data to the webview.
    let (tx, rx) = mpsc::channel();
    let window = w.clone();
    w.run_on_main_thread(move || {
        let result = objc2::MainThreadMarker::new()
            .context("창은 메인 스레드에서 열어야 합니다.")
            .and_then(|main| order(&window, main));
        let _ = tx.send(result);
    })?;
    rx.recv()?
}

#[cfg(not(target_os = "macos"))]
fn present_on_desktop(w: &WebviewWindow) -> Result<()> {
    Ok(w.show()?)
}

fn history(app: &AppHandle) -> Result<()> {
    show_history(app, &capture::pointer_monitor(app)?, None)
}

fn show_history(app: &AppHandle, monitor: &tauri::Monitor, capture_id: Option<i64>) -> Result<()> {
    cancel(app, None)?;
    dismiss_toast(app)?;
    hide_preview(app)?;
    let w = window(app, "main")?;
    // Opening the library starts at the newest capture; an open one keeps its selection.
    let latest = capture_id.is_none() && !w.is_visible()?;
    corner(&w, monitor)?;
    present_on_desktop(&w)?;
    corner(&w, monitor)?;
    w.set_focus()?;
    app.emit_to("main", "show-history", (capture_id, latest))?;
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
            || app.get_webview_window("preview").is_some_and(|w| w.is_visible().unwrap_or(true));
        {
            let stage = state.stage.lock();
            if !matches!(*stage, Stage::Loading(t) if t == token) {
                return Ok(());
            }
            dismiss_toast(app)?;
            main.hide()?;
            hide_preview(app)?;
        }
        // A synchronous window query lets the event loop process queued hide requests first.
        main.is_visible()?;
        if let Some(preview) = app.get_webview_window("preview") {
            let _ = preview.is_visible();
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

/// Lets desktops without global shortcuts (Wayland) start a capture from a system shortcut.
const CAPTURE_ARG: &str = "--capture";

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

/// The window keeps one size whatever the screenshot's aspect ratio; the image is letterboxed
/// inside it.
const TOAST_SIZE: LogicalSize<u32> = LogicalSize::new(188, 174);
const TOAST_TIME: Duration = Duration::from_secs(7);
const COPIED_SIZE: LogicalSize<u32> = LogicalSize::new(196, 44);
const COPIED_TIME: Duration = Duration::from_secs(2);

/// Hides the window and stops its timer. The capture comes back with `refresh_toast`.
fn hide_toast(app: &AppHandle) -> Result<()> {
    {
        let state = app.state::<Desktop>();
        let mut hover = state.toast_hover.lock();
        hover.0 = false;
        hover.1 = hover.1.wrapping_add(1);
    }
    Ok(window(app, "toast")?.hide()?)
}

fn dismiss_toast(app: &AppHandle) -> Result<()> {
    let state = app.state::<Desktop>();
    let mut toast = state.toast.lock();
    toast.id = None;
    toast.copied = false;
    toast.revision += 1;
    hide_toast(app)
}

/// Sends the current capture to the window, which calls `present_toast` once it has drawn it.
fn refresh_toast(app: &AppHandle) -> Result<()> {
    let view = toast_view(&app.state::<Desktop>());
    if view.item.is_none() && !view.copied {
        return dismiss_toast(app);
    }
    Ok(app.emit_to("toast", "toast-changed", view)?)
}

fn toast_view(state: &Desktop) -> ToastView {
    let (id, copied, revision) = {
        let mut toast = state.toast.lock();
        toast.revision += 1;
        (toast.id, toast.copied, toast.revision)
    };
    let item = id.and_then(|id| state.library.lock().get(id).ok());
    ToastView {
        revision,
        item,
        copied,
    }
}

fn schedule_toast_dismiss(app: &AppHandle, after: Duration) {
    let target_gen = {
        let state = app.state::<Desktop>();
        let mut hover = state.toast_hover.lock();
        hover.1 = hover.1.wrapping_add(1);
        hover.1
    };
    let handle = app.clone();
    thread::spawn(move || {
        thread::sleep(after);
        let app_ref = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let state = app_ref.state::<Desktop>();
            let (hovered, gen) = *state.toast_hover.lock();
            let dragging = state
                .dragging
                .lock()
                .as_ref()
                .is_some_and(|drag| drag.from_toast);
            if !hovered && gen == target_gen && !dragging {
                let _ = dismiss_toast(&app_ref);
            }
        });
    });
}

#[tauri::command]
fn present_toast(app: AppHandle, revision: u64) -> Ui<()> {
    let state = app.state::<Desktop>();
    // A new capture or the editor may have started while the window was drawing.
    let stage = state.stage.lock();
    if !matches!(*stage, Stage::Idle | Stage::Saving { queued: false })
        || state.preview.lock().is_some()
    {
        return Ok(());
    }
    let current = state.toast.lock();
    if current.revision != revision || (current.id.is_none() && !current.copied) {
        return Ok(());
    }
    let toast = window(&app, "toast")?;
    let (size, time) = if current.copied {
        (COPIED_SIZE, COPIED_TIME)
    } else {
        (TOAST_SIZE, TOAST_TIME)
    };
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
    let monitor = primary
        .as_ref()
        .or(current.monitor.as_ref())
        .context("화면을 찾을 수 없습니다.")?;
    let physical = size.to_physical(monitor.scale_factor());
    corner_with_size(&toast, monitor, physical)?;
    toast.show()?;
    // Some window managers choose their own position when mapping a window for the first time.
    corner_with_size(&toast, monitor, physical)?;
    state.toast_hover.lock().0 = false;
    drop(current);
    drop(stage);
    schedule_toast_dismiss(&app, time);
    Ok(())
}

#[tauri::command]
fn set_toast_hover(app: AppHandle, hovered: bool) -> Ui<()> {
    let state = app.state::<Desktop>();
    if state.toast.lock().id.is_none() {
        return Ok(());
    }
    if hovered {
        let mut hover = state.toast_hover.lock();
        hover.0 = true;
        hover.1 = hover.1.wrapping_add(1);
    } else {
        state.toast_hover.lock().0 = false;
        schedule_toast_dismiss(&app, TOAST_TIME);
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
        present_on_desktop(&w)?;
        // Without this the desktop's top bar and dock push the picker off the captured image.
        #[cfg(target_os = "linux")]
        w.set_fullscreen(true)?;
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

/// Copies the selection, and with `save` also keeps it as a capture and shows it bottom-right.
fn finish(
    app: &AppHandle,
    label: &str,
    token: u64,
    selection: Selection,
    save: bool,
) -> Result<()> {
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
        state.library.lock().settings(&[("mode", mode)])?;
        if !save {
            copy_pixels(&state, &shot.pixels).context("클립보드에 복사하지 못했습니다.")?;
            {
                let mut toast = state.toast.lock();
                toast.id = None;
                toast.copied = true;
                toast.monitor = Some(monitor);
            }
            return refresh_toast(app);
        }
        let id = state
            .library
            .lock()
            .save(&shot.pixels, &shot.title, &shot.app, now())?;
        app.emit_to("main", "library-changed", ())?;
        let _ = state.ocr_tx.send(id);
        cleanup(app)?;
        if let Err(e) = copy_pixels(&state, &shot.pixels) {
            history(app)?;
            notice(app, format!("PNG를 저장했습니다. 클립보드 복사 실패 · {e}"));
        } else if !window(app, "main")?.is_visible()? {
            {
                let mut toast = state.toast.lock();
                toast.id = Some(id);
                toast.copied = false;
                toast.monitor = Some(monitor);
            }
            refresh_toast(app)?;
        }
        Ok(())
    })();
    let previous = std::mem::replace(&mut *state.stage.lock(), Stage::Idle);
    if result.is_ok() && matches!(previous, Stage::Saving { queued: true }) {
        trigger_capture(app);
    }
    result
}

/// Only one screen holds the selection, and its window needs the focus for Enter and Ctrl+C.
#[tauri::command]
fn pick_capture(app: AppHandle, w: WebviewWindow, token: u64) -> Ui<()> {
    app.emit("capture-picked", (token, w.label()))?;
    w.set_focus()?;
    Ok(())
}

#[tauri::command]
async fn finish_capture(
    app: AppHandle,
    w: WebviewWindow,
    token: u64,
    selection: Selection,
    save: bool,
) -> Ui<()> {
    let result = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || finish(&app, w.label(), token, selection, save)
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
fn current_toast(state: State<Desktop>) -> ToastView {
    toast_view(&state)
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

fn copy_files(state: &Desktop, paths: &[std::path::PathBuf]) -> Result<()> {
    let mut holder = state.clipboard.lock();
    if holder.is_none() {
        *holder = Some(Clipboard::new()?);
    }
    holder
        .as_mut()
        .context("클립보드를 열 수 없습니다.")?
        .set()
        .file_list(paths)?;
    Ok(())
}

/// Copies one image as pixels, or several as a file list. A clipboard holds a single bitmap,
/// so files are what lets a paste attach every selected capture.
#[tauri::command]
async fn copy_captures(state: State<'_, Desktop>, ids: Vec<i64>) -> Ui<()> {
    if ids.is_empty() {
        return Err(anyhow!("복사할 캡처를 선택하세요.").into());
    }
    let paths = {
        let library = state.library.lock();
        ids.iter()
            .map(|&id| library.path(id))
            .collect::<Result<Vec<_>>>()?
    };
    if let [path] = paths.as_slice() {
        return Ok(copy_pixels(&state, &image::open(path)?.into_rgba8())?);
    }
    Ok(copy_files(&state, &paths)?)
}

/// Copies the image the editor is showing, including unsaved annotations. The body is RGBA pixels.
#[tauri::command]
async fn copy_image(app: AppHandle, request: tauri::ipc::Request<'_>) -> Ui<()> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(anyhow!("이미지 데이터가 비어 있습니다.").into());
    };
    let size = |name: &str| -> Result<u32> {
        Ok(request.headers().get(name).context("이미지 크기가 없습니다.")?.to_str()?.parse()?)
    };
    let (width, height) = (size("x-width")?, size("x-height")?);
    let pixels = bytes.to_vec();
    tauri::async_runtime::spawn_blocking(move || -> Result<()> {
        ensure!(
            width > 0 && height > 0 && pixels.len() as u64 == u64::from(width) * u64::from(height) * 4,
            "편집한 이미지를 읽을 수 없습니다."
        );
        let image = image::RgbaImage::from_raw(width, height, pixels)
            .context("편집한 이미지를 읽을 수 없습니다.")?;
        copy_pixels(&app.state::<Desktop>(), &image)
    })
    .await??;
    Ok(())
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
    // Moves files into or out of the archive.
    cleanup(&app)?;
    if kept {
        for id in ids {
            tagging::enqueue(&app, id);
        }
    }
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
            let mut library = state.library.lock();
            library.rename(id, &name)
        }
    })
    .await??;
    app.emit_to("main", "library-changed", ())?;
    Ok(renamed)
}

#[tauri::command]
async fn open_preview(app: AppHandle, ids: Vec<i64>, edit: bool) -> Ui<()> {
    let state = app.state::<Desktop>();
    let mut seen = HashSet::new();
    let items = {
        let library = state.library.lock();
        ids.into_iter()
            .filter(|id| seen.insert(*id))
            .map(|id| library.get(id))
            .collect::<Result<Vec<_>>>()?
    };
    if items.is_empty() {
        return Err(anyhow!("캡처를 선택하세요.").into());
    }
    cancel(&app, None)?;
    // It returns when the editor closes, so the edited capture can be dragged out.
    app.state::<Desktop>().toast.lock().copied = false;
    hide_toast(&app)?;
    let main = window(&app, "main")?;
    let monitor = match main.current_monitor()? {
        Some(monitor) if main.is_visible()? => monitor,
        _ => capture::pointer_monitor(&app)?,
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
            if cfg!(target_os = "macos") {
                LogicalSize::new((area.width * 0.72).min(960.), (area.height * 0.72).min(700.))
            } else {
                LogicalSize::new((area.width * 0.85).min(1200.), (area.height * 0.85).min(900.))
            },
        ),
    };
    if !w.is_maximized()? {
        w.set_size(LogicalSize::new(
            size.width.min(area.width - 24.),
            size.height.min(area.height - 24.),
        ))?;
    }
    center_on_monitor(&w, &monitor)?;
    let request = Preview { items, edit };
    *state.preview.lock() = Some(request.clone());
    app.emit_to("preview", "preview-changed", request)?;
    present_on_desktop(&w)?;
    center_on_monitor(&w, &monitor)?;
    w.set_focus()?;
    Ok(())
}

#[tauri::command]
fn current_preview(state: State<Desktop>) -> Option<Preview> {
    state.preview.lock().clone()
}

#[tauri::command]
fn close_preview(app: AppHandle) -> Ui<()> {
    hide_preview(&app)?;
    let main = window(&app, "main")?;
    if main.is_visible()? {
        #[cfg(target_os = "macos")]
        present_on_desktop(&main)?;
        main.set_focus()?;
    } else {
        refresh_toast(&app)?;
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
    tagging::enqueue(&app, saved.id);
    if batch {
        let _ = app.state::<Desktop>().ocr_tx.send(saved.id);
        return Ok(saved);
    }
    cleanup(&app)?;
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
    // One that could not be removed stays, so its error message has somewhere to appear.
    let shown = app.state::<Desktop>().toast.lock().id;
    if result.errors.is_empty() && shown.is_some_and(|id| ids.contains(&id)) {
        dismiss_toast(&app)?;
    }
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
#[serde(rename_all = "camelCase")]
struct Preferences {
    keys: Keys,
    /// JSON object of in-app shortcut overrides; the frontend owns its shape.
    app_keys: String,
    warning: String,
    mac: bool,
}
const APP_KEYS_SETTING: &str = "app_keys";
const APP_KEYS_LIMIT: usize = 16 * 1024;

#[tauri::command]
fn preferences(state: State<Desktop>) -> Preferences {
    let app_keys = state
        .library
        .lock()
        .setting(APP_KEYS_SETTING)
        .ok()
        .flatten()
        .unwrap_or_default();
    let b = state.bindings.lock();
    Preferences {
        keys: b.keys.clone(),
        app_keys,
        warning: b.warning.clone(),
        mac: cfg!(target_os = "macos"),
    }
}

/// `keys` are the OS-wide shortcuts. `app_keys` only affects keys read inside Captr's own
/// windows and is never registered with the operating system.
#[tauri::command]
fn set_shortcuts(app: AppHandle, keys: Keys, app_keys: Option<String>) -> Ui<()> {
    if let Some(value) = &app_keys {
        if value.len() > APP_KEYS_LIMIT {
            return Err(anyhow!("단축키 설정이 너무 큽니다.").into());
        }
    }
    shortcuts::configure(&app, keys)?;
    let (history_key, capture_key) = app.state::<Desktop>().bindings.lock().tray_shortcuts();
    let items = app.state::<TrayActions>();
    items.history.set_accelerator(history_key)?;
    items.capture.set_accelerator(capture_key)?;
    if let Some(value) = app_keys {
        app.state::<Desktop>()
            .library
            .lock()
            .settings(&[(APP_KEYS_SETTING, &value)])?;
        app.emit("app-shortcuts-changed", value)?;
    }
    Ok(())
}

struct TrayActions {
    history: tauri::menu::MenuItem<tauri::Wry>,
    capture: tauri::menu::MenuItem<tauri::Wry>,
}

/// Windows shows the tray icon at 16 px times the display scale, and blurs it when it has to resize.
fn tray_icon(app: &AppHandle) -> &'static [u8] {
    let scale = match app.primary_monitor() {
        Ok(Some(monitor)) if cfg!(windows) => monitor.scale_factor(),
        _ => 2.0,
    };
    match (16.0 * scale).round() as u32 {
        ..=16 => include_bytes!("../icons/16x16.png"),
        17..=20 => include_bytes!("../icons/20x20.png"),
        21..=24 => include_bytes!("../icons/24x24.png"),
        _ => include_bytes!("../icons/32x32.png"),
    }
}

fn tray(app: &AppHandle) -> Result<()> {
    use tauri::menu::{MenuBuilder, MenuItem};
    let (history_key, capture_key) = app.state::<Desktop>().bindings.lock().tray_shortcuts();
    let items = TrayActions {
        history: MenuItem::with_id(app, "history", "Captr 열기", true, history_key)?,
        capture: MenuItem::with_id(app, "capture", "새 캡처", true, capture_key)?,
    };
    let menu = MenuBuilder::new(app)
        .item(&items.history)
        .item(&items.capture)
        .separator()
        .text("quit", "종료")
        .build()?;
    app.manage(items);
    tauri::tray::TrayIconBuilder::with_id("captr")
        .icon(tauri::image::Image::from_bytes(tray_icon(app))?)
        .tooltip("Captr")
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
    // Wayland does not let apps place their own windows, so run through XWayland when it is available.
    #[cfg(target_os = "linux")]
    if capture::is_wayland()
        && std::env::var_os("DISPLAY").is_some()
        && std::env::var_os("GDK_BACKEND").is_none()
    {
        std::env::set_var("GDK_BACKEND", "x11");
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if args.iter().any(|arg| arg == CAPTURE_ARG) {
                trigger_capture(app);
            } else {
                let _ = history(app);
            }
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
            // Existing library rows resolve archived and older captures relative to this folder.
            let previous = pictures.join("SnapContext");
            let library_dir = if previous.try_exists()? { previous } else { pictures.join("Captr") };
            let lib = Library::open_at(library_dir, destination, &paths.app_local_data_dir()?)?;
            let defaults = Keys::defaults();
            let keys = Keys {
                capture: lib.setting("capture_key")?.unwrap_or(defaults.capture),
                history: lib.setting("history_key")?.unwrap_or(defaults.history),
            };
            let (ocr_tx, ocr_rx) = mpsc::channel::<i64>();
            let (tagger, tag_rx) = tagging::Tagger::new();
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
                toast: Mutex::default(),
                toast_hover: Mutex::new((false, 0)),
                layouts: Mutex::new(VecDeque::new()),
                preview: Mutex::new(None),
                dragging: Mutex::new(None),
                ocr_tx,
                tagger,
            });
            shortcuts::initial(app.handle());
            let main = WebviewWindowBuilder::from_config(
                app.handle(),
                window_config(app.handle(), "main")?,
            )?;
            #[cfg(target_os = "macos")]
            let main = main.inner_size(380., 380.).min_inner_size(360., 340.);
            main.build()?;
            #[cfg(target_os = "macos")]
            {
                let toast = window(app.handle(), "toast")?;
                let native = unsafe { &*toast.ns_window()?.cast::<objc2_app_kit::NSWindow>() };
                use objc2_app_kit::NSWindowCollectionBehavior as Behavior;
                let mut behavior = native.collectionBehavior();
                behavior.remove(Behavior::FullScreenPrimary | Behavior::FullScreenNone | Behavior::MoveToActiveSpace);
                native.setCollectionBehavior(behavior | Behavior::FullScreenAuxiliary | Behavior::CanJoinAllSpaces);
            }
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
            if std::env::args().any(|arg| arg == CAPTURE_ARG) {
                trigger_capture(app.handle());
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
            tagging::spawn(app.handle(), tag_rx);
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
                        let _ = w.app_handle().emit_to("preview", "request-close", ());
                        return;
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
            pick_capture,
            finish_capture,
            capture_failed,
            open_history,
            hide_history,
            current_toast,
            present_toast,
            set_toast_hover,
            list_captures,
            thumbnail,
            preview_capture,
            preview_text,
            copy_selected_text,
            open_capture,
            copy_capture,
            copy_image,
            copy_captures,
            copy_capture_text,
            search_capture_texts,
            set_capture_kept,
            rename_capture,
            open_preview,
            current_preview,
            close_preview,
            save_annotated_capture,
            delete_captures,
            open_folder,
            drag_files,
            preferences,
            set_shortcuts,
            tagging::tagging_status,
            tagging::tagging_connect,
            tagging::tagging_cancel_connect,
            tagging::tagging_disconnect,
            tagging::tagging_configure,
            tagging::tagging_queue_existing,
            tagging::tagging_resume,
            tagging::tagging_send_now,
            tagging::tagging_report
        ])
        .build(tauri::generate_context!())
        .expect("Captr 실행 실패")
        .run(|_app, _event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                if matches!(*_app.state::<Desktop>().stage.lock(), Stage::Idle) {
                    if let Err(error) = history(_app) {
                        notice(_app, error.to_string());
                    }
                }
            }
        });
}
