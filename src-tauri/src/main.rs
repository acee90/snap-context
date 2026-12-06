#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod library;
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
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::Duration,
};
use tauri::{
    AppHandle, Emitter, LogicalSize, LogicalUnit, Manager, PhysicalPosition, PhysicalSize, State,
    WebviewWindow, WindowEvent, WindowSizeConstraints,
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
    Picking(Box<Frame>),
    Saving { queued: bool },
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
    sequence: AtomicU64,
    clipboard: Mutex<Option<Clipboard>>,
    toast: Mutex<Option<Toast>>,
    dragging: Mutex<Vec<PathBuf>>,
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

fn cancel(app: &AppHandle) -> Result<()> {
    let state = app.state::<Desktop>();
    {
        let mut stage = state.stage.lock();
        match &mut *stage {
            Stage::Saving { queued } => *queued = false,
            _ => *stage = Stage::Idle,
        }
    }
    window(app, "capture")?.hide()?;
    app.emit_to("capture", "capture-closed", ())?;
    Ok(())
}

fn history(app: &AppHandle) -> Result<()> {
    cancel(app)?;
    dismiss_toast(app)?;
    let w = window(app, "main")?;
    corner(&w, &capture::pointer_monitor(app)?)?;
    w.show()?;
    w.set_focus()?;
    app.emit_to("main", "show-history", ())?;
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
        let monitor = capture::pointer_monitor(app)?;
        let mode = state
            .library
            .lock()
            .setting("mode")?
            .unwrap_or_else(|| "region".into());
        dismiss_toast(app)?;
        window(app, "main")?.hide()?;
        // Wait for the compositor to present the desktop before freezing the pixels.
        thread::sleep(Duration::from_millis(170));
        let frame = Frame::grab(monitor, token, mode)?;
        {
            let mut stage = state.stage.lock();
            if !matches!(*stage,Stage::Loading(t) if t==token) {
                return Ok(());
            }
            *stage = Stage::Picking(Box::new(frame));
        }
        app.emit_to("capture", "capture-ready", token)?;
        Ok(())
    })();
    if let Err(error) = start {
        let mut stage = state.stage.lock();
        let current = match &*stage {
            Stage::Loading(t) => *t == token,
            Stage::Picking(f) => f.info.token == token,
            _ => false,
        };
        if current {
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
    if !drag.is_empty() {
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

fn preview_size(width: u32, height: u32) -> LogicalSize<u32> {
    // Fit the full image inside 176 × 112 points, with a three-point frame on each side.
    let scale = (176.0 / f64::from(width.max(1)))
        .min(112.0 / f64::from(height.max(1)))
        .min(1.0);
    let edge = |v: u32| (f64::from(v) * scale).round().max(24.0) as u32 + 6;
    LogicalSize::new(edge(width), edge(height))
}

fn dismiss_toast(app: &AppHandle) -> Result<()> {
    app.state::<Desktop>().toast.lock().take();
    window(app, "toast")?.hide()?;
    Ok(())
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
    let physical = size.to_physical(info.monitor.scale_factor());
    corner_with_size(&toast, &info.monitor, physical)?;
    toast.show()?;
    // Some window managers choose their own position when mapping a window for the first time.
    corner_with_size(&toast, &info.monitor, physical)?;
    drop(pending);
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(5));
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let state = handle.state::<Desktop>();
            let mut pending = state.toast.lock();
            if pending.as_ref().is_some_and(|t| t.id == id) {
                pending.take();
                if let Ok(w) = window(&handle, "toast") {
                    let _ = w.hide();
                }
            }
        });
    });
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
fn capture_info(state: State<Desktop>) -> Option<FrameInfo> {
    match &*state.stage.lock() {
        Stage::Picking(f) => Some(f.info.clone()),
        _ => None,
    }
}

#[tauri::command]
fn capture_preview(state: State<Desktop>, token: u64) -> Ui<tauri::ipc::Response> {
    match &*state.stage.lock() {
        Stage::Picking(f) if f.info.token == token => {
            Ok(tauri::ipc::Response::new(f.preview.clone()))
        }
        _ => Err(anyhow!("이미 닫힌 캡처입니다.").into()),
    }
}

#[tauri::command]
fn reveal_capture(app: AppHandle, token: u64) -> Ui<()> {
    let state = app.state::<Desktop>();
    let m = match &*state.stage.lock() {
        Stage::Picking(f) if f.info.token == token => f.monitor.clone(),
        _ => return Ok(()),
    };
    let w = window(&app, "capture")?;
    locate(&w, &m, *m.position())?;
    if cfg!(target_os = "macos") {
        w.set_size(m.size().to_logical::<f64>(m.scale_factor()))?;
    } else {
        w.set_size(*m.size())?;
    }
    w.show()?;
    w.set_focus()?;
    Ok(())
}

