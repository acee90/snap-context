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

const CONFLICTS: [&str; 2] = ["캡처 단축키 충돌. ", "히스토리 단축키 충돌. "];
const CONFLICT_HELP: &str = "설정에서 다른 조합을 지정하세요.";

pub struct Bindings {
    pub keys: Keys,
    pub active: Vec<Shortcut>,
    pub warning: String,
}

impl Bindings {
    pub fn tray_shortcuts(&self) -> (Option<String>, Option<String>) {
        let active = |key: &String| {
            key.parse::<Shortcut>()
                .ok()
                .filter(|shortcut| self.active.contains(shortcut))
                .map(|_| key.clone())
        };
        (active(&self.keys.history), active(&self.keys.capture))
    }

    pub fn is_capture(&self, key: &Shortcut) -> bool {
        self.keys
            .capture
            .parse::<Shortcut>()
            .is_ok_and(|v| v == *key)
    }
}

// Register replacements first so a conflict leaves the working shortcuts available.
// Each change is saved by itself, so a key that was already in conflict must not block the others.
pub fn configure(app: &AppHandle, keys: Keys) -> Result<()> {
    let wanted = keys.parsed()?;
    let state = app.state::<Desktop>();
    let mut current = state.bindings.lock();
    let global = app.global_shortcut();
    let mut added = Vec::new();
    let before = current.keys.parsed().ok();
    let mut warning = String::new();
    let register = (|| -> Result<()> {
        for (i, key) in wanted.iter().enumerate() {
            if current.active.contains(key) {
                continue;
            }
            match global.register(*key) {
                Ok(()) => added.push(*key),
                Err(_) if before.is_some_and(|keys| keys[i] == *key) => {
                    warning.push_str(CONFLICTS[i]);
                }
                Err(e) => {
                    return Err(e).with_context(|| {
                        format!(
                            "{} 단축키를 등록할 수 없습니다. 다른 조합을 선택하세요.",
                            if i == 0 { "캡처" } else { "히스토리" }
                        )
                    })
                }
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
    let old = std::mem::take(&mut current.active);
    current.active = wanted
        .into_iter()
        .filter(|key| old.contains(key) || added.contains(key))
        .collect();
    current.keys = keys;
    if !warning.is_empty() {
        warning.push_str(CONFLICT_HELP);
    }
    current.warning = warning;
    for key in old {
        if !wanted.contains(&key) {
            global.unregister(key)?;
        }
    }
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
                    current.warning.push_str(CONFLICTS[i]);
                }
            }
            if !current.warning.is_empty() {
                current.warning.push_str(CONFLICT_HELP);
            }
        }
        Err(e) => current.warning = e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_only_shows_registered_shortcuts_in_menu_order() {
        let keys = Keys::defaults();
        let [capture, history] = keys.parsed().unwrap();
        let mut bindings = Bindings {
            keys: keys.clone(),
            active: vec![history],
            warning: String::new(),
        };
        assert_eq!(
            bindings.tray_shortcuts(),
            (Some(keys.history.clone()), None)
        );
        bindings.active.push(capture);
        std::mem::swap(&mut bindings.keys.capture, &mut bindings.keys.history);
        assert_eq!(
            bindings.tray_shortcuts(),
            (Some(keys.capture), Some(keys.history))
        );
    }
}
