use serde::{de::IgnoredAny, Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Local SearXNG (see docs/CUSTOMIZATION.md). There is deliberately no fallback engine.
pub const DEFAULT_SEARCH_URL: &str = "http://localhost:8080/search?q=%s";
/// Used when the search engine above cannot be reached (with fallbacks on): DuckDuckGo's
/// page without scripts, light and tracker-free.
pub const DEFAULT_FALLBACK_SEARCH_URL: &str = "https://html.duckduckgo.com/html/?q=%s";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct CustomizationConfig {
    /// Removed setting (the theme is fixed dark); still accepted in older files.
    #[serde(skip_serializing)]
    pub appearance: IgnoredAny,
    pub webpage: Webpage,
    pub shortcuts: Shortcuts,
    pub performance: Performance,
    pub privacy: PrivacyDeclaration,
    /// Search engine template; `%s` is replaced by the encoded query.
    pub search_url: String,
    /// Used instead while the search engine cannot be reached, with fallbacks on.
    pub fallback_search_url: String,
}

impl Default for CustomizationConfig {
    fn default() -> Self {
        Self {
            appearance: IgnoredAny,
            webpage: Webpage::default(),
            shortcuts: Shortcuts::default(),
            performance: Performance::default(),
            privacy: PrivacyDeclaration::default(),
            search_url: DEFAULT_SEARCH_URL.into(),
            fallback_search_url: DEFAULT_FALLBACK_SEARCH_URL.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Webpage {
    /// Removed setting (reduced motion is always on); still accepted in older files.
    #[serde(skip_serializing)]
    pub reduce_motion: IgnoredAny,
    /// Off: pages load without running their scripts (Still's own scripts still run).
    pub javascript: bool,
    /// The engine's right-click menu on pages (Back, Refresh, Copy, Open link in new
    /// window, ...). Off: right-clicking a page does nothing.
    pub context_menu: bool,
}

impl Default for Webpage {
    fn default() -> Self {
        Self {
            reduce_motion: IgnoredAny,
            javascript: true,
            context_menu: true,
        }
    }
}

// Unknown keys are ignored here, not refused, so a shortcut that was removed (such as
// `popOutSplit`) does not make an older preferences file invalid.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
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
    /// Shows the active tab side by side with the tab to its right, or to its left.
    pub split_right: String,
    pub split_left: String,
    /// Shows the active tab above the tab to its right, or below the tab to its left.
    pub split_below: String,
    pub split_above: String,
    /// Takes the active tab out of the split, staying on the split.
    pub leave_split: String,
    /// Moves the active tab to the picture-in-picture window, or brings it back.
    pub picture_in_picture: String,
    /// Finds in the active page, from the address box.
    pub find: String,
    /// Searches the pages visited since Still started, from the address box.
    pub history: String,
    /// Mutes or unmutes the active tab.
    pub toggle_mute: String,
    /// Shows or hides the notes, kept only until Still closes.
    pub notes: String,
    /// Opens a tab with its own cookie jar, like a private window.
    pub isolated_tab: String,
    /// Swaps the active tab with what shares its line in the split.
    pub swap_split: String,
    /// Turns the split the active tab sits in.
    pub turn_split: String,
}

impl Shortcuts {
    /// UI action names paired with their configured key combos.
    pub fn actions(&self) -> [(&'static str, &str); 22] {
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
            ("splitRight", &self.split_right),
            ("splitLeft", &self.split_left),
            ("splitBelow", &self.split_below),
            ("splitAbove", &self.split_above),
            ("leaveSplit", &self.leave_split),
            ("pictureInPicture", &self.picture_in_picture),
            ("find", &self.find),
            ("history", &self.history),
            ("toggleMute", &self.toggle_mute),
            ("notes", &self.notes),
            ("isolatedTab", &self.isolated_tab),
            ("swapSplit", &self.swap_split),
            ("turnSplit", &self.turn_split),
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
            "backspace" => 0x08,
            "tab" => 0x09,
            "enter" => 0x0D,
            "escape" => 0x1B,
            "," => 0xBC,
            "." => 0xBE,
            "/" => 0xBF,
            "\\" => 0xDC,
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
            split_right: "Ctrl+Alt+\\".into(),
            split_left: "Ctrl+Alt+Shift+\\".into(),
            split_below: "Ctrl+Alt+/".into(),
            split_above: "Ctrl+Alt+Shift+/".into(),
            leave_split: "Ctrl+Alt+Backspace".into(),
            picture_in_picture: "Ctrl+Alt+P".into(),
            find: "Ctrl+F".into(),
            history: "Ctrl+H".into(),
            toggle_mute: "Ctrl+Alt+M".into(),
            notes: "Ctrl+Alt+N".into(),
            isolated_tab: "Ctrl+Shift+N".into(),
            swap_split: "Ctrl+Alt+Enter".into(),
            turn_split: "Ctrl+Alt+Shift+Enter".into(),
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
    /// Removed setting (copies are cleared after a fixed time, see `clipboard`); still
    /// accepted in older files.
    #[serde(skip_serializing)]
    pub clipboard_clear_seconds: IgnoredAny,
    /// Permissions refused without asking (see `PERMISSIONS`); the rest are asked
    /// for, and an answer lasts until Still closes.
    pub refused_permissions: Vec<String>,
    /// Removed setting (every download asks first); still accepted in older files.
    #[serde(skip_serializing)]
    pub ask_before_download: IgnoredAny,
    /// Still's window is left out of screenshots, recordings and screen sharing.
    pub hide_from_capture: bool,
    /// When a service Still relies on is down, another takes over: the fallback search
    /// engine for an unreachable one, and a second encrypted DNS resolver. Off, Still
    /// only uses what is configured, and fails instead.
    pub fallbacks: bool,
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
            clipboard_clear_seconds: IgnoredAny,
            refused_permissions: PERMISSIONS
                .iter()
                .filter(|(_, _, refused)| *refused)
                .map(|(name, _, _)| (*name).to_owned())
                .collect(),
            ask_before_download: IgnoredAny,
            fallbacks: true,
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
    let privacy = &config.privacy;
    if let Some(unknown) = privacy
        .refused_permissions
        .iter()
        .find(|name| !PERMISSIONS.iter().any(|(known, _, _)| known == name))
    {
        return Err(format!(
            "Unknown permission in refusedPermissions: {unknown}."
        ));
    }

    for (name, search) in [
        ("searchUrl", &config.search_url),
        ("fallbackSearchUrl", &config.fallback_search_url),
    ] {
        if !(search.starts_with("http://") || search.starts_with("https://"))
            || !search.contains("%s")
            || search.len() > 512
        {
            return Err(format!("{name} must be an http(s) address containing %s."));
        }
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
        config.search_url = DEFAULT_SEARCH_URL.into();
        config.fallback_search_url = "https://example.com/".into();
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
        assert_eq!(
            parse_shortcut("Ctrl+Alt+Shift+\\"),
            Some((0xDC, MOD_CTRL | MOD_ALT | MOD_SHIFT))
        );
        assert_eq!(
            parse_shortcut("Ctrl+Alt+/"),
            Some((0xBF, MOD_CTRL | MOD_ALT))
        );
    }

    #[test]
    fn every_default_shortcut_parses() {
        let shortcuts = Shortcuts::default();
        assert_eq!(shortcut_keys(&shortcuts).len(), shortcuts.actions().len());
    }

    #[test]
    fn unknown_fields_are_still_rejected() {
        let value = serde_json::json!({ "webpage": { "unexpected": true } });
        assert!(serde_json::from_value::<CustomizationConfig>(value).is_err());
    }
}

#[cfg(test)]
mod older_files {
    use super::*;

    #[test]
    fn removed_shortcuts_are_ignored() {
        let source =
            r#"{"shortcuts":{"popOutSplit":"Ctrl+Alt+Shift+Backspace","newTab":"Ctrl+N"}}"#;
        let config: CustomizationConfig = serde_json::from_str(source).unwrap();
        assert_eq!(config.shortcuts.new_tab, "Ctrl+N");
        assert!(validate(&config).is_ok());
    }

    #[test]
    fn files_without_newer_settings_still_load() {
        let source =
            r#"{"performance":{"maxLiveTabs":2},"privacy":{"aggressiveAdTrackerBlocking":true}}"#;
        let config: CustomizationConfig = serde_json::from_str(source).unwrap();
        assert_eq!(config.performance.max_live_tabs, 2);
        assert!(!config.performance.software_rendering);
        // Newer privacy settings take their defaults.
        let privacy = &config.privacy;
        assert!(privacy.refused_permissions.contains(&"fonts".to_owned()));
        assert!(!privacy.refused_permissions.contains(&"camera".to_owned()));
        assert!(validate(&config).is_ok());
    }

    #[test]
    fn unknown_permissions_are_rejected() {
        let mut config = CustomizationConfig::default();
        config.privacy.refused_permissions.push("everything".into());
        assert!(validate(&config).is_err());
    }

    #[test]
    fn removed_settings_still_load_and_are_not_written_back() {
        let source = r#"{"appearance":{"theme":"light"},"webpage":{"reduceMotion":false},"privacy":{"clipboardClearSeconds":60,"askBeforeDownload":"never"}}"#;
        let config: CustomizationConfig = serde_json::from_str(source).unwrap();
        assert!(validate(&config).is_ok());
        let written = serde_json::to_string(&config).unwrap();
        for removed in [
            "appearance",
            "reduceMotion",
            "clipboardClearSeconds",
            "askBeforeDownload",
        ] {
            assert!(!written.contains(removed), "{removed} was written back");
        }
    }
}
