use crate::{dismiss_toast, Desktop};
use anyhow::{ensure, Result};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, WebviewWindow};

pub struct ActiveDrag {
    #[cfg(target_os = "linux")]
    files: Vec<PathBuf>,
    pub toast_id: Option<i64>,
}

pub fn start(source: &WebviewWindow, ids: &[i64]) -> Result<()> {
    ensure!(!ids.is_empty(), "캡처를 먼저 선택하세요.");
    let app = source.app_handle();
    let state = app.state::<Desktop>();
    let mut active = state.dragging.lock();
    if active.is_some() {
        return Ok(());
    }
    let toast_id = if source.label() == "toast" {
        ensure!(
            state.toast.lock().as_ref().is_some_and(|t| ids == [t.id]),
            "캡처 미리보기가 닫혔어요."
        );
        Some(ids[0])
    } else {
        ensure!(source.label() == "main", "캡처 파일을 끌 수 없는 창입니다.");
        None
    };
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
        toast_id,
    });
    drop(active);
    let result = native_drag(source, files, icon);
    if result.is_err() {
        finish(app);
    }
    result
}

fn finish(app: &AppHandle) {
    let active = app.state::<Desktop>().dragging.lock().take();
    if let Some(id) = active.and_then(|drag| drag.toast_id) {
        let _ = dismiss_toast(app, Some(id));
    }
}

#[cfg(not(target_os = "linux"))]
fn native_drag(source: &WebviewWindow, files: Vec<PathBuf>, icon: Vec<u8>) -> Result<()> {
    let app = source.app_handle().clone();
    drag::start_drag(
        source,
        drag::DragItem::Files(files),
        drag::Image::Raw(icon),
        move |_, _| finish(&app),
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
    widget.connect_drag_end(move |_, _| finish(&finished));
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
