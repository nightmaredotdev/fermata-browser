use serde::{de::IgnoredAny, Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// DuckDuckGo, as LibreWolf has it; the menu offers the others in `SEARCH_ENGINES`, and
/// any engine can be set in preferences.json. A self-hosted engine (such as SearXNG)
/// can go first, with the chosen one taking over while it is down.
pub const DEFAULT_SEARCH_URL: &str = "https://duckduckgo.com/?q=%s";
/// The search engines the menu offers: name and address template.
pub const SEARCH_ENGINES: &[(&str, &str)] = &[
    ("DuckDuckGo", DEFAULT_SEARCH_URL),
    ("Brave Search", "https://search.brave.com/search?q=%s"),
    ("Startpage", "https://www.startpage.com/sp/search?query=%s"),
    ("Mullvad Leta", "https://leta.mullvad.net/search?q=%s"),
    ("Mojeek", "https://www.mojeek.com/search?q=%s"),
];
/// The fallback when the search engine and the fallback are the same service (both
/// DuckDuckGo, by default), so one being down does not take the other with it.
pub const SECOND_FALLBACK_SEARCH_URL: &str = "https://www.startpage.com/sp/search?query=%s";
/// Used when the search engine above cannot be reached (with fallbacks on): DuckDuckGo's
/// page without scripts, light and tracker-free.
pub const DEFAULT_FALLBACK_SEARCH_URL: &str = "https://html.duckduckgo.com/html/?q=%s";
/// Where a self-hosted engine is usually found: SearXNG on this PC (see
/// CUSTOMIZATION.md).
pub const DEFAULT_SELF_HOSTED_SEARCH_URL: &str = "http://localhost:8080/search?q=%s";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct CustomizationConfig {
    /// Removed setting (replaced by `theme`); still accepted in older files.
    #[serde(skip_serializing)]
    pub appearance: IgnoredAny,
    /// Light, dark, or Windows' setting for apps (the default). Windows' high contrast,
    /// when on, is used whatever this says.
    pub theme: Theme,
    pub webpage: Webpage,
    pub shortcuts: Shortcuts,
    pub performance: Performance,
    pub privacy: PrivacyDeclaration,
    /// Search engine template; `%s` is replaced by the encoded query.
    pub search_url: String,
    /// Removed setting: the fallback is now derived (the chosen engine behind a
    /// self-hosted one; otherwise DuckDuckGo's page without scripts or Startpage). Fermata
    /// accepted in older files.
    #[serde(skip_serializing)]
    pub fallback_search_url: IgnoredAny,
    /// Searches go to the self-hosted engine first; while it cannot be reached, the
    /// chosen engine (`search_url`) takes over, with fallbacks on.
    pub self_hosted_search: bool,
    /// The self-hosted engine's template.
    pub self_hosted_search_url: String,
}

impl Default for CustomizationConfig {
    fn default() -> Self {
        Self {
            appearance: IgnoredAny,
            theme: Theme::default(),
            webpage: Webpage::default(),
            shortcuts: Shortcuts::default(),
            performance: Performance::default(),
            privacy: PrivacyDeclaration::default(),
            search_url: DEFAULT_SEARCH_URL.into(),
            fallback_search_url: IgnoredAny,
            self_hosted_search: false,
            self_hosted_search_url: DEFAULT_SELF_HOSTED_SEARCH_URL.into(),
        }
    }
}

/// Fermata's colours, and the light or dark sites are told (see `toolbar::read_theme`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Windows,
    Light,
    Dark,
}

