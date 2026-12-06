use crate::{window, Desktop};
use anyhow::{ensure, Result};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

pub fn start(app: &AppHandle, ids: &[i64]) -> Result<()> {
    ensure!(!ids.is_empty(), "캡처를 먼저 선택하세요.");
    let state = app.state::<Desktop>();
    let mut active = state.dragging.lock();
    if !active.is_empty() {
        return Ok(());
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
    *active = files.clone();
    drop(active);
    let result = native_drag(app, files, icon);
    if result.is_err() {
        state.dragging.lock().clear();
    }
    result
}

#[cfg(not(target_os = "linux"))]
fn native_drag(app: &AppHandle, files: Vec<PathBuf>, icon: Vec<u8>) -> Result<()> {
    let finished = app.clone();
    drag::start_drag(
        &window(app, "main")?,
        drag::DragItem::Files(files),
        drag::Image::Raw(icon),
        move |_, _| finished.state::<Desktop>().dragging.lock().clear(),
        Default::default(),
    )?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn connect_gtk(app: &AppHandle) -> Result<()> {
    use gtk::prelude::*;
    let widget = window(app, "main")?.gtk_window()?;
    let source = app.clone();
    widget.connect_drag_data_get(move |_, _, data, _, _| {
        let state = source.state::<Desktop>();
        let paths = state.dragging.lock();
        let uris: Vec<_> = paths
            .iter()
            .map(|p| gtk::gio::File::for_path(p).uri())
            .collect();
        data.set_uris(&uris.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    });
    let finished = app.clone();
    widget.connect_drag_end(move |_, _| finished.state::<Desktop>().dragging.lock().clear());
    Ok(())
}

#[cfg(target_os = "linux")]
fn native_drag(app: &AppHandle, _files: Vec<PathBuf>, icon: Vec<u8>) -> Result<()> {
    use anyhow::Context;
    use gtk::{gdk, gdk_pixbuf::PixbufLoader, prelude::*, TargetEntry, TargetFlags, TargetList};
    let widget = window(app, "main")?.gtk_window()?;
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
