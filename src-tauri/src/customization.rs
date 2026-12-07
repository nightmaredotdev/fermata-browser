use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Local SearXNG (see docs/CUSTOMIZATION.md). There is deliberately no fallback engine.
pub const DEFAULT_SEARCH_URL: &str = "http://localhost:8080/search?q=%s";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct CustomizationConfig {
    pub appearance: Appearance,
    pub webpage: Webpage,
    pub shortcuts: Shortcuts,
    pub performance: Performance,
    pub privacy: PrivacyDeclaration,
    /// Search engine template; `%s` is replaced by the encoded query.
    pub search_url: String,
}

impl Default for CustomizationConfig {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            webpage: Webpage::default(),
            shortcuts: Shortcuts::default(),
            performance: Performance::default(),
            privacy: PrivacyDeclaration::default(),
            search_url: DEFAULT_SEARCH_URL.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Appearance {
    pub theme: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Webpage {
    pub reduce_motion: bool,
    /// Off: pages load without running their scripts (Still's own scripts still run).
    pub javascript: bool,
}

impl Default for Webpage {
    fn default() -> Self {
        Self {
            reduce_motion: true,
            javascript: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Shortcuts {
    pub focus_address: String,
    pub new_tab: String,
    pub close_tab: String,
    pub next_tab: String,
    pub previous_tab: String,
    pub reopen_tab: String,
    pub customize: String,
    /// Fills a login from KeePassXC.
    pub fill_login: String,
    /// Opens the page's developer tools.
    pub dev_tools: String,
}

impl Shortcuts {
    /// UI action names paired with their configured key combos.
    pub fn actions(&self) -> [(&'static str, &str); 9] {
        [
            ("focusAddress", &self.focus_address),
            ("newTab", &self.new_tab),
            ("closeTab", &self.close_tab),
            ("nextTab", &self.next_tab),
            ("previousTab", &self.previous_tab),
            ("reopenTab", &self.reopen_tab),
            ("customize", &self.customize),
            ("fillLogin", &self.fill_login),
            ("devTools", &self.dev_tools),
        ]
    }
}

/// Each action with its parsed combo, so key presses never re-parse the strings.
pub fn shortcut_keys(shortcuts: &Shortcuts) -> Vec<(&'static str, (u32, u8))> {
    shortcuts
        .actions()
        .into_iter()
        .filter_map(|(action, combo)| Some((action, parse_shortcut(combo)?)))
        .collect()
}

pub const MOD_CTRL: u8 = 1;
pub const MOD_SHIFT: u8 = 2;
pub const MOD_ALT: u8 = 4;
pub const MOD_META: u8 = 8;

/// Parses a combo such as `Ctrl+Shift+Tab` into a Windows virtual-key code and a
/// modifier mask. Only keys with a layout-independent code are supported.
pub fn parse_shortcut(shortcut: &str) -> Option<(u32, u8)> {
    let mut mods = 0;
    let mut parts = shortcut
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .peekable();
    while let Some(part) = parts.next() {
        let part = part.to_ascii_lowercase();
        if parts.peek().is_some() {
            mods |= match part.as_str() {
                "ctrl" | "control" => MOD_CTRL,
                "shift" => MOD_SHIFT,
                "alt" | "option" => MOD_ALT,
                "meta" | "cmd" | "command" => MOD_META,
                _ => return None,
            };
            continue;
        }
        let key = match part.as_str() {
            "tab" => 0x09,
            "escape" => 0x1B,
            "," => 0xBC,
            "." => 0xBE,
            k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => {
                k.as_bytes()[0].to_ascii_uppercase() as u32
            }
            k => match k.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
                Some(n @ 1..=12) => 0x6F + n,
                _ => return None,
            },
        };
        return Some((key, mods));
    }
    None
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            focus_address: "Ctrl+L".into(),
            new_tab: "Ctrl+T".into(),
            close_tab: "Ctrl+W".into(),
            next_tab: "Ctrl+Tab".into(),
            previous_tab: "Ctrl+Shift+Tab".into(),
            reopen_tab: "Ctrl+Shift+T".into(),
            customize: "Ctrl+,".into(),
            fill_login: "Ctrl+Shift+L".into(),
            dev_tools: "F12".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Performance {
    pub max_live_tabs: usize,
    /// Pages are drawn by the CPU instead of the GPU: less memory, more CPU while
    /// scrolling or playing video. Applies from the next engine start.
    pub software_rendering: bool,
}

impl Default for Performance {
    fn default() -> Self {
        Self {
            max_live_tabs: 1,
            software_rendering: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct PrivacyDeclaration {
    pub aggressive_ad_tracker_blocking: bool,
    pub clear_on_close: bool,
    pub save_history: bool,
    pub save_passwords: bool,
    pub telemetry: bool,
    /// DNS lookups go encrypted to Quad9 instead of the network's resolver. Applies
    /// from the next start.
    pub encrypted_dns: bool,
    /// Cookies of sites not open in any tab are deleted: after a site's last tab
    /// closes, and after pages a tab only passed through (redirect trackers).
    pub forget_closed_sites: bool,
    /// A site without HTTPS is refused instead of loading over plain HTTP.
    pub strict_https: bool,
    /// WebRTC (calls, live video) uses only the main network route, so with a VPN on it
    /// cannot reveal the real IP address through another one. Applies from the next start.
    pub webrtc_main_route_only: bool,
    /// Pages send their address (the Referer) only to their own site. Applies to
    /// tabs opened after the setting changes.
    pub no_cross_site_referrer: bool,
    /// An address copied from the address bar is cleared from the clipboard after this
    /// many seconds (0: kept), unless something else was copied since. Its copies are
    /// always kept out of Windows' clipboard history and cloud sync.
    pub clipboard_clear_seconds: u32,
    /// Permissions refused without asking (see `PERMISSIONS`); the rest are asked
    /// for, and an answer lasts until Still closes.
    pub refused_permissions: Vec<String>,
    /// Which downloads ask first: "all", "programs" (programs and scripts) or "never".
    pub ask_before_download: String,
    /// Still's window is left out of screenshots, recordings and screen sharing.
    pub hide_from_capture: bool,
}

/// Permissions a page can ask for: name, menu label, refused by default.
pub const PERMISSIONS: &[(&str, &str, bool)] = &[
    ("camera", "Camera", false),
    ("microphone", "Microphone", false),
    ("files", "Files and folders", false),
    ("location", "Location", true),
    ("notifications", "Notifications", true),
    ("clipboard", "Reading the clipboard", true),
    ("fonts", "Installed fonts", true),
    ("screens", "Screen layout (several screens)", true),
    ("sensors", "Motion and light sensors", true),
    ("downloads", "Several downloads at once", false),
];

pub const ASK_BEFORE_DOWNLOAD: &[(&str, &str)] = &[
    ("all", "Every file"),
    ("programs", "Programs and scripts only"),
    ("never", "Never"),
];

pub const CLIPBOARD_CLEAR_SECONDS: &[u32] = &[0, 10, 30, 60];

impl Default for PrivacyDeclaration {
    fn default() -> Self {
        Self {
            aggressive_ad_tracker_blocking: true,
            clear_on_close: true,
            save_history: false,
            save_passwords: false,
            telemetry: false,
            encrypted_dns: true,
            forget_closed_sites: true,
            strict_https: false,
            webrtc_main_route_only: true,
            no_cross_site_referrer: false,
            clipboard_clear_seconds: 30,
            refused_permissions: PERMISSIONS
                .iter()
                .filter(|(_, _, refused)| *refused)
                .map(|(name, _, _)| (*name).to_owned())
                .collect(),
            ask_before_download: "all".into(),
            hide_from_capture: false,
        }
    }
}

pub fn preferences_path(config_dir: &Path) -> PathBuf {
    config_dir.join("preferences.json")
}

pub fn load_or_create(config_dir: &Path) -> Result<CustomizationConfig, String> {
    fs::create_dir_all(config_dir)
        .map_err(|error| format!("Could not create the preferences directory: {error}"))?;

    let path = preferences_path(config_dir);
    if !path.exists() {
        let config = CustomizationConfig::default();
        write_preferences(config_dir, &config)?;
        return Ok(config);
    }

    let source = fs::read_to_string(&path)
        .map_err(|error| format!("Could not read visual preferences: {error}"))?;
    let config: CustomizationConfig = serde_json::from_str(&source)
        .map_err(|error| format!("The visual preferences file is invalid: {error}"))?;
    validate(&config)?;
    Ok(config)
}

pub fn save(config_dir: &Path, config: CustomizationConfig) -> Result<CustomizationConfig, String> {
    validate(&config)?;
    write_preferences(config_dir, &config)?;
    Ok(config)
}

fn write_preferences(config_dir: &Path, config: &CustomizationConfig) -> Result<(), String> {
    fs::create_dir_all(config_dir)
        .map_err(|error| format!("Could not create the preferences directory: {error}"))?;
    let json = serde_json::to_string(config)
        .map_err(|error| format!("Could not encode visual preferences: {error}"))?;
    fs::write(preferences_path(config_dir), json)
        .map_err(|error| format!("Could not save visual preferences: {error}"))
}

fn validate(config: &CustomizationConfig) -> Result<(), String> {
    if !matches!(
        config.appearance.theme.as_str(),
        "dark" | "light" | "system"
    ) {
        return Err("theme must be one of: dark, light, system.".into());
    }
    let privacy = &config.privacy;
    if privacy.clipboard_clear_seconds > 3600 {
        return Err("clipboardClearSeconds must be at most 3600.".into());
    }
    if let Some(unknown) = privacy
        .refused_permissions
        .iter()
        .find(|name| !PERMISSIONS.iter().any(|(known, _, _)| known == name))
    {
        return Err(format!(
            "Unknown permission in refusedPermissions: {unknown}."
        ));
    }
    if !ASK_BEFORE_DOWNLOAD
        .iter()
        .any(|(value, _)| *value == privacy.ask_before_download)
    {
        return Err("askBeforeDownload must be one of: all, programs, never.".into());
    }

    let search = &config.search_url;
    if !(search.starts_with("http://") || search.starts_with("https://"))
        || !search.contains("%s")
        || search.len() > 512
    {
        return Err("searchUrl must be an http(s) address containing %s.".into());
    }

    if !(1..=12).contains(&config.performance.max_live_tabs) {
        return Err("The live tab limit must be between 1 and 12.".into());
    }
    for shortcut in [
        &config.shortcuts.focus_address,
        &config.shortcuts.new_tab,
        &config.shortcuts.close_tab,
        &config.shortcuts.next_tab,
        &config.shortcuts.previous_tab,
        &config.shortcuts.reopen_tab,
        &config.shortcuts.customize,
        &config.shortcuts.fill_login,
        &config.shortcuts.dev_tools,
    ] {
        if shortcut.is_empty() || shortcut.len() > 32 || shortcut.chars().any(char::is_control) {
            return Err("Keyboard shortcuts must be short, printable strings.".into());
        }
    }

    let privacy = &config.privacy;
    if !privacy.clear_on_close
        || privacy.save_history
        || privacy.save_passwords
        || privacy.telemetry
    {
        return Err(
            "Clear-on-close, no history, no password saving, and no telemetry are immutable."
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_ram_defaults_are_valid() {
        let config = CustomizationConfig::default();
        validate(&config).expect("defaults should be valid");
        assert_eq!(config.performance.max_live_tabs, 1);
        assert!(
            !config.performance.software_rendering,
            "the GPU is on by default"
        );
    }

    #[test]
    fn core_privacy_rules_cannot_be_weakened() {
        let mut config = CustomizationConfig::default();
        config.privacy.telemetry = true;
        assert!(validate(&config).unwrap_err().contains("immutable"));
    }

    #[test]
    fn settings_values_are_bounded() {
        let mut config = CustomizationConfig::default();
        config.appearance.theme = "neon".into();
        assert!(validate(&config).is_err());
        let mut config = CustomizationConfig::default();
        config.performance.max_live_tabs = 40;
        assert!(validate(&config).is_err());
    }

    #[test]
    fn search_url_must_be_a_web_template() {
        let mut config = CustomizationConfig {
            search_url: "http://localhost:8080/search?q=%s".into(),
            ..Default::default()
        };
        assert!(validate(&config).is_ok());
        config.search_url = "http://localhost:8080/search".into();
        assert!(validate(&config).is_err());
        config.search_url = "file:///C:/x?q=%s".into();
        assert!(validate(&config).is_err());
    }

    #[test]
    fn shortcuts_parse_to_virtual_keys() {
        assert_eq!(parse_shortcut("Ctrl+T"), Some((0x54, MOD_CTRL)));
        assert_eq!(parse_shortcut("Ctrl+,"), Some((0xBC, MOD_CTRL)));
        assert_eq!(
            parse_shortcut("ctrl+shift+tab"),
            Some((0x09, MOD_CTRL | MOD_SHIFT))
        );
        assert_eq!(parse_shortcut("Alt+F4"), Some((0x73, MOD_ALT)));
        assert_eq!(parse_shortcut("Hyper+T"), None);
        assert_eq!(parse_shortcut("Ctrl+;"), None);
    }

    #[test]
    fn unknown_appearance_fields_are_still_rejected_on_save() {
        let value = serde_json::json!({ "appearance": { "unexpected": true } });
        assert!(serde_json::from_value::<CustomizationConfig>(value).is_err());
    }
}

#[cfg(test)]
mod older_files {
    use super::*;

    #[test]
    fn files_without_newer_settings_still_load() {
        let source =
            r#"{"performance":{"maxLiveTabs":2},"privacy":{"aggressiveAdTrackerBlocking":true}}"#;
        let config: CustomizationConfig = serde_json::from_str(source).unwrap();
        assert_eq!(config.performance.max_live_tabs, 2);
        assert!(!config.performance.software_rendering);
        // Newer privacy settings take their defaults.
        let privacy = &config.privacy;
        assert_eq!(privacy.clipboard_clear_seconds, 30);
        assert_eq!(privacy.ask_before_download, "all");
        assert!(privacy.refused_permissions.contains(&"fonts".to_owned()));
        assert!(!privacy.refused_permissions.contains(&"camera".to_owned()));
        assert!(validate(&config).is_ok());
    }

    #[test]
    fn unknown_permissions_and_download_modes_are_rejected() {
        let mut config = CustomizationConfig::default();
        config.privacy.refused_permissions.push("everything".into());
        assert!(validate(&config).is_err());
        let mut config = CustomizationConfig::default();
        config.privacy.ask_before_download = "sometimes".into();
        assert!(validate(&config).is_err());
    }
}