/// Read by hand from its name: serde's generated reader is about 900 bytes of the exe.
impl<'de> Deserialize<'de> for Theme {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match String::deserialize(deserializer)?.as_str() {
            "windows" => Ok(Theme::Windows),
            "light" => Ok(Theme::Light),
            "dark" => Ok(Theme::Dark),
            _ => Err(serde::de::Error::custom(
                "theme must be windows, light or dark",
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Webpage {
    /// Removed setting (reduced motion is always on); still accepted in older files.
    #[serde(skip_serializing)]
    pub reduce_motion: IgnoredAny,
    /// Off: pages load without running their scripts (Fermata's own scripts still run).
    pub javascript: bool,
    /// The engine's right-click menu on pages (Back, Refresh, Copy, Open link in new
    /// window, ...). Off: right-clicking a page does nothing.
    pub context_menu: bool,
    /// DRM-protected media (Widevine) plays: the engine's bundled Widevine module is
    /// registered. Off by default, as in LibreWolf: the module is closed source, and
    /// sites can see it is there.
    pub drm: bool,
}

impl Default for Webpage {
    fn default() -> Self {
        Self {
            reduce_motion: IgnoredAny,
            javascript: true,
            context_menu: true,
            drm: false,
        }
    }
}

// Unknown keys are ignored here, not refused, so a shortcut that was removed (such as
// `popOutSplit` or `splitRight`) does not make an older preferences file invalid.
// Read by hand (see the `Deserialize` below): serde's generated reader for 26 fields
// is about 18 KB of the exe.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shortcuts {
    pub focus_address: String,
    pub new_tab: String,
    pub close_tab: String,
    pub next_tab: String,
    pub previous_tab: String,
    pub reopen_tab: String,
    /// Opens the tab's page again in a new tab beside it.
    pub duplicate_tab: String,
    pub customize: String,
    /// Fills a login from KeePassXC.
    pub fill_login: String,
    /// Opens the page's developer tools.
    pub dev_tools: String,
    /// Takes the active tab out of the split, staying on the split.
    pub leave_split: String,
    /// Moves the active tab to the picture-in-picture window, or brings it back.
    pub picture_in_picture: String,
    /// Makes the picture-in-picture window see-through and lets clicks pass through it,
    /// or ends that; while on, it works from anywhere in Windows.
    pub pip_overlay: String,
    /// Finds in the active page, from the address box.
    pub find: String,
    /// Searches the pages visited since Fermata started, from the address box.
    pub history: String,
    /// Mutes or unmutes the active tab.
    pub toggle_mute: String,
    /// Shows or hides the notes, kept only until Fermata closes.
    pub notes: String,
    /// Opens a tab with its own cookie jar, like a private window.
    pub isolated_tab: String,
    /// Swaps the active tab with what shares its line in the split.
    pub swap_split: String,
    /// Turns the split the active tab sits in.
    pub turn_split: String,
    /// Bookmarks the page, or removes its bookmark.
    pub bookmark: String,
    /// Searches the bookmarks, from the address box.
    pub bookmarks: String,
    /// Searches this session's downloads, from the address box.
    pub downloads: String,
    /// Copies the page's address.
    pub copy_link: String,
}

impl Shortcuts {
    /// UI action names paired with their configured key combos.
    pub fn actions(&self) -> [(&'static str, &str); 24] {
        [
            ("focusAddress", &self.focus_address),
            ("newTab", &self.new_tab),
            ("closeTab", &self.close_tab),
            ("nextTab", &self.next_tab),
            ("previousTab", &self.previous_tab),
            ("reopenTab", &self.reopen_tab),
            ("duplicateTab", &self.duplicate_tab),
            ("customize", &self.customize),
            ("fillLogin", &self.fill_login),
            ("devTools", &self.dev_tools),
            ("leaveSplit", &self.leave_split),
            ("pictureInPicture", &self.picture_in_picture),
            ("pipOverlay", &self.pip_overlay),
            ("find", &self.find),
            ("history", &self.history),
            ("toggleMute", &self.toggle_mute),
            ("notes", &self.notes),
            ("isolatedTab", &self.isolated_tab),
            ("swapSplit", &self.swap_split),
            ("turnSplit", &self.turn_split),
            ("bookmark", &self.bookmark),
            ("bookmarks", &self.bookmarks),
            ("downloads", &self.downloads),
            ("copyLink", &self.copy_link),
        ]
    }

    /// The same, to change: one place per setting name.
    fn slots(&mut self) -> [(&'static str, &mut String); 24] {
        [
            ("focusAddress", &mut self.focus_address),
            ("newTab", &mut self.new_tab),
            ("closeTab", &mut self.close_tab),
            ("nextTab", &mut self.next_tab),
            ("previousTab", &mut self.previous_tab),
            ("reopenTab", &mut self.reopen_tab),
            ("duplicateTab", &mut self.duplicate_tab),
            ("customize", &mut self.customize),
            ("fillLogin", &mut self.fill_login),
            ("devTools", &mut self.dev_tools),
            ("leaveSplit", &mut self.leave_split),
            ("pictureInPicture", &mut self.picture_in_picture),
            ("pipOverlay", &mut self.pip_overlay),
            ("find", &mut self.find),
            ("history", &mut self.history),
            ("toggleMute", &mut self.toggle_mute),
            ("notes", &mut self.notes),
            ("isolatedTab", &mut self.isolated_tab),
            ("swapSplit", &mut self.swap_split),
            ("turnSplit", &mut self.turn_split),
            ("bookmark", &mut self.bookmark),
            ("bookmarks", &mut self.bookmarks),
            ("downloads", &mut self.downloads),
            ("copyLink", &mut self.copy_link),
        ]
    }
}

/// Reads the shortcuts: each one given replaces its default; unknown names (from older
/// or newer versions) are skipped.
impl<'de> Deserialize<'de> for Shortcuts {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Reader;
        impl<'de> serde::de::Visitor<'de> for Reader {
            type Value = Shortcuts;
            fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
                out.write_str("shortcuts")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Shortcuts, A::Error> {
                let mut shortcuts = Shortcuts::default();
                while let Some(name) = map.next_key::<String>()? {
                    match shortcuts
                        .slots()
                        .into_iter()
                        .find(|(known, _)| *known == name)
                    {
                        Some((_, slot)) => *slot = map.next_value()?,
                        None => {
                            map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(shortcuts)
            }
        }
        deserializer.deserialize_map(Reader)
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
            duplicate_tab: "Ctrl+Shift+K".into(),
            customize: "Ctrl+,".into(),
            fill_login: "Ctrl+Shift+L".into(),
            dev_tools: "F12".into(),
            leave_split: "Ctrl+Alt+Backspace".into(),
            picture_in_picture: "Ctrl+Alt+P".into(),
            pip_overlay: "Ctrl+Alt+O".into(),
            find: "Ctrl+F".into(),
            history: "Ctrl+H".into(),
            toggle_mute: "Ctrl+Alt+M".into(),
            notes: "Ctrl+Alt+N".into(),
            isolated_tab: "Ctrl+Shift+N".into(),
            swap_split: "Ctrl+Alt+Enter".into(),
            turn_split: "Ctrl+Alt+Shift+Enter".into(),
            bookmark: "Ctrl+D".into(),
            bookmarks: "Ctrl+B".into(),
            downloads: "Ctrl+J".into(),
            copy_link: "Ctrl+Shift+C".into(),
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
    /// Was a setting; WebRTC now always uses only the main route (see profile.rs). Old
    /// preferences files that still name it are read and the value ignored.
    #[serde(skip_serializing)]
    webrtc_main_route_only: serde::de::IgnoredAny,
    /// Pages send their address (the Referer) only to their own site. Applies to
    /// tabs opened after the setting changes.
    pub no_cross_site_referrer: bool,
    /// Removed setting (copies are cleared after a fixed time, see `clipboard`); still
    /// accepted in older files.
    #[serde(skip_serializing)]
    pub clipboard_clear_seconds: IgnoredAny,
    /// Permissions refused without asking (see `PERMISSIONS`); the rest are asked
    /// for, and an answer lasts until Fermata closes.
    pub refused_permissions: Vec<String>,
    /// Removed setting (every download asks first); still accepted in older files.
    #[serde(skip_serializing)]
    pub ask_before_download: IgnoredAny,
    /// Fermata's window is left out of screenshots, recordings and screen sharing.
    pub hide_from_capture: bool,
    /// Copies are cleared from the clipboard after 10 seconds and when Fermata closes,
    /// as KeePassXC does with passwords (see `clipboard`).
    pub clear_copies: bool,
    /// When a service Fermata relies on is down, another takes over: the fallback search
    /// engine for an unreachable one, and a second encrypted DNS resolver. Off, Fermata
    /// only uses what is configured, and fails instead.
    pub fallbacks: bool,
    /// Sites (such as `github.com`) whose sign-in survives closing Fermata: their lasting
    /// cookies are kept, encrypted for the Windows user (see `keep`).
    pub keep_signed_in: Vec<String>,
    /// Removed setting: uBlock Origin Lite is now what "Block ads, trackers &
    /// third-party cookies" blocks ads with. Fermata accepted in older files.
    #[serde(skip_serializing)]
    ublock: IgnoredAny,
    /// Hosts (such as `neverssl.com`) allowed over plain HTTP although strict HTTPS is
    /// on; HTTPS is still tried first.
    pub plain_http_sites: Vec<String>,
    /// Sites (such as `example.com`) where uBlock Origin Lite does not filter, for one
    /// it breaks; the engine's tracking prevention and cookie block still apply.
    pub unblocked_sites: Vec<String>,
    /// Answers given to sites' permission requests, remembered per site, one per entry:
    /// "site permission allow" or "site permission refuse" (names as in `PERMISSIONS`).
    pub site_permissions: Vec<String>,
    /// Pages are told the time zone is UTC and the PC has 4 processor cores (see
    /// `privacy::fingerprint`). Off by default: times on sites show in UTC.
    pub resist_fingerprinting: bool,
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
            strict_https: true,
            webrtc_main_route_only: serde::de::IgnoredAny,
            no_cross_site_referrer: false,
            clipboard_clear_seconds: IgnoredAny,
            refused_permissions: PERMISSIONS
                .iter()
                .filter(|(_, _, refused)| *refused)
                .map(|(name, _, _)| (*name).to_owned())
                .collect(),
            ask_before_download: IgnoredAny,
            fallbacks: true,
            keep_signed_in: Vec::new(),
            ublock: IgnoredAny,
            plain_http_sites: Vec::new(),
            unblocked_sites: Vec::new(),
            site_permissions: Vec::new(),
            resist_fingerprinting: false,
            hide_from_capture: false,
            clear_copies: false,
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
    let mut config: CustomizationConfig = serde_json::from_str(&source)
        .map_err(|error| format!("The visual preferences file is invalid: {error}"))?;
    validate(&config)?;
    if move_self_hosted_search(&mut config) {
        write_preferences(config_dir, &config)?;
    }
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

/// One remembered permission answer, "site permission allow|refuse": site, permission
/// name, allowed.
pub fn site_permission(entry: &str) -> Option<(&str, &str, bool)> {
    let mut parts = entry.split(' ');
    let (site, name, answer) = (parts.next()?, parts.next()?, parts.next()?);
    let allowed = match answer {
        "allow" => true,
        "refuse" => false,
        _ => return None,
    };
    parts.next().is_none().then_some((site, name, allowed))
}

impl PrivacyDeclaration {
    /// The remembered answer of `site` to a request for permission `name`.
    pub fn permission_answer(&self, site: &str, name: &str) -> Option<bool> {
        self.site_permissions.iter().find_map(|entry| {
            let (known_site, known_name, allowed) = site_permission(entry)?;
            (known_site == site && known_name == name).then_some(allowed)
        })
    }
}

/// A host name as sites are listed in the preferences: lowercase, no scheme or path.
fn is_site_name(site: &str) -> bool {
    !site.is_empty()
        && site.len() <= 253
        && site
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-".contains(&byte))
}

/// The self-hosted search address for a SearXNG page on this PC or the home network:
/// its `search` page beside the one shown, so `http://localhost:9123/` gives
/// `http://localhost:9123/search?q=%s`. `None` for pages elsewhere.
pub fn self_hosted_from_page(page: &str) -> Option<String> {
    let url = url::Url::parse(page).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !crate::browser::is_local_host(url.host_str()?)
    {
        return None;
    }
    let mut search = url.join("search").ok()?;
    search.set_query(None);
    search.set_fragment(None);
    Some(format!("{search}?q=%s"))
}

/// Older versions had no self-hosted switch: an engine on this PC or the home network
/// was simply the search engine. It becomes the self-hosted one, switched on, with
/// the default engine behind it. Returns whether anything moved.
fn move_self_hosted_search(config: &mut CustomizationConfig) -> bool {
    let local = url::Url::parse(&config.search_url.replace("%s", ""))
        .ok()
        .and_then(|url| url.host_str().map(crate::browser::is_local_host))
        .unwrap_or(false);
    if !local {
        return false;
    }
    config.self_hosted_search_url =
        std::mem::replace(&mut config.search_url, DEFAULT_SEARCH_URL.into());
    config.self_hosted_search = true;
    true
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
        ("selfHostedSearchUrl", &config.self_hosted_search_url),
    ] {
        if !(search.starts_with("http://") || search.starts_with("https://"))
            || !search.contains("%s")
            || search.len() > 512
        {
            return Err(format!("{name} must be an http(s) address containing %s."));
        }
    }

    for (name, sites) in [
        (
            "keepSignedIn",
            privacy.keep_signed_in.iter().collect::<Vec<_>>(),
        ),
        ("plainHttpSites", privacy.plain_http_sites.iter().collect()),
        ("unblockedSites", privacy.unblocked_sites.iter().collect()),
    ] {
        if sites.len() > 500 || !sites.iter().all(|site| is_site_name(site)) {
            return Err(format!("{name} must list sites such as \"github.com\"."));
        }
    }
    if privacy.site_permissions.len() > 2000
        || !privacy.site_permissions.iter().all(|entry| {
            site_permission(entry).is_some_and(|(site, name, _)| {
                is_site_name(site) && PERMISSIONS.iter().any(|(known, _, _)| *known == name)
            })
        })
    {
        return Err(
            "sitePermissions entries must read like \"meet.google.com camera allow\".".into(),
        );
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
    fn shortcuts_are_read_by_name() {
        let mut shortcuts = Shortcuts::default();
        let names: Vec<&str> = shortcuts.actions().iter().map(|(name, _)| *name).collect();
        let slots: Vec<&str> = shortcuts.slots().iter().map(|(name, _)| *name).collect();
        assert_eq!(names, slots);
        let read: Shortcuts =
            serde_json::from_str(r#"{"newTab":"Ctrl+N","gone":"Ctrl+Q"}"#).unwrap();
        assert_eq!(read.new_tab, "Ctrl+N");
        assert_eq!(read.close_tab, "Ctrl+W");
        let written = serde_json::to_string(&read).unwrap();
        let again: Shortcuts = serde_json::from_str(&written).unwrap();
        assert_eq!(again.actions(), read.actions());
        assert!(serde_json::from_str::<Shortcuts>(r#"{"newTab":3}"#).is_err());
    }

    #[test]
    fn the_old_webrtc_setting_is_read_and_ignored() {
        let config: CustomizationConfig =
            serde_json::from_str(r#"{"privacy": {"webrtcMainRouteOnly": false}}"#).unwrap();
        let saved = serde_json::to_string(&config).unwrap();
        assert!(!saved.contains("webrtc"));
    }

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
        config.self_hosted_search_url = "https://example.com/".into();
        assert!(validate(&config).is_err());
    }

    #[test]
    fn a_local_page_gives_its_search_address() {
        for (page, want) in [
            (
                "http://localhost:9123/",
                Some("http://localhost:9123/search?q=%s"),
            ),
            (
                "http://localhost:9123/search?q=rust&page=2#top",
                Some("http://localhost:9123/search?q=%s"),
            ),
            (
                "http://192.168.1.50/searxng/",
                Some("http://192.168.1.50/searxng/search?q=%s"),
            ),
            ("https://example.com/", None),
            ("file:///C:/page.html", None),
        ] {
            assert_eq!(
                super::self_hosted_from_page(page).as_deref(),
                want,
                "{page}"
            );
        }
    }

    #[test]
    fn a_home_network_engine_becomes_the_self_hosted_one() {
        let source = r#"{"searchUrl":"http://localhost:8080/search?q=%s","fallbackSearchUrl":"https://html.duckduckgo.com/html/?q=%s"}"#;
        let mut config: CustomizationConfig = serde_json::from_str(source).unwrap();
        assert!(move_self_hosted_search(&mut config));
        assert!(config.self_hosted_search);
        assert_eq!(
            config.self_hosted_search_url,
            "http://localhost:8080/search?q=%s"
        );
        assert_eq!(config.search_url, DEFAULT_SEARCH_URL);
        assert!(!serde_json::to_string(&config)
            .unwrap()
            .contains("fallbackSearchUrl"));
        // A public custom engine stays the engine.
        config.search_url = "https://search.example/?q=%s".into();
        assert!(!move_self_hosted_search(&mut config));
    }

    #[test]
    fn default_shortcuts_all_parse_and_never_share_a_key() {
        let keys = shortcut_keys(&Shortcuts::default());
        assert_eq!(keys.len(), Shortcuts::default().actions().len());
        for (index, (action, combo)) in keys.iter().enumerate() {
            for (other, other_combo) in &keys[index + 1..] {
                assert_ne!(combo, other_combo, "{action} and {other}");
            }
        }
    }

    #[test]
    fn kept_sites_must_be_plain_lowercase_sites() {
        let mut config = CustomizationConfig::default();
        config.privacy.keep_signed_in = vec!["github.com".into(), "bbc.co.uk".into()];
        assert!(validate(&config).is_ok());
        for bad in ["GitHub.com", "", "a b.com", "evil.com/path"] {
            config.privacy.keep_signed_in = vec![bad.into()];
            assert!(validate(&config).is_err(), "{bad}");
        }
        config.privacy.keep_signed_in = Vec::new();
        config.privacy.unblocked_sites = vec!["example.com".into()];
        assert!(validate(&config).is_ok());
        config.privacy.unblocked_sites = vec!["Example.com".into()];
        assert!(validate(&config).is_err());
    }

    #[test]
    fn site_exceptions_are_checked() {
        let mut config = CustomizationConfig::default();
        config.privacy.plain_http_sites = vec!["neverssl.com".into()];
        config.privacy.site_permissions = vec!["meet.google.com camera allow".into()];
        assert!(validate(&config).is_ok());
        assert_eq!(
            config
                .privacy
                .permission_answer("meet.google.com", "camera"),
            Some(true)
        );
        assert_eq!(
            config
                .privacy
                .permission_answer("meet.google.com", "microphone"),
            None
        );
        config.privacy.plain_http_sites = vec!["http://neverssl.com".into()];
        assert!(validate(&config).is_err());
        config.privacy.plain_http_sites.clear();
        for bad in [
            "meet.google.com everything allow",
            "meet.google.com camera yes",
            "Meet.com camera allow",
            "a.com camera allow extra",
        ] {
            config.privacy.site_permissions = vec![bad.into()];
            assert!(validate(&config).is_err(), "{bad}");
        }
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
    fn the_theme_follows_windows_unless_chosen() {
        assert_eq!(CustomizationConfig::default().theme, Theme::Windows);
        let config: CustomizationConfig = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!(config.theme, Theme::Light);
        let written = serde_json::to_string(&CustomizationConfig::default()).unwrap();
        assert!(written.contains(r#""theme":"windows""#));
        assert!(serde_json::from_str::<CustomizationConfig>(r#"{"theme":"blue"}"#).is_err());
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
