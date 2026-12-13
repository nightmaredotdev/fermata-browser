//! Engine settings that WebView2 has no API for, written into the session profile.
//!
//! Before every engine start, Chromium's own settings files in the session folder get
//! Fermata's privacy settings: third-party cookies blocked (with blocking on), no
//! link-click pings, no preloading of pages that were not opened, and encrypted DNS.
//! The engine reads them when it starts, so a changed setting applies at the next start.
//!
//! Developer tools settings (the Welcome tab, theme, layout) are the one thing kept
//! after closing: only they are copied to `devtools.json` on close, and the next
//! session starts with them. Anything that could name a site (breakpoints, history,
//! searches, addresses) and Microsoft's cached announcements are left out.

use crate::customization::CustomizationConfig;
use crate::json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

const DEVTOOLS_FILE: &str = "devtools.json";
/// Quad9: a non-profit resolver that keeps no IP addresses.
const DNS_TEMPLATE: &str = "https://dns.quad9.net/dns-query";
/// With fallbacks on, Mullvad's resolver (no logs, no filtering) is tried when Quad9
/// cannot be reached. Both are encrypted; nothing falls back to plain DNS.
const DNS_TEMPLATES_WITH_FALLBACK: &str =
    "https://dns.quad9.net/dns-query https://dns.mullvad.net/dns-query";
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

/// Writes the settings into the session profile. Runs right before the engine starts.
pub fn prepare(config: &CustomizationConfig, config_dir: &Path, session_dir: &Path) {
    let preferences_path = preferences(session_dir);
    let first_start = !preferences_path.exists();
    let mut preferences = read(&preferences_path).unwrap_or_else(|| json!({}));
    if first_start {
        if let Some(mut devtools) = read(&config_dir.join(DEVTOOLS_FILE)) {
            if keep(&mut devtools) {
                set(&mut preferences, &["devtools", "preferences"], devtools);
            }
        }
    }
    let block = config.privacy.aggressive_ad_tracker_blocking;
    // 1 blocks third-party cookies, 0 allows them.
    set(
        &mut preferences,
        &["profile", "cookie_controls_mode"],
        json!(u8::from(block)),
    );
    set(
        &mut preferences,
        &["profile", "block_third_party_cookies"],
        json!(block),
    );
    set(&mut preferences, &["enable_a_ping"], json!(false));
    // 2: never preload or pre-resolve pages the user did not open.
    set(
        &mut preferences,
        &["net", "network_prediction_options"],
        json!(2),
    );
    // Only the route the system uses (the VPN when one is on) may carry WebRTC, so
    // calls cannot reveal the real IP address through another one.
    set(
        &mut preferences,
        &["webrtc", "ip_handling_policy"],
        json!("default_public_interface_only"),
    );
    write(&preferences_path, &preferences);

    let state_path = session_dir.join(r"EBWebView\Local State");
    let mut state = read(&state_path).unwrap_or_else(|| json!({}));
    let (mode, templates) = if config.privacy.encrypted_dns && config.privacy.fallbacks {
        ("secure", DNS_TEMPLATES_WITH_FALLBACK)
    } else if config.privacy.encrypted_dns {
        ("secure", DNS_TEMPLATE)
    } else {
        ("off", "")
    };
    set(&mut state, &["dns_over_https", "mode"], json!(mode));
    set(
        &mut state,
        &["dns_over_https", "templates"],
        json!(templates),
    );
    write(&state_path, &state);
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
    crate::json::parse(fs::read(path).ok()?)
}

fn write(path: &Path, value: &Value) {
    if let Some(folder) = path.parent() {
        let _ = fs::create_dir_all(folder);
    }
    let _ = fs::write(path, value.to_string());
}

/// Sets a nested value, creating the objects on the way.
fn set(root: &mut Value, path: &[&str], value: Value) {
    let mut node = root;
    for name in &path[..path.len() - 1] {
        if !node.get(name).is_some_and(Value::is_object) {
            node[*name] = json!({});
        }
        node = &mut node[*name];
    }
    node[path[path.len() - 1]] = value;
}

/// Drops everything but DevTools settings; returns whether any are left.
fn keep(settings: &mut Value) -> bool {
    let Value::Object(map) = settings else {
        return false;
    };
    map.retain(|(name, value)| {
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
        let mut names: Vec<_> = settings
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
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

    #[test]
    fn nested_settings_are_set_without_losing_others() {
        let mut preferences = json!({ "profile": { "name": "x" }, "net": 5 });
        set(
            &mut preferences,
            &["profile", "cookie_controls_mode"],
            json!(1),
        );
        set(
            &mut preferences,
            &["net", "network_prediction_options"],
            json!(2),
        );
        assert_eq!(preferences["profile"]["name"], "x");
        assert_eq!(preferences["profile"]["cookie_controls_mode"], 1);
        assert_eq!(preferences["net"]["network_prediction_options"], 2);
    }

    #[test]
    fn the_session_profile_gets_the_privacy_settings() {
        let session =
            std::env::temp_dir().join(format!("fermata-profile-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&session);
        let config = CustomizationConfig::default();
        prepare(&config, &session, &session);
        let preferences = read(&preferences(&session)).unwrap();
        let state = read(&session.join(r"EBWebView\Local State")).unwrap();
        let _ = fs::remove_dir_all(&session);
        assert_eq!(preferences["profile"]["cookie_controls_mode"], 1);
        assert_eq!(preferences["enable_a_ping"], false);
        assert_eq!(preferences["net"]["network_prediction_options"], 2);
        assert_eq!(
            preferences["webrtc"]["ip_handling_policy"],
            "default_public_interface_only"
        );
        assert_eq!(state["dns_over_https"]["mode"], "secure");
        assert_eq!(
            state["dns_over_https"]["templates"],
            DNS_TEMPLATES_WITH_FALLBACK
        );

        // Without fallbacks, only Quad9.
        let mut config = CustomizationConfig::default();
        config.privacy.fallbacks = false;
        prepare(&config, &session, &session);
        let state = read(&session.join(r"EBWebView\Local State")).unwrap();
        let _ = fs::remove_dir_all(&session);
        assert_eq!(state["dns_over_https"]["mode"], "secure");
        assert_eq!(state["dns_over_https"]["templates"], DNS_TEMPLATE);
    }
}
