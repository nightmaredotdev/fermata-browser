//! Developer tools settings survive closing Still; the rest of the profile does not.
//!
//! WebView2 keeps DevTools settings (the Welcome tab, theme, layout, hidden tabs) in the
//! session profile, which Still deletes on close. On close only those settings are
//! copied to `devtools.json`; the next session's empty profile starts with them.
//! Anything that could name a site (breakpoints, history, searches, addresses) and
//! Microsoft's cached announcements are left out.

use crate::customization::CustomizationConfig;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

const DEVTOOLS_FILE: &str = "devtools.json";
/// DevTools settings are short; longer values are caches or lists of what was looked at.
const MAX_VALUE: usize = 2048;
const DROPPED_NAMES: &[&str] = &[
    "history",
    "breakpoint",
    "recent",
    "search",
    "filter",
    "workspace",
    "file-system",
    "tools-used",
    "emulated-device",
];

/// Seeds a new session profile with the saved DevTools settings. Runs right before the
/// engine starts.
pub fn prepare(_config: &CustomizationConfig, config_dir: &Path, session_dir: &Path) {
    let path = preferences(session_dir);
    if path.exists() {
        return;
    }
    if let Some(mut devtools) = read(&config_dir.join(DEVTOOLS_FILE)) {
        if keep(&mut devtools) {
            if let Some(folder) = path.parent() {
                let _ = fs::create_dir_all(folder);
            }
            let preferences = json!({ "devtools": { "preferences": devtools } });
            let _ = fs::write(path, preferences.to_string());
        }
    }
}

/// Saves the session's DevTools settings. Runs after the engine has exited and before
/// the profile is deleted; a session that never opened DevTools changes nothing.
pub fn save(config_dir: &Path, session_dir: &Path) {
    let Some(mut settings) = read(&preferences(session_dir))
        .and_then(|mut all| Some(all.get_mut("devtools")?.get_mut("preferences")?.take()))
    else {
        return;
    };
    if keep(&mut settings) {
        let _ = fs::write(config_dir.join(DEVTOOLS_FILE), settings.to_string());
    }
}

fn preferences(session_dir: &Path) -> PathBuf {
    session_dir.join(r"EBWebView\Default\Preferences")
}

fn read(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Drops everything but DevTools settings; returns whether any are left.
fn keep(settings: &mut Value) -> bool {
    let Value::Object(map) = settings else {
        return false;
    };
    map.retain(|name, value| {
        value.as_str().is_some_and(|text| {
            text.len() <= MAX_VALUE
                && !text.contains("://")
                && !DROPPED_NAMES.iter().any(|dropped| name.contains(dropped))
        })
    });
    !map.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_devtools_settings_are_kept() {
        let mut settings = json!({
            "welcome.show-welcome-tab": "false",
            "ui-theme": "\"dark\"",
            "console-history": "[\"document.cookie\"]",
            "breakpoints": "[{\"url\":\"x\"}]",
            "network-log.filter": "\"api\"",
            "last-page": "\"https://example.com/\"",
            "cloud-release-notes": "x".repeat(5000),
            "release-note-version-seen": "158",
            "number": 3,
        });
        assert!(keep(&mut settings));
        let mut names: Vec<_> = settings.as_object().unwrap().keys().cloned().collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "release-note-version-seen",
                "ui-theme",
                "welcome.show-welcome-tab"
            ]
        );
    }
}
