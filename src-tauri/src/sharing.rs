use crate::{dismiss_toast, refresh_toast, Desktop};
use anyhow::{ensure, Result};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, WebviewWindow};

pub struct ActiveDrag {
    #[cfg(target_os = "linux")]
    files: Vec<PathBuf>,
    /// Whether the capture is dragged out of the bottom-right window.
    pub from_toast: bool,
}

pub fn start(source: &WebviewWindow, ids: &[i64]) -> Result<()> {
    ensure!(!ids.is_empty(), "캡처를 먼저 선택하세요.");
    let app = source.app_handle();
    let state = app.state::<Desktop>();
    let mut active = state.dragging.lock();
    if active.is_some() {
        return Ok(());
    }
    let from_toast = source.label() == "toast";
    if from_toast {
        let shown = state.toast.lock().id;
        ensure!(shown.is_some_and(|id| ids == [id]), "캡처 미리보기가 닫혔어요.");
    } else {
        ensure!(source.label() == "main", "캡처 파일을 끌 수 없는 창입니다.");
    }
    let (files, icon) = {
        let lib = state.library.lock();
        (
            ids.iter()
                .map(|&id| lib.path(id))
                .collect::<Result<Vec<PathBuf>>>()?,
            lib.thumbnail(ids[0])?,
        )
    };
    *active = Some(ActiveDrag {
        #[cfg(target_os = "linux")]
        files: files.clone(),
        from_toast,
    });
    drop(active);
    let result = native_drag(source, files, icon);
    if result.is_err() {
        finish(app, false);
    }
    result
}

fn finish(app: &AppHandle, dropped: bool) {
    let active = app.state::<Desktop>().dragging.lock().take();
    if !active.is_some_and(|drag| drag.from_toast) {
        return;
    }
    // A drag that missed its target can be tried again.
    let _ = if dropped { dismiss_toast(app) } else { refresh_toast(app) };
}

#[cfg(not(target_os = "linux"))]
fn native_drag(source: &WebviewWindow, files: Vec<PathBuf>, icon: Vec<u8>) -> Result<()> {
    let app = source.app_handle().clone();
    drag::start_drag(
        source,
        drag::DragItem::Files(files),
        drag::Image::Raw(icon),
        move |result, _| finish(&app, matches!(result, drag::DragResult::Dropped)),
        Default::default(),
    )?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn connect_gtk(source: &WebviewWindow) -> Result<()> {
    use gtk::prelude::*;
    let widget = source.gtk_window()?;
    let app = source.app_handle().clone();
    let finished = app.clone();
    widget.connect_drag_data_get(move |_, _, data, _, _| {
        let state = app.state::<Desktop>();
        let active = state.dragging.lock();
        if let Some(drag) = active.as_ref() {
            let uris: Vec<_> = drag
                .files
                .iter()
                .map(|p| gtk::gio::File::for_path(p).uri())
                .collect();
            data.set_uris(&uris.iter().map(|s| s.as_str()).collect::<Vec<_>>());
        }
    });
    widget.connect_drag_end(move |_, _| finish(&finished, true));
    Ok(())
}

#[cfg(target_os = "linux")]
fn native_drag(source: &WebviewWindow, _files: Vec<PathBuf>, icon: Vec<u8>) -> Result<()> {
    use anyhow::Context;
    use gtk::{gdk, gdk_pixbuf::PixbufLoader, prelude::*, TargetEntry, TargetFlags, TargetList};
    let widget = source.gtk_window()?;
    let targets = TargetList::new(&[TargetEntry::new("text/uri-list", TargetFlags::empty(), 0)]);
    let context = widget
        .drag_begin_with_coordinates(&targets, gdk::DragAction::COPY, 1, None, -1, -1)
        .context("파일 드래그를 시작할 수 없습니다.")?;
    let loader = PixbufLoader::new();
    if loader.write(&icon).is_ok() && loader.close().is_ok() {
        if let Some(image) = loader.pixbuf() {
            context.drag_set_icon_pixbuf(&image, 0, 0);
        }
    }
    Ok(())
}
