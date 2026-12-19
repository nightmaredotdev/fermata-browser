use crate::json::{Map, ToJson, Value};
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

#[derive(Debug, Clone)]
pub struct CustomizationConfig {
    /// Light, dark, or Windows' setting for apps (the default). Windows' high contrast,
    /// when on, is used whatever this says.
    pub theme: Theme,
    pub webpage: Webpage,
    pub shortcuts: Shortcuts,
    pub performance: Performance,
    pub privacy: PrivacyDeclaration,
    /// Search engine template; `%s` is replaced by the encoded query.
    pub search_url: String,
    /// Searches go to the self-hosted engine first; while it cannot be reached, the
    /// chosen engine (`search_url`) takes over, with fallbacks on.
    pub self_hosted_search: bool,
    /// The self-hosted engine's template.
    pub self_hosted_search_url: String,
}

impl Default for CustomizationConfig {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            webpage: Webpage::default(),
            shortcuts: Shortcuts::default(),
            performance: Performance::default(),
            privacy: PrivacyDeclaration::default(),
            search_url: DEFAULT_SEARCH_URL.into(),
            self_hosted_search: false,
            self_hosted_search_url: DEFAULT_SELF_HOSTED_SEARCH_URL.into(),
        }
    }
}

/// Fermata's colours, and the light or dark sites are told (see `toolbar::read_theme`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Windows,
    Light,
    Dark,
}