#[tauri::command]
fn cancel_capture(app: AppHandle) -> Ui<()> {
    Ok(cancel(&app)?)
}

fn finish(app: &AppHandle, token: u64, selection: Selection) -> Result<()> {
    let state = app.state::<Desktop>();
    let frame = {
        let mut stage = state.stage.lock();
        ensure!(
            matches!(&*stage,Stage::Picking(f) if f.info.token==token),
            "이미 닫힌 캡처입니다."
        );
        let Stage::Picking(f) = std::mem::replace(&mut *stage, Stage::Saving { queued: false })
        else {
            unreachable!()
        };
        f
    };
    let result = (|| -> Result<()> {
        window(app, "capture")?.hide()?;
        app.emit_to("capture", "capture-closed", ())?;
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
async fn finish_capture(app: AppHandle, token: u64, selection: Selection) -> Ui<()> {
    let result = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || finish(&app, token, selection)
    })
    .await?;
    if let Err(e) = result {
        report(&app, e);
    }
    Ok(())
}

#[tauri::command]
fn capture_failed(app: AppHandle, message: String) {
    report(&app, anyhow!("캡처 미리보기를 열 수 없습니다. {message}"));
}

#[tauri::command]
fn open_history(app: AppHandle) -> Ui<()> {
    Ok(history(&app)?)
}

#[tauri::command]
fn hide_history(app: AppHandle) -> Ui<()> {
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
async fn copy_capture(state: State<'_, Desktop>, id: i64) -> Ui<()> {
    let path = state.library.lock().path(id)?;
    Ok(copy_pixels(&state, &image::open(path)?.into_rgba8())?)
}

#[tauri::command]
async fn schedule_deletion(app: AppHandle, ids: Vec<i64>, at: Option<i64>) -> Ui<()> {
    app.state::<Desktop>()
        .library
        .lock()
        .schedule(&ids, at, now())?;
    app.emit_to("main", "library-changed", ())?;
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
fn drag_files(app: AppHandle, ids: Vec<i64>) -> Ui<()> {
    Ok(sharing::start(&app, &ids)?)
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
    Ok(shortcuts::configure(&app, keys)?)
}

fn tray(app: &AppHandle) -> Result<()> {
    use tauri::menu::MenuBuilder;
    let menu = MenuBuilder::new(app)
        .text("capture", "새 캡처")
        .text("history", "최근 캡처")
        .separator()
        .text("quit", "SnapContext 종료")
        .build()?;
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
            let lib = Library::open(
                paths
                    .picture_dir()
                    .or_else(|_| paths.home_dir().map(|p| p.join("Pictures")))?
                    .join("SnapContext"),
                &paths.app_local_data_dir()?,
            )?;
            let defaults = Keys::defaults();
            let keys = Keys {
                capture: lib.setting("capture_key")?.unwrap_or(defaults.capture),
                history: lib.setting("history_key")?.unwrap_or(defaults.history),
            };
            app.manage(Desktop {
                library: Mutex::new(lib),
                bindings: Mutex::new(Bindings {
                    keys,
                    active: Vec::new(),
                    warning: String::new(),
                }),
                stage: Mutex::new(Stage::Idle),
                sequence: AtomicU64::new(0),
                clipboard: Mutex::new(None),
                toast: Mutex::new(None),
                dragging: Mutex::new(Vec::new()),
            });
            shortcuts::initial(app.handle());
            #[cfg(target_os = "linux")]
            sharing::connect_gtk(app.handle())?;
            tray(app.handle())?;
            history(app.handle())?;
            let handle = app.handle().clone();
            thread::spawn(move || loop {
                if let Err(e) = cleanup(&handle) {
                    notice(&handle, e.to_string());
                }
                thread::sleep(Duration::from_secs(15));
            });
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                if w.label() == "capture" {
                    let _ = cancel(w.app_handle());
                } else {
                    let _ = w.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            start_capture,
            capture_info,
            capture_preview,
            reveal_capture,
            cancel_capture,
            finish_capture,
            capture_failed,
            open_history,
            hide_history,
            last_toast,
            present_toast,
            list_captures,
            thumbnail,
            copy_capture,
            schedule_deletion,
            open_folder,
            drag_files,
            preferences,
            set_shortcuts
        ])
        .run(tauri::generate_context!())
        .expect("SnapContext 실행 실패");
}
