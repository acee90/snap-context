use crate::Desktop;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

#[derive(Clone, Serialize, Deserialize)]
pub struct Keys {
    pub capture: String,
    pub history: String,
}

impl Keys {
    pub fn defaults() -> Self {
        let modifier = if cfg!(target_os = "macos") {
            "Command"
        } else {
            "Control"
        };
        Self {
            capture: format!("{modifier}+Shift+7"),
            history: format!("{modifier}+Shift+8"),
        }
    }

    fn parsed(&self) -> Result<[Shortcut; 2]> {
        let capture: Shortcut = self.capture.parse().context("캡처 단축키를 확인하세요.")?;
        let history: Shortcut = self
            .history
            .parse()
            .context("히스토리 단축키를 확인하세요.")?;
        ensure!(capture != history, "서로 다른 단축키를 지정하세요.");
        ensure!(
            !capture.mods.is_empty() && !history.mods.is_empty(),
            "전역 단축키에는 조합 키가 필요합니다."
        );
        Ok([capture, history])
    }
}

pub struct Bindings {
    pub keys: Keys,
    pub active: Vec<Shortcut>,
    pub warning: String,
}

impl Bindings {
    pub fn is_capture(&self, key: &Shortcut) -> bool {
        self.keys
            .capture
            .parse::<Shortcut>()
            .is_ok_and(|v| v == *key)
    }
}

// Register replacements first so a conflict leaves the working shortcuts available.
pub fn configure(app: &AppHandle, keys: Keys) -> Result<()> {
    let wanted = keys.parsed()?;
    let state = app.state::<Desktop>();
    let mut current = state.bindings.lock();
    let global = app.global_shortcut();
    let mut added = Vec::new();
    let register = (|| -> Result<()> {
        for (i, key) in wanted.iter().enumerate() {
            if !current.active.contains(key) {
                global.register(*key).with_context(|| {
                    format!(
                        "{} 단축키를 등록할 수 없습니다. 다른 조합을 선택하세요.",
                        if i == 0 { "캡처" } else { "히스토리" }
                    )
                })?;
                added.push(*key);
            }
        }
        state.library.lock().settings(&[
            ("capture_key", &keys.capture),
            ("history_key", &keys.history),
        ])?;
        Ok(())
    })();
    if let Err(e) = register {
        for key in added {
            let _ = global.unregister(key);
        }
        return Err(e);
    }
    for key in &current.active {
        if !wanted.contains(key) {
            global.unregister(*key)?;
        }
    }
    current.keys = keys;
    current.active = wanted.to_vec();
    current.warning.clear();
    Ok(())
}

pub fn initial(app: &AppHandle) {
    let state = app.state::<Desktop>();
    let mut current = state.bindings.lock();
    match current.keys.parsed() {
        Ok(keys) => {
            for (i, key) in keys.into_iter().enumerate() {
                if app.global_shortcut().register(key).is_ok() {
                    current.active.push(key);
                } else {
                    current.warning.push_str(if i == 0 {
                        "캡처 단축키 충돌. "
                    } else {
                        "히스토리 단축키 충돌. "
                    });
                }
            }
            if !current.warning.is_empty() {
                current.warning.push_str("설정에서 다른 조합을 지정하세요.");
            }
        }
        Err(e) => current.warning = e.to_string(),
    }
}