impl Theme {
    fn name(self) -> &'static str {
        match self {
            Theme::Windows => "windows",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Webpage {
    /// Off: pages load without running their scripts (Fermata's own scripts still run).
    pub javascript: bool,
    /// The engine's right-click menu on pages (Back, Refresh, Copy, Open link in new
    /// window, ...). Off: right-clicking a page does nothing.
    pub context_menu: bool,
    /// DRM-protected media (Widevine) plays: the engine's bundled Widevine module is
    /// registered. Off by default, as in LibreWolf: the module is closed source, and
    /// sites can see it is there.
    pub drm: bool,
    /// The user's extensions turned off, by folder name (see `extensions`).
    pub extensions_off: Vec<String>,
}

impl Default for Webpage {
    fn default() -> Self {
        Self {
            javascript: true,
            context_menu: true,
            drm: false,
            extensions_off: Vec::new(),
        }
    }
}

// Unknown names are skipped here, not refused, so a shortcut that was removed (such as
// `popOutSplit` or `splitRight`) does not make an older preferences file invalid.
#[derive(Debug, Clone)]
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
    /// Moves the active tab to the picture-in-picture window, or brings that window's
    /// tab back and shows it.
    pub picture_in_picture: String,
    /// Puts the picture-in-picture tab back on the strip without showing it.
    pub pip_back: String,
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
    pub fn actions(&self) -> [(&'static str, &str); 25] {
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
            ("pipBack", &self.pip_back),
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
    fn slots(&mut self) -> [(&'static str, &mut String); 25] {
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
            ("pipBack", &mut self.pip_back),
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
            pip_back: "Ctrl+Alt+Shift+P".into(),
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

#[derive(Debug, Clone)]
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

#[derive(Debug, Clone)]
pub struct PrivacyDeclaration {
    /// Ads blocked by uBlock Origin Lite (`aggressiveAdTrackerBlocking`, its old name).
    pub aggressive_ad_tracker_blocking: bool,
    /// The engine's strict tracking prevention, and third-party cookies blocked.
    pub block_trackers: bool,
    /// Cookie banners refused (`consent.js`) and, with ads blocked, hidden by Lite's
    /// cookie-notice list.
    pub hide_cookie_banners: bool,
    /// DNS lookups go encrypted to Quad9 instead of the network's resolver. Applies
    /// from the next start.
    pub encrypted_dns: bool,
    /// Cookies of sites not open in any tab are deleted: after a site's last tab
    /// closes, and after pages a tab only passed through (redirect trackers).
    pub forget_closed_sites: bool,
    /// A site without HTTPS is refused instead of loading over plain HTTP.
    pub strict_https: bool,
    /// Pages send their address (the Referer) only to their own site. Applies to
    /// tabs opened after the setting changes.
    pub no_cross_site_referrer: bool,
    /// Permissions refused without asking (see `PERMISSIONS`); the rest are asked
    /// for, and an answer lasts until Fermata closes.
    pub refused_permissions: Vec<String>,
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
    /// The engine may ask the network for a proxy (WPAD), as Windows' "Automatically
    /// detect settings" says. Off by default (see `engine::proxy_arguments`).
    pub proxy_auto_detect: bool,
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
            block_trackers: true,
            hide_cookie_banners: true,
            encrypted_dns: true,
            forget_closed_sites: true,
            strict_https: true,
            no_cross_site_referrer: false,
            refused_permissions: PERMISSIONS
                .iter()
                .filter(|(_, _, refused)| *refused)
                .map(|(name, _, _)| (*name).to_owned())
                .collect(),
            fallbacks: true,
            keep_signed_in: Vec::new(),
            plain_http_sites: Vec::new(),
            unblocked_sites: Vec::new(),
            site_permissions: Vec::new(),
            resist_fingerprinting: false,
            proxy_auto_detect: false,
            hide_from_capture: false,
            clear_copies: false,
        }
    }
}

/// Where a setting of preferences.json is kept, to read it or write it.
enum Slot<'a> {
    Switch(&'a mut bool),
    Text(&'a mut String),
    Texts(&'a mut Vec<String>),
    Count(&'a mut usize),
    Theme(&'a mut Theme),
    /// A group of settings. With `true`, names it does not know are skipped instead of
    /// refused.
    Group(Vec<(&'static str, Slot<'a>)>, bool),
    /// A removed setting: still accepted in older files, and no longer written.
    Gone,
}

impl CustomizationConfig {
    /// Every setting by its name in preferences.json, in the order they are written.
    fn slots(&mut self) -> Vec<(&'static str, Slot<'_>)> {
        let webpage = &mut self.webpage;
        let performance = &mut self.performance;
        let privacy = &mut self.privacy;
        vec![
            ("appearance", Slot::Gone),
            ("theme", Slot::Theme(&mut self.theme)),
            (
                "webpage",
                Slot::Group(
                    vec![
                        ("reduceMotion", Slot::Gone),
                        ("javascript", Slot::Switch(&mut webpage.javascript)),
                        ("contextMenu", Slot::Switch(&mut webpage.context_menu)),
                        ("drm", Slot::Switch(&mut webpage.drm)),
                        ("extensionsOff", Slot::Texts(&mut webpage.extensions_off)),
                    ],
                    false,
                ),
            ),
            (
                "shortcuts",
                Slot::Group(
                    self.shortcuts
                        .slots()
                        .into_iter()
                        .map(|(name, slot)| (name, Slot::Text(slot)))
                        .collect(),
                    true,
                ),
            ),
            (
                "performance",
                Slot::Group(
                    vec![
                        ("maxLiveTabs", Slot::Count(&mut performance.max_live_tabs)),
                        (
                            "softwareRendering",
                            Slot::Switch(&mut performance.software_rendering),
                        ),
                    ],
                    false,
                ),
            ),
            (
                "privacy",
                Slot::Group(
                    vec![
                        (
                            "aggressiveAdTrackerBlocking",
                            Slot::Switch(&mut privacy.aggressive_ad_tracker_blocking),
                        ),
                        ("blockTrackers", Slot::Switch(&mut privacy.block_trackers)),
                        (
                            "hideCookieBanners",
                            Slot::Switch(&mut privacy.hide_cookie_banners),
                        ),
                        // Fixed rules once written out; Fermata has no history,
                        // password store or telemetry to switch on.
                        ("clearOnClose", Slot::Gone),
                        ("saveHistory", Slot::Gone),
                        ("savePasswords", Slot::Gone),
                        ("telemetry", Slot::Gone),
                        ("encryptedDns", Slot::Switch(&mut privacy.encrypted_dns)),
                        (
                            "forgetClosedSites",
                            Slot::Switch(&mut privacy.forget_closed_sites),
                        ),
                        ("strictHttps", Slot::Switch(&mut privacy.strict_https)),
                        ("webrtcMainRouteOnly", Slot::Gone),
                        (
                            "noCrossSiteReferrer",
                            Slot::Switch(&mut privacy.no_cross_site_referrer),
                        ),
                        ("clipboardClearSeconds", Slot::Gone),
                        (
                            "refusedPermissions",
                            Slot::Texts(&mut privacy.refused_permissions),
                        ),
                        ("askBeforeDownload", Slot::Gone),
                        (
                            "hideFromCapture",
                            Slot::Switch(&mut privacy.hide_from_capture),
                        ),
                        ("clearCopies", Slot::Switch(&mut privacy.clear_copies)),
                        ("fallbacks", Slot::Switch(&mut privacy.fallbacks)),
                        ("keepSignedIn", Slot::Texts(&mut privacy.keep_signed_in)),
                        ("ublock", Slot::Gone),
                        ("plainHttpSites", Slot::Texts(&mut privacy.plain_http_sites)),
                        ("unblockedSites", Slot::Texts(&mut privacy.unblocked_sites)),
                        (
                            "sitePermissions",
                            Slot::Texts(&mut privacy.site_permissions),
                        ),
                        (
                            "resistFingerprinting",
                            Slot::Switch(&mut privacy.resist_fingerprinting),
                        ),
                        (
                            "proxyAutoDetect",
                            Slot::Switch(&mut privacy.proxy_auto_detect),
                        ),
                    ],
                    false,
                ),
            ),
            ("searchUrl", Slot::Text(&mut self.search_url)),
            ("fallbackSearchUrl", Slot::Gone),
            (
                "selfHostedSearch",
                Slot::Switch(&mut self.self_hosted_search),
            ),
            (
                "selfHostedSearchUrl",
                Slot::Text(&mut self.self_hosted_search_url),
            ),
        ]
    }

    /// Reads preferences.json: each setting given replaces its default.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let value = crate::json::parse(text).ok_or("it is not valid JSON")?;
        let mut config = Self::default();
        read_slots(&mut config.slots(), &value, false, "")?;
        Ok(config)
    }

    pub fn to_json(&self) -> String {
        let mut map = Map::new();
        write_slots(self.clone().slots(), &mut map);
        Value::Object(map).to_string()
    }
}

fn read_slots(
    slots: &mut [(&'static str, Slot)],
    value: &Value,
    lenient: bool,
    at: &str,
) -> Result<(), String> {
    let map = value
        .as_object()
        .ok_or_else(|| format!("{} must be an object", at.trim_end_matches('.')))?;
    for (name, value) in map {
        let Some((_, slot)) = slots.iter_mut().find(|(known, _)| known == name) else {
            if lenient {
                continue;
            }
            return Err(format!("{at}{name} is not a setting"));
        };
        let wrong = || format!("{at}{name} is not the right kind of value");
        match slot {
            Slot::Switch(to) => **to = value.as_bool().ok_or_else(wrong)?,
            Slot::Text(to) => **to = value.as_str().ok_or_else(wrong)?.to_owned(),
            Slot::Texts(to) => {
                **to = value
                    .as_array()
                    .and_then(|list| {
                        list.iter()
                            .map(|item| item.as_str().map(str::to_owned))
                            .collect()
                    })
                    .ok_or_else(wrong)?;
            }
            Slot::Count(to) => {
                **to = value
                    .as_u64()
                    .and_then(|count| usize::try_from(count).ok())
                    .ok_or_else(wrong)?;
            }
            Slot::Theme(to) => {
                **to = [Theme::Windows, Theme::Light, Theme::Dark]
                    .into_iter()
                    .find(|theme| value.as_str() == Some(theme.name()))
                    .ok_or("theme must be windows, light or dark")?;
            }
            Slot::Group(inner, lenient) => {
                read_slots(inner, value, *lenient, &format!("{at}{name}."))?;
            }
            Slot::Gone => {}
        }
    }
    Ok(())
}

fn write_slots(slots: Vec<(&'static str, Slot)>, out: &mut Map) {
    for (name, slot) in slots {
        let value = match slot {
            Slot::Switch(value) => Value::Bool(*value),
            Slot::Text(value) => value.to_json(),
            Slot::Texts(value) => value.to_json(),
            Slot::Count(value) => value.to_json(),
            Slot::Theme(value) => value.name().into(),
            Slot::Group(inner, _) => {
                let mut map = Map::new();
                write_slots(inner, &mut map);
                Value::Object(map)
            }
            Slot::Gone => continue,
        };
        out.push((name.to_owned(), value));
    }
}

pub fn preferences_path(config_dir: &Path) -> PathBuf {
    config_dir.join("preferences.json")
}

/// Where preferences that could not be used are kept, for the user to look at.
pub const SET_ASIDE: &str = "preferences.json.bad";

/// The preferences at start, made with the defaults on the first one. A file that is
/// not valid preferences (cut off, or edited by hand) does not keep Fermata from
/// starting: it is moved to `SET_ASIDE` and the defaults are used instead. The flag
/// says whether that happened, so the user can be told.
pub fn load_or_create(config_dir: &Path) -> Result<(CustomizationConfig, bool), String> {
    let path = preferences_path(config_dir);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let config = CustomizationConfig::default();
            write_preferences(config_dir, &config)?;
            return Ok((config, false));
        }
        Err(error) => return Err(format!("Could not read the preferences: {error}")),
    };
    let read = String::from_utf8(bytes)
        .map_err(|_| "it is not text".to_owned())
        .and_then(|text| CustomizationConfig::from_json(&text))
        .and_then(|config| validate(&config).map(|()| config));
    match read {
        Ok(mut config) => {
            if move_self_hosted_search(&mut config) {
                write_preferences(config_dir, &config)?;
            }
            Ok((config, false))
        }
        Err(_) => {
            // Moved, not deleted, and before the defaults are written over it.
            fs::rename(&path, config_dir.join(SET_ASIDE))
                .map_err(|error| format!("Could not set the broken preferences aside: {error}"))?;
            let config = CustomizationConfig::default();
            write_preferences(config_dir, &config)?;
            Ok((config, true))
        }
    }
}

pub fn save(config_dir: &Path, config: CustomizationConfig) -> Result<CustomizationConfig, String> {
    validate(&config)?;
    write_preferences(config_dir, &config)?;
    Ok(config)
}

/// Written beside the file, then moved over it: a crash or power cut while saving
/// leaves the previous preferences whole, never half a file.
fn write_preferences(config_dir: &Path, config: &CustomizationConfig) -> Result<(), String> {
    let next = config_dir.join("preferences.tmp");
    fs::create_dir_all(config_dir)
        .and_then(|()| fs::write(&next, config.to_json()))
        .and_then(|()| fs::rename(&next, preferences_path(config_dir)))
        .map_err(|error| format!("Could not save the preferences: {error}"))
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
    // Each shortcut is a key name such as "Ctrl+Shift+T"; an empty one does nothing.
    let usable = |keys: &str| keys.len() <= 32 && !keys.contains(char::is_control);
    if let Some((name, _)) = config
        .shortcuts
        .actions()
        .into_iter()
        .find(|(_, keys)| !usable(keys))
    {
        return Err(format!("The shortcut {name} must be a short key name."));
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
        let read =
            CustomizationConfig::from_json(r#"{"shortcuts":{"newTab":"Ctrl+N","gone":"Ctrl+Q"}}"#)
                .unwrap();
        assert_eq!(read.shortcuts.new_tab, "Ctrl+N");
        assert_eq!(read.shortcuts.close_tab, "Ctrl+W");
        let again = CustomizationConfig::from_json(&read.to_json()).unwrap();
        assert_eq!(again.shortcuts.actions(), read.shortcuts.actions());
        assert!(CustomizationConfig::from_json(r#"{"shortcuts":{"newTab":3}}"#).is_err());
    }

    #[test]
    fn the_old_webrtc_setting_is_read_and_ignored() {
        let config =
            CustomizationConfig::from_json(r#"{"privacy": {"webrtcMainRouteOnly": false}}"#)
                .unwrap();
        let saved = config.to_json();
        assert!(!saved.contains("webrtc"));
    }

    #[test]
    fn the_defaults_pass_their_own_checks() {
        let defaults = CustomizationConfig::default();
        assert_eq!(validate(&defaults), Ok(()));
        // One live tab and the graphics card on: the lightest setup that still draws well.
        assert_eq!(defaults.performance.max_live_tabs, 1);
        assert!(!defaults.performance.software_rendering);
    }

    #[test]
    fn the_old_fixed_rules_are_read_and_ignored() {
        let old = r#"{"privacy":{"clearOnClose":false,"saveHistory":true,"savePasswords":true,"telemetry":true}}"#;
        let saved = CustomizationConfig::from_json(old).unwrap().to_json();
        for gone in ["clearOnClose", "saveHistory", "savePasswords", "telemetry"] {
            assert!(!saved.contains(gone), "{gone} was written back");
        }
    }

    #[test]
    fn shortcuts_must_be_short_key_names() {
        let mut config = CustomizationConfig::default();
        config.shortcuts.new_tab = "Ctrl+\n".into();
        assert!(validate(&config).unwrap_err().contains("newTab"));
        config.shortcuts.new_tab = "Ctrl+".repeat(7);
        assert!(validate(&config).is_err());
        config.shortcuts.new_tab = String::new();
        assert_eq!(validate(&config), Ok(()));
        config.shortcuts.new_tab = "Ctrl+Alt+Shift+N".into();
        assert_eq!(validate(&config), Ok(()));
    }

    #[test]
    fn broken_preferences_are_set_aside_not_fatal() {
        let folder = std::env::temp_dir().join(format!("fermata-prefs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        // None yet: the defaults are written.
        let (first, broken) = load_or_create(&folder).unwrap();
        assert!(!broken);
        assert_eq!(first.performance.max_live_tabs, 1);
        assert!(preferences_path(&folder).exists());
        // A saved change reads back, and no temporary file is left.
        let mut changed = first.clone();
        changed.performance.max_live_tabs = 3;
        save(&folder, changed).unwrap();
        assert_eq!(
            load_or_create(&folder).unwrap().0.performance.max_live_tabs,
            3
        );
        assert!(!folder.join("preferences.tmp").exists());
        // Cut off, not text, or out of range: kept aside, and the defaults used.
        for bad in [
            &b"{\"performance\":{\"maxLiv"[..],
            b"\xff\xfe{}",
            b"{\"performance\":{\"maxLiveTabs\":40}}",
        ] {
            fs::write(preferences_path(&folder), bad).unwrap();
            let (config, broken) = load_or_create(&folder).unwrap();
            assert!(broken);
            assert_eq!(config.performance.max_live_tabs, 1);
            assert_eq!(fs::read(folder.join(SET_ASIDE)).unwrap(), bad);
            assert!(
                !load_or_create(&folder).unwrap().1,
                "the defaults were not saved"
            );
        }
        let _ = fs::remove_dir_all(&folder);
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
        let mut config = CustomizationConfig::from_json(source).unwrap();
        assert!(move_self_hosted_search(&mut config));
        assert!(config.self_hosted_search);
        assert_eq!(
            config.self_hosted_search_url,
            "http://localhost:8080/search?q=%s"
        );
        assert_eq!(config.search_url, DEFAULT_SEARCH_URL);
        assert!(!config.to_json().contains("fallbackSearchUrl"));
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
        let source = r#"{ "webpage": { "unexpected": true } }"#;
        assert!(CustomizationConfig::from_json(source).is_err());
        assert!(CustomizationConfig::from_json(r#"{ "unexpected": 1 }"#).is_err());
    }
}

#[cfg(test)]
mod older_files {
    use super::*;

    #[test]
    fn removed_shortcuts_are_ignored() {
        let source =
            r#"{"shortcuts":{"popOutSplit":"Ctrl+Alt+Shift+Backspace","newTab":"Ctrl+N"}}"#;
        let config = CustomizationConfig::from_json(source).unwrap();
        assert_eq!(config.shortcuts.new_tab, "Ctrl+N");
        assert!(validate(&config).is_ok());
    }

    #[test]
    fn files_without_newer_settings_still_load() {
        let source =
            r#"{"performance":{"maxLiveTabs":2},"privacy":{"aggressiveAdTrackerBlocking":true}}"#;
        let config = CustomizationConfig::from_json(source).unwrap();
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
        let config = CustomizationConfig::from_json(r#"{"theme":"light"}"#).unwrap();
        assert_eq!(config.theme, Theme::Light);
        let written = CustomizationConfig::default().to_json();
        assert!(written.contains(r#""theme":"windows""#));
        assert!(CustomizationConfig::from_json(r#"{"theme":"blue"}"#).is_err());
    }

    #[test]
    fn removed_settings_still_load_and_are_not_written_back() {
        let source = r#"{"appearance":{"theme":"light"},"webpage":{"reduceMotion":false},"privacy":{"clipboardClearSeconds":60,"askBeforeDownload":"never"}}"#;
        let config = CustomizationConfig::from_json(source).unwrap();
        assert!(validate(&config).is_ok());
        let written = config.to_json();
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
