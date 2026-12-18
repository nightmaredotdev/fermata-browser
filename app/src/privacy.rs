//! The temporary profile, and everything Fermata sets up on each tab's view: settings,
//! the ad and cookie hooks, permission refusals and the events that feed the toolbar.

use crate::{browser, state, state::View, window};
use std::{
    cell::{Cell, RefCell},
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    rc::Rc,
};
use url::Url;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    CallDevToolsProtocolMethodCompletedHandler, ContainsFullScreenElementChangedEventHandler,
    ContentLoadingEventHandler, ContextMenuRequestedEventHandler, CustomItemSelectedEventHandler,
    DOMContentLoadedEventHandler, DevToolsProtocolEventReceivedEventHandler,
    DocumentTitleChangedEventHandler, DownloadStartingEventHandler, FocusChangedEventHandler,
    GetCookiesCompletedHandler, IsDocumentPlayingAudioChangedEventHandler,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler, SourceChangedEventHandler,
    StateChangedEventHandler, WindowCloseRequestedEventHandler, ZoomFactorChangedEventHandler,
};
use windows::core::{w, Interface, BOOL, HSTRING, PWSTR};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_ICONWARNING, MB_YESNO,
};

const CONSENT_SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/consent.js"));
const YOUTUBE_SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/youtube.js"));
const MEDIA_SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/media.js"));
const REFERRER_SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/referrer.js"));
const COPY_SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/copy.js"));
const TYPED_SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/typed.js"));
/// The isolated world `copy.js` and `typed.js` run in, out of the page's sight.
const COPY_WORLD: &str = "fermata-copy";

/// Also returns the tab list the newest profile left by a crash holds (see `recovery`).
pub fn create_session_directory() -> Result<(PathBuf, File, Option<String>), String> {
    let root = std::env::temp_dir().join("fermata-sessions");
    fs::create_dir_all(&root)
        .map_err(|error| format!("Could not create the temporary session root: {error}"))?;
    let left = remove_stale_sessions(&root);
    // Profiles left by a crash under Fermata's old name, Still.
    let old = std::env::temp_dir().join("still-browser-sessions");
    remove_stale_sessions(&old);
    let _ = fs::remove_dir(old);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let session = root.join(format!("session-{}-{stamp}", std::process::id()));
    fs::create_dir_all(&session)
        .map_err(|error| format!("Could not create the temporary browser profile: {error}"))?;
    let lock_path = session.join("session.lock");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(|error| format!("Could not create the session lock: {error}"))?;
    lock.try_lock()
        .map_err(|error| format!("Could not lock the temporary browser profile: {error}"))?;
    Ok((session, lock, left))
}

/// Deletes the profiles no running Fermata holds; returns the tab list of the newest
/// that has one.
fn remove_stale_sessions(root: &Path) -> Option<String> {
    let Ok(entries) = fs::read_dir(root) else {
        return None;
    };
    let mut newest: Option<(u128, String)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && entry.file_name().to_string_lossy().starts_with("session-") {
            let lock_path = path.join("session.lock");
            let Ok(lock) = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(lock_path)
            else {
                continue;
            };
            if lock.try_lock().is_ok() {
                let _ = lock.unlock();
                drop(lock);
                // Named `session-<process>-<milliseconds>`.
                let stamp = entry
                    .file_name()
                    .to_string_lossy()
                    .rsplit('-')
                    .next()
                    .and_then(|stamp| stamp.parse().ok())
                    .unwrap_or(0);
                if let Some(list) = crate::recovery::read(&path) {
                    if newest.as_ref().is_none_or(|(newer, _)| stamp > *newer) {
                        newest = Some((stamp, list));
                    }
                }
                let _ = fs::remove_dir_all(path);
            }
        }
    }
    newest.map(|(_, list)| list)
}

/// Deletes the profile once WebView2 has exited and released it.
pub fn remove_session(path: &Path, lock: Option<File>) {
    if let Some(lock) = lock {
        let _ = lock.unlock();
        drop(lock);
    }
    for _ in 0..5 {
        if fs::remove_dir_all(path).is_ok() || !path.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// The modifier keys held right now, as `customization::MOD_*` bits.
fn held_modifiers() -> u8 {
    use crate::customization::{MOD_ALT, MOD_CTRL, MOD_META, MOD_SHIFT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    };
    let held = |vk: VIRTUAL_KEY| unsafe { GetKeyState(vk.0 as i32) < 0 };
    (held(VK_CONTROL) as u8 * MOD_CTRL)
        | (held(VK_SHIFT) as u8 * MOD_SHIFT)
        | (held(VK_MENU) as u8 * MOD_ALT)
        | ((held(VK_LWIN) || held(VK_RWIN)) as u8 * MOD_META)
}

/// Ctrl+C or Ctrl+Insert, which copy (see `copy.js`).
fn is_copy_key(key: u32) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_INSERT;
    (key == u32::from(b'C') || key == u32::from(VK_INSERT.0))
        && held_modifiers() == crate::customization::MOD_CTRL
}

/// Ctrl+0 on either row of keys: WebView2 zooms with Ctrl+plus/minus but has no reset.
fn is_zoom_reset(key: u32) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_NUMPAD0;
    (key == u32::from(b'0') || key == u32::from(VK_NUMPAD0.0))
        && held_modifiers() == crate::customization::MOD_CTRL
}

/// Whether the current keyboard layout types a character for the key with Ctrl+Alt
/// (that is, AltGr) held, and Shift if `shift`.
fn types_character(key: u32, shift: bool) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, ToUnicodeEx, VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    let mut keys = [0u8; 256];
    keys[usize::from(VK_CONTROL.0)] = 0x80;
    keys[usize::from(VK_MENU.0)] = 0x80;
    if shift {
        keys[usize::from(VK_SHIFT.0)] = 0x80;
    }
    let mut text = [0u16; 4];
    // Flag 4 leaves the keyboard state (such as a pending dead key) untouched.
    let count = unsafe { ToUnicodeEx(key, 0, &keys, &mut text, 4, Some(GetKeyboardLayout(0))) };
    // A dead key (-1) starts a character; control codes (Backspace, Enter) type none.
    count < 0 || (count > 0 && text[0] >= 0x20 && text[0] != 0x7F)
}

/// Matches a key press in a page or the address box against the configured shortcuts.
/// Returns the action name, if any.
/// Back (`false`) or forward (`true`) keys: Alt+Left and Alt+Right, and a keyboard's
/// own Back and Forward keys.
/// Whether the link being opened in a new window was Shift+clicked (without Ctrl,
/// which opens a tab): it goes to the link preview. The page reports the click after
/// the fact, so the keys are read as they are now.
fn glance_click() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_SHIFT};
    let held = |vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| unsafe {
        GetAsyncKeyState(vk.0 as i32) < 0
    };
    held(VK_SHIFT) && !held(VK_CONTROL)
}

pub fn history_key(key: u32) -> Option<bool> {
    use crate::customization::MOD_ALT;
    let mods = held_modifiers();
    match (key, mods) {
        (0x25, MOD_ALT) | (0xA6, 0) => Some(false),
        (0x27, MOD_ALT) | (0xA7, 0) => Some(true),
        _ => None,
    }
}

pub fn forwarded_shortcut(key: u32) -> Option<&'static str> {
    use crate::customization::{MOD_ALT, MOD_CTRL, MOD_SHIFT};
    let mods = held_modifiers();
    // AltGr arrives as Ctrl+Alt; on layouts such as Spanish it types characters (`\`,
    // `}`) that a Ctrl+Alt shortcut must not swallow.
    let ctrl_alt = MOD_CTRL | MOD_ALT;
    if mods & ctrl_alt == ctrl_alt && types_character(key, mods & MOD_SHIFT != 0) {
        return None;
    }
    state::with(|browser| {
        browser
            .shortcut_keys
            .iter()
            .find(|(_, combo)| *combo == (key, mods))
            .map(|(action, _)| *action)
    })
    .flatten()
}

pub(crate) fn read_text(
    read: impl FnOnce(&mut PWSTR) -> windows::core::Result<()>,
) -> Option<String> {
    let mut raw = PWSTR::null();
    read(&mut raw).ok()?;
    let text = unsafe { raw.to_string() };
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(raw.0.cast())) };
    text.ok()
}

pub fn read_uri(read: impl FnOnce(&mut PWSTR) -> windows::core::Result<()>) -> Option<Url> {
    Url::parse(&read_text(read)?).ok()
}

/// Windows records in each downloaded file which page and site it came from (the
/// `Zone.Identifier` stream). Only the zone stays, which Windows' "from the internet"
/// warnings need; the addresses go. Done on the `.part` file before it is renamed, and
/// again on the renamed file in case the stream was written meanwhile.
fn forget_download_origin(path: &str) {
    let stream = format!("{path}:Zone.Identifier");
    let Ok(text) = fs::read_to_string(&stream) else {
        return;
    };
    if !text.contains("Url=") {
        return;
    }
    let kept: String = text
        .lines()
        .filter(|line| !line.contains("Url="))
        .map(|line| format!("{line}\r\n"))
        .collect();
    let _ = fs::write(&stream, kept);
}

thread_local! {
    /// Site storage this session used: (site whose tab it belongs to, what to clear).
    static STORED: RefCell<Vec<(String, Stored)>> = const { RefCell::new(Vec::new()) };
    /// Cookies of sites without a tab wait for a live page to delete them through.
    static SWEEP_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Per tab, the plain-HTTP address whose HTTPS version is loading, and that
    /// navigation's id once it has started.
    static UPGRADING: RefCell<Vec<Upgrading>> = const { RefCell::new(Vec::new()) };
    /// Hosts without HTTPS, allowed over plain HTTP until Fermata closes.
    static PLAIN_HOSTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Navigations cancelled to load a better address (HTTPS, or without tracking
    /// parameters) once they have finished: tab, navigation id, address.
    static REPLACING: RefCell<Vec<(u64, u64, Url)>> = const { RefCell::new(Vec::new()) };
    /// Plain-HTTP pages strict HTTPS refused, by host: the menu offers to allow them.
    static REFUSED: RefCell<Vec<(String, Url)>> = const { RefCell::new(Vec::new()) };
}

struct Upgrading {
    tab: u64,
    original: Url,
    navigation: Option<u64>,
    /// When the upgraded navigation started: each gets its own `UPGRADE_WAIT_MS`.
    started: Option<std::time::Instant>,
}

/// HTTPS first: a plain-HTTP page is loaded over HTTPS instead. Returns the address to
/// load, or `None` to let the navigation go ahead.
fn upgrade(tab: u64, url: &Url, redirected: bool) -> Option<Url> {
    let upgraded = browser::https_upgrade(url)?;
    let host = url.host_str().unwrap_or_default().to_owned();
    if PLAIN_HOSTS.with(|hosts| hosts.borrow().contains(&host)) {
        return None;
    }
    if redirected {
        // The site itself sent the page to plain HTTP; upgrading again would loop.
        plain_http(host);
        return None;
    }
    // Entries of closed tabs go too, so the list holds at most one per open tab.
    let open: Option<Vec<u64>> =
        state::with(|browser| browser.tabs.iter().map(|tab| tab.id).collect());
    UPGRADING.with(|list| {
        let mut list = list.borrow_mut();
        list.retain(|entry| {
            entry.tab != tab && open.as_ref().is_none_or(|open| open.contains(&entry.tab))
        });
        list.push(Upgrading {
            tab,
            original: url.clone(),
            navigation: None,
            started: None,
        });
    });
    Some(upgraded)
}

/// How long an upgraded page may take to start loading before plain HTTP is used, as
/// in Chromium's own HTTPS upgrades; a host without HTTPS often never answers on it.
const UPGRADE_WAIT_MS: u32 = 3000;

/// Notes the id of the navigation that loads an upgraded page.
fn upgrade_started(tab: u64, url: &Url, navigation: u64) {
    let first = UPGRADING.with(|list| {
        let mut list = list.borrow_mut();
        // Another upgrade already waiting has the timer set, for its earlier end.
        let waiting = list.iter().any(|entry| entry.started.is_some());
        let entry = list.iter_mut().find(|entry| {
            entry.tab == tab
                && entry.navigation.is_none()
                && browser::https_upgrade(&entry.original).as_ref() == Some(url)
        })?;
        entry.navigation = Some(navigation);
        entry.started = Some(std::time::Instant::now());
        Some(!waiting)
    });
    if first == Some(true) {
        crate::window::set_timer(crate::window::UPGRADE_TIMER, UPGRADE_WAIT_MS);
    }
}

/// How long an upgrade started at `started` has left to wait (zero: it is due), or
/// `None` if it has not started.
fn upgrade_left(
    started: Option<std::time::Instant>,
    now: std::time::Instant,
) -> Option<std::time::Duration> {
    let wait = std::time::Duration::from_millis(UPGRADE_WAIT_MS.into());
    started.map(|at| wait.saturating_sub(now.duration_since(at)))
}

/// The upgraded page started loading: HTTPS works for it.
fn upgrade_loading(tab: u64, navigation: u64) {
    UPGRADING.with(|list| {
        list.borrow_mut()
            .retain(|entry| !(entry.tab == tab && entry.navigation == Some(navigation)));
    });
}

/// Upgraded pages that have not started loading in time load over plain HTTP.
/// Each falls back once it has waited `UPGRADE_WAIT_MS` itself; the timer is then set
/// for the next one still waiting.
pub fn upgrade_timed_out() {
    crate::window::kill_timer(crate::window::UPGRADE_TIMER);
    let (late, next) = UPGRADING.with(|list| {
        let mut list = list.borrow_mut();
        let now = std::time::Instant::now();
        let (late, waiting): (Vec<_>, Vec<_>) = list
            .drain(..)
            .partition(|entry| upgrade_left(entry.started, now).is_some_and(|left| left.is_zero()));
        let next = waiting
            .iter()
            .filter_map(|entry| upgrade_left(entry.started, now))
            .min();
        *list = waiting;
        (late, next)
    });
    if let Some(left) = next {
        // At least 1 ms: a zero-length Windows timer would fire at once, over and over.
        let left = u32::try_from(left.as_millis()).unwrap_or(UPGRADE_WAIT_MS);
        crate::window::set_timer(crate::window::UPGRADE_TIMER, left.max(1));
    }
    for entry in late {
        let view = state::with(|browser| {
            browser
                .tabs
                .iter()
                .find(|tab| tab.id == entry.tab)
                .and_then(|tab| tab.live_view())
        })
        .flatten();
        if let Some(view) = view {
            fall_back(&view.core, &entry.original);
        }
    }
}

fn plain_http(host: String) {
    crate::toolbar::toast(&format!("Not encrypted: {host} has no HTTPS."));
    PLAIN_HOSTS.with(|hosts| hosts.borrow_mut().push(host));
}

/// Strict HTTPS applies to `host`: it is on, and the host is not one of the sites
/// allowed over plain HTTP.
fn strict_https(host: &str) -> bool {
    state::with(|browser| {
        let privacy = &browser.config.privacy;
        privacy.strict_https && !privacy.plain_http_sites.iter().any(|site| site == host)
    })
    .unwrap_or(false)
}

fn refuse(host: String, url: &Url) {
    crate::toolbar::toast(&format!(
        "Refused: {host} has no HTTPS. The menu can allow it."
    ));
    REFUSED.with(|refused| {
        let mut refused = refused.borrow_mut();
        refused.retain(|(known, _)| *known != host);
        refused.push((host, url.clone()));
    });
}

/// The plain-HTTP address strict HTTPS refused for `host` in this session, if any.
pub fn refused_page(host: &str) -> Option<Url> {
    REFUSED.with(|refused| {
        let refused = refused.borrow();
        refused
            .iter()
            .find(|(known, _)| known == host)
            .map(|(_, url)| url.clone())
    })
}

/// A page whose HTTPS version failed: loads over plain HTTP, or with strict HTTPS on,
/// is refused (the tab keeps the HTTPS attempt's error page).
fn fall_back(core: &ICoreWebView2, original: &Url) {
    let host = original.host_str().unwrap_or_default().to_owned();
    if strict_https(&host) {
        return refuse(host, original);
    }
    plain_http(host);
    unsafe {
        let _ = core.Navigate(&HSTRING::from(original.as_str()));
    }
}

/// With strict HTTPS on, a plain-HTTP page that would load unencrypted (a site sending
/// its own page to HTTP, or a host already known to lack HTTPS) is refused.
fn refused_plain_http(url: &Url, redirected: bool) -> bool {
    let host = url.host_str().unwrap_or_default().to_owned();
    if !strict_https(&host) || browser::https_upgrade(url).is_none() {
        return false;
    }
    let known = PLAIN_HOSTS.with(|hosts| hosts.borrow().contains(&host));
    if redirected || known {
        refuse(host, url);
    }
    redirected || known
}

/// After a navigation: if the HTTPS version of a page failed, the plain-HTTP page loads.
fn upgrade_finished(
    tab: u64,
    core: &ICoreWebView2,
    args: &ICoreWebView2NavigationCompletedEventArgs,
) {
    // Only the upgraded navigation counts; the cancelled plain-HTTP one finishes too.
    let mut navigation = 0;
    unsafe {
        let _ = args.NavigationId(&mut navigation);
    }
    let Some(original) = UPGRADING.with(|list| {
        let mut list = list.borrow_mut();
        let index = list
            .iter()
            .position(|entry| entry.tab == tab && entry.navigation == Some(navigation))?;
        Some(list.remove(index).original)
    }) else {
        return;
    };
    let (mut success, mut status) = (BOOL::default(), COREWEBVIEW2_WEB_ERROR_STATUS::default());
    unsafe {
        let _ = args.IsSuccess(&mut success);
        let _ = args.WebErrorStatus(&mut status);
    }
    if success.as_bool() || status == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
        return;
    }
    fall_back(core, &original);
}

/// Storage a site used, cleared by the same rule as cookies.
#[derive(PartialEq)]
enum Stored {
    /// A page's own storage (local storage, IndexedDB, caches, service workers).
    Origin(url::Origin),
    /// A frame from another site: its storage is kept apart per page site, under
    /// WebView2's storage key ("frame origin/^0page site").
    Partition(String),
}

/// What a frame stores, for a frame showing `frame` in a page showing `page`.
fn frame_storage(frame: &Url, page: &Url) -> Stored {
    let page_site = crate::site::site_of(page);
    if crate::site::site_of(frame) == page_site {
        return Stored::Origin(frame.origin());
    }
    Stored::Partition(format!(
        "{}/^0{}://{page_site}",
        frame.origin().ascii_serialization(),
        page.scheme()
    ))
}

fn stored(site: String, storage: Stored) {
    let forget = state::with(|browser| browser.config.privacy.forget_closed_sites);
    let web = matches!(&storage, Stored::Origin(origin) if origin.is_tuple())
        || matches!(storage, Stored::Partition(_));
    if site.is_empty() || !web || !forget.unwrap_or(false) {
        return;
    }
    STORED.with(|list| {
        let mut list = list.borrow_mut();
        if !list
            .iter()
            .any(|(known, kept)| *known == site && *kept == storage)
        {
            list.push((site, storage));
        }
    });
}

/// The sites open in a tab (awake or asleep): each tab's page, and the sites it went
/// through on the way there since an address was last chosen in Fermata. A sign-in often
/// runs through other sites (Jira through id.atlassian.com, then the company's sign-in
/// page), which keep its state in cookies until it returns.
fn open_sites() -> Vec<String> {
    state::with(|browser| {
        browser
            .tabs
            .iter()
            .flat_map(|tab| {
                let page = Url::parse(&tab.url)
                    .ok()
                    .map(|url| crate::site::site_of(&url));
                page.into_iter().chain(tab.passed.iter().cloned())
            })
            .collect()
    })
    .unwrap_or_default()
}

/// Most sites a tab remembers going through; the oldest is dropped past it.
const MAX_PASSED: usize = 16;

fn passed_through(tab: u64, site: String) {
    if site.is_empty() {
        return;
    }
    state::with(|browser| {
        let Some(tab) = browser.tab(tab) else {
            return;
        };
        if tab.passed.contains(&site) {
            return;
        }
        if tab.passed.len() == MAX_PASSED {
            tab.passed.remove(0);
        }
        tab.passed.push(site);
    });
}

/// Clears the storage of sites no tab shows any more (see `Stored`).
fn clear_unopened_storage(core: &ICoreWebView2) {
    let open = open_sites();
    let gone = STORED.with(|list| {
        let mut list = list.borrow_mut();
        let (gone, kept): (Vec<_>, Vec<_>) = list
            .drain(..)
            .partition(|(site, _)| !open.contains(site) && !crate::keep::is_kept(site));
        *list = kept;
        gone
    });
    for (_, storage) in gone {
        let (method, params) = match storage {
            Stored::Origin(origin) => (
                "Storage.clearDataForOrigin",
                crate::json::json!({ "origin": origin.ascii_serialization(), "storageTypes": "all" }),
            ),
            Stored::Partition(key) => (
                "Storage.clearDataForStorageKey",
                crate::json::json!({ "storageKey": key, "storageTypes": "all" }),
            ),
        };
        devtools(core, method, params, |_, _| {});
    }
}

/// Calls `function` with a page's media players as `this`, including players kept out of
/// the document (as many music sites do). It goes through the engine's protocol rather
/// than a page script, so the page is not marked. The players in the document and those
/// found last time are used at once; only when `found` says that reached nothing
/// playing are they looked for again (a walk through the page's memory, which can take
/// seconds on a big page). `then` gets the reply.
fn on_media(
    core: &ICoreWebView2,
    tab: u64,
    function: &'static str,
    extra: crate::json::Value,
    group: &'static str,
    found: fn(&crate::json::Value) -> bool,
    then: impl FnOnce(Option<crate::json::Value>) + 'static,
) {
    on_media_boxed(core, tab, function, extra, group, found, Box::new(then));
}

fn on_media_boxed(
    core: &ICoreWebView2,
    tab: u64,
    function: &'static str,
    extra: crate::json::Value,
    group: &'static str,
    found: fn(&crate::json::Value) -> bool,
    then: Box<dyn FnOnce(Option<crate::json::Value>)>,
) {
    let known = MEDIA_LISTS.with(|lists| {
        lists
            .borrow()
            .iter()
            .find(|(id, _)| *id == tab)
            .map(|(_, list)| list.clone())
    });
    let reached = move |reply: &Option<crate::json::Value>| {
        reply.as_ref().is_some_and(|reply| {
            reply.get("exceptionDetails").is_none() && reply.get("result").is_some() && found(reply)
        })
    };
    let again = extra.clone();
    let fallback = move |core: &ICoreWebView2, reply: Option<crate::json::Value>| {
        if reached(&reply) {
            then(reply);
        } else {
            call_found_media(core, tab, function, again, group, then);
        }
    };
    match known {
        // The players found last time, with those in the document now.
        Some(list) => {
            let wrapped = format!(
                "function(...args){{const list=[...new Set([...this,...document.querySelectorAll('audio,video')])];return ({function}).apply(list,args)}}"
            );
            let call = media_call(&list, &wrapped, &extra, group);
            devtools(core, "Runtime.callFunctionOn", call, fallback);
        }
        // Only the players in the document.
        None => {
            let args = extra["arguments"]
                .as_array()
                .map(|args| {
                    args.iter()
                        .map(|arg| arg["value"].to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_default();
            let mut call = crate::json::json!({
                "expression": format!("({function}).apply([...document.querySelectorAll('audio,video')],[{args}])"),
                "objectGroup": group,
            });
            if let Some(by_value) = extra.get("returnByValue") {
                call["returnByValue"] = by_value.clone();
            }
            devtools(core, "Runtime.evaluate", call, fallback);
        }
    }
}

/// Looks for the page's players again, then calls `function` with them.
fn call_found_media(
    core: &ICoreWebView2,
    tab: u64,
    function: &'static str,
    extra: crate::json::Value,
    group: &'static str,
    then: impl FnOnce(Option<crate::json::Value>) + 'static,
) {
    call_found_media_boxed(core, tab, function, extra, group, Box::new(then));
}

fn call_found_media_boxed(
    core: &ICoreWebView2,
    tab: u64,
    function: &'static str,
    extra: crate::json::Value,
    group: &'static str,
    then: Box<dyn FnOnce(Option<crate::json::Value>)>,
) {
    find_media(core, tab, move |core, list| {
        let Some(list) = list else {
            return then(None);
        };
        let call = media_call(&list, function, &extra, group);
        devtools(core, "Runtime.callFunctionOn", call, move |_, reply| {
            then(reply)
        });
    });
}

fn media_call(
    list: &str,
    function: &str,
    extra: &crate::json::Value,
    group: &str,
) -> crate::json::Value {
    let mut call = crate::json::json!({
        "objectId": list,
        "functionDeclaration": function,
        "objectGroup": group,
    });
    if let (Some(call), Some(extra)) = (call.as_object_mut(), extra.as_object()) {
        call.extend(extra.clone());
    }
    call
}

/// Finds every media player in a page and keeps the engine's handle on them for the
/// tab's next commands.
fn find_media(
    core: &ICoreWebView2,
    tab: u64,
    then: impl FnOnce(&ICoreWebView2, Option<String>) + 'static,
) {
    find_media_boxed(core, tab, Box::new(then));
}

type FoundMedia = Box<dyn FnOnce(&ICoreWebView2, Option<String>)>;

fn find_media_boxed(core: &ICoreWebView2, tab: u64, then: FoundMedia) {
    let prototype = crate::json::json!({
        "expression": "HTMLMediaElement.prototype",
        "objectGroup": "fermata-query",
    });
    devtools(core, "Runtime.evaluate", prototype, move |core, reply| {
        let Some(prototype) = reply
            .as_ref()
            .and_then(|reply| reply["result"]["objectId"].as_str())
        else {
            return then(core, None);
        };
        let release = crate::json::json!({ "objectGroup": "fermata-media" });
        devtools(core, "Runtime.releaseObjectGroup", release, |_, _| {});
        let query = crate::json::json!({
            "prototypeObjectId": prototype,
            "objectGroup": "fermata-media",
        });
        devtools(core, "Runtime.queryObjects", query, move |core, reply| {
            let list = reply
                .as_ref()
                .and_then(|reply| reply["objects"]["objectId"].as_str())
                .map(str::to_owned);
            MEDIA_LISTS.with(|lists| {
                let mut lists = lists.borrow_mut();
                lists.retain(|(id, _)| *id != tab);
                if let Some(list) = &list {
                    lists.push((tab, list.clone()));
                }
            });
            let release = crate::json::json!({ "objectGroup": "fermata-query" });
            devtools(core, "Runtime.releaseObjectGroup", release, |_, _| {});
            then(core, list);
        });
    });
}

/// Looks for a page's players as soon as it starts playing, so the first click on its
/// sound controls answers at once. Only needed when what plays is not in the document
/// (players there are reached directly); the walk through memory is skipped otherwise,
/// as on a heavy page it costs seconds of work.
pub fn prime_media(core: &ICoreWebView2, tab: u64) {
    let check = crate::json::json!({
        "expression": "[...document.querySelectorAll('audio,video')].some((media)=>!media.paused)",
        "returnByValue": true,
    });
    devtools(core, "Runtime.evaluate", check, move |core, reply| {
        let in_document = reply
            .as_ref()
            .and_then(|reply| reply["result"]["value"].as_bool())
            .unwrap_or(false);
        if !in_document {
            find_media(core, tab, |_, _| {});
        }
    });
}

/// Forgets a closed tab's players.
pub fn forget_media(tab: u64) {
    MEDIA_LISTS.with(|lists| lists.borrow_mut().retain(|(id, _)| *id != tab));
    PAUSED_MEDIA.with(|map| map.borrow_mut().retain(|(id, _)| *id != tab));
}

/// Pauses whatever plays in a page. What was paused is held for `resume_media`.
pub fn pause_media(core: &ICoreWebView2, tab: u64) {
    const PAUSE: &str = "function(){const paused=[];for(const media of this){try{if(!media.paused){media.pause();paused.push(media)}}catch(e){}}return paused}";
    let paused_some =
        |reply: &crate::json::Value| reply["result"]["description"].as_str() != Some("Array(0)");
    let extra = crate::json::json!({});
    on_media(
        core,
        tab,
        PAUSE,
        extra,
        "fermata-paused",
        paused_some,
        move |reply| {
            if let Some(paused) = reply
                .as_ref()
                .and_then(|reply| reply["result"]["objectId"].as_str())
            {
                PAUSED_MEDIA.with(|map| {
                    let mut map = map.borrow_mut();
                    map.retain(|(id, _)| *id != tab);
                    map.push((tab, paused.to_owned()));
                });
            }
        },
    );
}

/// Changes a page's sound: by `step` (of 1.0), or to `to` if given, on the players that
/// are playing, or all of them if none is. It stops at 10%, so the tab keeps its sound
/// mark (muting silences it); a step of 0 only reads the volume. With `audible`, finding
/// nothing playing means the players are looked for again. `done` gets the new volume
/// in percent.
pub fn change_volume(
    core: &ICoreWebView2,
    tab: u64,
    step: f64,
    to: Option<f64>,
    audible: bool,
    done: impl FnOnce(u32) + 'static,
) {
    change_volume_boxed(core, tab, step, to, audible, Box::new(done));
}

fn change_volume_boxed(
    core: &ICoreWebView2,
    tab: u64,
    step: f64,
    to: Option<f64>,
    audible: bool,
    done: Box<dyn FnOnce(u32)>,
) {
    const VOLUME: &str = "function(step,to,audible){const all=[];for(const media of this){try{media.paused;all.push(media)}catch(e){}}const playing=all.filter((media)=>!media.paused);if(!all.length||(audible&&!playing.length))return null;let volume=null;for(const media of playing.length?playing:all){const next=to===null?Math.max(Math.min(media.volume,0.1),media.volume+step):Math.max(0.1,to);if(next!==media.volume)media.volume=Math.round(Math.min(1,next)*100)/100;if(volume===null)volume=media.volume}return volume}";
    let extra = crate::json::json!({
        "arguments": [{ "value": step }, { "value": to }, { "value": audible }],
        "returnByValue": true,
    });
    let reached = |reply: &crate::json::Value| !reply["result"]["value"].is_null();
    on_media(
        core,
        tab,
        VOLUME,
        extra,
        "fermata-query",
        reached,
        move |reply| {
            if let Some(volume) = reply
                .as_ref()
                .and_then(|reply| reply["result"]["value"].as_f64())
            {
                done((volume * 100.0).round() as u32);
            }
        },
    );
}

/// Plays again what `pause_media` paused in this tab.
pub fn resume_media(core: &ICoreWebView2, tab: u64) {
    const PLAY: &str =
        "function(){for(const media of this){try{media.play().catch(()=>{})}catch(e){}}}";
    let paused = PAUSED_MEDIA.with(|map| {
        let mut map = map.borrow_mut();
        let index = map.iter().position(|(id, _)| *id == tab)?;
        Some(map.remove(index).1)
    });
    let Some(paused) = paused else {
        return;
    };
    let call = crate::json::json!({ "objectId": paused, "functionDeclaration": PLAY });
    devtools(core, "Runtime.callFunctionOn", call, |core, _| {
        let release = crate::json::json!({ "objectGroup": "fermata-paused" });
        devtools(core, "Runtime.releaseObjectGroup", release, |_, _| {});
    });
}

/// The name of the event Fermata asks media.js through: random, new every session.
fn media_event() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        use windows::Win32::Security::Cryptography::{
            BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        };
        let mut bytes = [0u8; 12];
        let _ = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("m{hex}")
    })
}

/// What a page is playing, for the picture-in-picture player.
#[derive(Clone, Default, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    /// The media actions the page handles ("previoustrack", "nexttrack", "seekto").
    pub actions: Vec<String>,
    /// Seconds played, and the length (`None`: a live stream, or not known).
    pub position: Option<f64>,
    pub duration: Option<f64>,
    /// Whether that player is playing.
    pub playing: bool,
}

impl NowPlaying {
    pub fn handles(&self, action: &str) -> bool {
        self.actions.iter().any(|known| known == action)
    }
}

/// Reads what the page plays: its "now playing" details (title and artist, as
/// the page gives them to the system's media controls), the player that plays (or
/// played last) and the actions the page handles. With `look_again`, finding no player
/// means the page's players are looked for again (see `on_media`).
pub fn now_playing(
    core: &ICoreWebView2,
    tab: u64,
    look_again: bool,
    then: impl FnOnce(Option<NowPlaying>) + 'static,
) {
    now_playing_boxed(core, tab, look_again, Box::new(then));
}

fn now_playing_boxed(
    core: &ICoreWebView2,
    tab: u64,
    look_again: bool,
    then: Box<dyn FnOnce(Option<NowPlaying>)>,
) {
    const READ: &str = "function(event){const all=[];for(const media of this){try{media.paused;all.push(media)}catch(e){}}const main=all.find((media)=>!media.paused)||all.filter((media)=>media.currentTime>0).sort((a,b)=>b.currentTime-a.currentTime)[0]||all[0];const ask={};dispatchEvent(new CustomEvent(event,{detail:ask}));const data=navigator.mediaSession&&navigator.mediaSession.metadata;return{title:data?data.title:'',artist:data?data.artist:'',actions:ask.actions||[],playing:!!main&&!main.paused,position:main?main.currentTime:null,duration:main&&isFinite(main.duration)?main.duration:null}}";
    let extra = crate::json::json!({
        "arguments": [{ "value": media_event() }],
        "returnByValue": true,
    });
    let found = if look_again {
        |reply: &crate::json::Value| reply["result"]["value"]["position"].is_number()
    } else {
        |_: &crate::json::Value| true
    };
    on_media(
        core,
        tab,
        READ,
        extra,
        "fermata-query",
        found,
        move |reply| {
            let value = reply.as_ref().map(|reply| &reply["result"]["value"]);
            then(value.filter(|value| value.is_object()).map(|value| {
                let text = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
                NowPlaying {
                    title: text("title"),
                    artist: text("artist"),
                    actions: value["actions"]
                        .as_array()
                        .map(|list| {
                            list.iter()
                                .filter_map(|action| action.as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default(),
                    position: value["position"].as_f64(),
                    duration: value["duration"].as_f64(),
                    playing: value["playing"] == true,
                }
            }));
        },
    );
}

/// Runs one of the page's media actions ("previoustrack", "nexttrack"), as the
/// system's media keys would.
pub fn media_action(core: &ICoreWebView2, action: &str) {
    let call = crate::json::json!({
        "expression": format!(
            "dispatchEvent(new CustomEvent({},{{detail:{{run:{}}}}}))",
            crate::json::Value::from(media_event()).to_string(),
            crate::json::Value::from(action).to_string()
        ),
    });
    devtools(core, "Runtime.evaluate", call, |_, _| {});
}

/// Moves the playing media to `seconds`: through the page's own seeking when it has
/// one (music sites keep their state in step that way), else on the player itself.
pub fn seek_media(core: &ICoreWebView2, tab: u64, seconds: f64) {
    const SEEK: &str = "function(event,time){const ask={run:'seekto',seekTime:time};dispatchEvent(new CustomEvent(event,{detail:ask}));if(ask.done)return true;const all=[];for(const media of this){try{media.paused;all.push(media)}catch(e){}}const main=all.find((media)=>!media.paused)||all.filter((media)=>media.currentTime>0).sort((a,b)=>b.currentTime-a.currentTime)[0]||all[0];if(main)main.currentTime=time;return !!main}";
    let extra = crate::json::json!({
        "arguments": [{ "value": media_event() }, { "value": seconds }],
        "returnByValue": true,
    });
    on_media(core, tab, SEEK, extra, "fermata-query", |_| true, |_| {});
}

/// Plays the page's main player (the one that played last), when the page itself
/// paused it.
pub fn play_media(core: &ICoreWebView2, tab: u64) {
    const PLAY: &str = "function(){const all=[];for(const media of this){try{media.paused;all.push(media)}catch(e){}}const main=all.filter((media)=>media.currentTime>0).sort((a,b)=>b.currentTime-a.currentTime)[0]||all[0];if(main)main.play().catch(()=>{});return !!main}";
    let extra = crate::json::json!({ "returnByValue": true });
    let found = |reply: &crate::json::Value| reply["result"]["value"] == true;
    on_media(core, tab, PLAY, extra, "fermata-query", found, |_| {});
}

/// Where the back-button listener sends a tab whose page before is the empty tab.
const BACK_TO_EMPTY: &str = "about:blank#fermata-empty";

/// Lets the mouse's back and forward buttons go on through the tab's trail once the
/// engine's history has ended (the tab slept and woke since, or Back emptied it; see
/// `browser::history_step`). When the page just loaded has a page before or ahead of it,
/// a listener in a script world of Fermata's own (pages cannot see it) opens that page
/// on a back or forward click, only when the page's own history has nothing there.
fn listen_for_back_button(core: &ICoreWebView2, tab: u64) {
    let (before, next) = state::with(|browser| {
        let tab = browser.tab(tab)?;
        let trail = &tab.trail;
        let before = trail.len().checked_sub(2).map(|index| trail[index].clone());
        Some((before, tab.ahead.last().cloned()))
    })
    .flatten()
    .unwrap_or_default();
    if before.is_none() && next.is_none() {
        return;
    }
    // An empty tab is no page: Fermata is asked through an address it refuses.
    let before = before.map(|before| {
        if before == state::HOME_URL {
            BACK_TO_EMPTY.into()
        } else {
            before
        }
    });
    let script = format!(
        "addEventListener('mouseup',(e)=>{{\
         if(e.button===3&&!navigation.canGoBack&&{b})location.href={b};\
         if(e.button===4&&!navigation.canGoForward&&{f})location.href={f}}},true)",
        b = crate::json::json!(before).to_string(),
        f = crate::json::json!(next).to_string(),
    );
    in_worlds(
        core,
        "fermata-history",
        true,
        None,
        move |core, _, _, context| {
            if let Some(context) = context {
                let listen =
                    crate::json::json!({ "contextId": context, "expression": script.as_str() });
                devtools(core, "Runtime.evaluate", listen, |_, _| {});
            }
        },
    );
}

/// Puts `copy.js` in every page's isolated world (see there). The page domain is on
/// for it, which pages cannot notice; the runtime domain, which they can, stays off.
fn catch_copies(core: &ICoreWebView2) {
    devtools(core, "Page.enable", crate::json::json!({}), |_, _| {});
    for source in [COPY_SCRIPT, TYPED_SCRIPT] {
        let script = crate::json::json!({ "source": source, "worldName": COPY_WORLD });
        devtools(
            core,
            "Page.addScriptToEvaluateOnNewDocument",
            script,
            |_, _| {},
        );
    }
}

/// The frames in a `Page.getFrameTree` reply (those at `frame`'s address, if given).
fn frames_of(reply: Option<&crate::json::Value>, frame: Option<&str>) -> Vec<String> {
    let mut frames = Vec::new();
    let mut trees: Vec<&crate::json::Value> =
        reply.iter().map(|reply| &reply["frameTree"]).collect();
    while let Some(tree) = trees.pop() {
        let at = tree["frame"]["url"].as_str();
        if let (Some(id), true) = (tree["frame"]["id"].as_str(), frame.is_none() || at == frame) {
            frames.push(id.to_owned());
        }
        trees.extend(tree["childFrames"].as_array().into_iter().flatten());
    }
    frames
}

/// What the frames of a page being hidden answered so far: how many have answered, whether any holds typed text, and the main frame's scroll position.
type Answers = (usize, bool, Option<(f64, f64)>);

/// Asks a page being hidden, in Fermata's isolated world of every frame, whether a field
/// the user typed into still holds text (`typed.js`), and where the page is scrolled,
/// and tells the tab. A frame that cannot answer counts as no typed text.
pub fn check_hidden(core: &ICoreWebView2, tab: u64) {
    let address = source(core).map(|url| url.to_string());
    let answers = std::rc::Rc::new(RefCell::new((0, false, None)));
    in_worlds(
        core,
        COPY_WORLD,
        false,
        None,
        move |core, index, count, context| {
            let (answers, address) = (answers.clone(), address.clone());
            let answer = move |typed: bool, scroll: Option<(f64, f64)>| {
                let mut answers: std::cell::RefMut<Answers> = answers.borrow_mut();
                answers.0 += 1;
                answers.1 |= typed;
                answers.2 = answers.2.or(scroll);
                // With no frame, the one call there is (`count` 0) ends it.
                if answers.0 >= count {
                    let scroll = answers
                        .2
                        .filter(|(x, y)| *x > 0.0 || *y > 0.0)
                        .zip(address)
                        .map(|((x, y), address)| (address, x, y));
                    browser::hidden(tab, answers.1, scroll);
                }
            };
            let Some(context) = context else {
                return answer(false, None);
            };
            let ask = crate::json::json!({
                "contextId": context,
                "expression": "[typeof fermataHasTyped=='function'&&fermataHasTyped(),scrollX,scrollY]",
                "returnByValue": true,
                // Asking is not the user acting on the page.
                "userGesture": false,
            });
            devtools(core, "Runtime.evaluate", ask, move |_, reply| {
                let value = reply.as_ref().map(|reply| &reply["result"]["value"]);
                let typed = value.and_then(|value| value[0].as_bool()).unwrap_or(false);
                let scroll = value
                    .filter(|_| index == 0)
                    .and_then(|value| Some((value[1].as_f64()?, value[2].as_f64()?)));
                answer(typed, scroll);
            });
        },
    );
}

/// Scrolls a page woken from sleep back to where it was. The page may still be adding
/// content, so this is tried again for three seconds, until the page is there or the
/// user scrolls, clicks or presses a key. It runs in Fermata's isolated world, out of
/// the page's sight.
pub fn restore_scroll(core: &ICoreWebView2, x: f64, y: f64) {
    // Whole pixels: formatting fractions would add kilobytes to the exe.
    let (x, y) = (x.round() as i64, y.round() as i64);
    let expression = format!(
        "(()=>{{const x={x},y={y},S=['wheel','keydown','pointerdown','touchstart'];let n=0,t;\
         const stop=()=>{{clearInterval(t);for(const e of S)removeEventListener(e,stop,true)}};\
         for(const e of S)addEventListener(e,stop,true);scrollTo(x,y);\
         t=setInterval(()=>{{if(++n>=12||(Math.abs(scrollY-y)<2&&Math.abs(scrollX-x)<2))stop();\
         else scrollTo(x,y)}},250)}})()"
    );
    run_unmarked(core, expression);
}

/// Sets the page's video or audio to `at` seconds once it has loaded that far (pages
/// make their players late, and may set them back to the start), paused if it was, for
/// up to 20 seconds or until the user clicks or types.
pub fn return_media_to(core: &ICoreWebView2, at: f64, paused: bool) {
    // Whole seconds, for the same reason as in `restore_scroll`.
    let at = at.floor() as i64;
    let expression = format!(
        "(()=>{{const at={at},P={paused},S=['keydown','pointerdown'];let n=0,set=0,ok=0,t;\
         const stop=()=>{{clearInterval(t);for(const e of S)removeEventListener(e,stop,true)}};\
         for(const e of S)addEventListener(e,stop,true);\
         t=setInterval(()=>{{if(++n>80)return stop();\
         const m=[...document.querySelectorAll('video,audio')].find(m=>m.duration>at);if(!m)return;\
         if(m.currentTime<at-3||(P&&!m.paused)){{ok=0;if(set++>=5)return stop();\
         if(m.currentTime<at-3)m.currentTime=at;if(P)m.pause()}}\
         else if(++ok>=8)stop()}},250)}})()"
    );
    run_unmarked(core, expression);
}

/// Runs `expression` in the page's main frame, in a world of Fermata's own (the page
/// does not see it).
fn run_unmarked(core: &ICoreWebView2, expression: String) {
    in_worlds(core, COPY_WORLD, true, None, move |core, _, _, context| {
        if let Some(context) = context {
            let run = crate::json::json!({
                "contextId": context,
                "expression": expression.as_str(),
                "userGesture": false,
            });
            devtools(core, "Runtime.evaluate", run, |_, _| {});
        }
    });
}

/// Takes the copy `copy.js` kept, and the world's clearing of it.
const TAKE_COPY: &str =
    "(()=>{const c=typeof fermataCopy=='string'?fermataCopy:null;fermataCopy=null;return c})()";
/// Copies the selection as the menu's "Copy" would, for `copy.js` to keep, then takes it.
const COPY_NOW: &str = "(()=>{fermataArmed=Date.now();document.execCommand('copy');\
     const c=fermataCopy;fermataCopy=null;return c})()";
/// After a copy key, when to look for the copy (`copy.js` keeps it for a second).
const COLLECT_AFTER_MS: [u32; 4] = [30, 120, 350, 800];

thread_local! {
    /// The view a copy key was pressed in, and how many times its copy was looked for.
    static COLLECTING: RefCell<Option<(ICoreWebView2, usize)>> = const { RefCell::new(None) };
}

/// A copy key was pressed in a page: its copy is collected in a moment.
fn copy_key_pressed(core: &ICoreWebView2) {
    COLLECTING.set(Some((core.clone(), 0)));
    window::set_timer(window::COPY_TIMER, COLLECT_AFTER_MS[0]);
}

/// Looks for the copy after a copy key, again a little later until it is found.
pub fn collect_copy() {
    window::kill_timer(window::COPY_TIMER);
    let Some((core, attempt)) = COLLECTING.take() else {
        return;
    };
    take_copy(&core, None, TAKE_COPY);
    if let Some(wait) = COLLECT_AFTER_MS.get(attempt + 1) {
        COLLECTING.set(Some((core, attempt + 1)));
        window::set_timer(window::COPY_TIMER, *wait);
    }
}

/// Runs `expression` in the `copy.js` world of the page's frames (those at `frame`'s
/// address, if given), and writes the copy it returns to the clipboard.
fn take_copy(core: &ICoreWebView2, frame: Option<String>, expression: &'static str) {
    in_worlds(
        core,
        COPY_WORLD,
        false,
        frame,
        move |core, _, _, context| {
            let Some(context) = context else {
                return;
            };
            let take = crate::json::json!({
                "contextId": context,
                "expression": expression,
                "returnByValue": true,
            });
            devtools(core, "Runtime.evaluate", take, |_, reply| {
                let copied = reply
                    .as_ref()
                    .and_then(|reply| reply["result"]["value"].as_str())
                    .and_then(crate::json::parse);
                if let Some(copied) = copied {
                    COLLECTING.set(None);
                    window::kill_timer(window::COPY_TIMER);
                    crate::clipboard::write_copy(
                        copied["text"].as_str().unwrap_or_default(),
                        copied["html"].as_str().unwrap_or_default(),
                    );
                }
            });
        },
    );
}

/// Runs `then` in the script world `world` (one of Fermata's own, out of the page's
/// sight) of the page's main frame (with `main_only`), or of each of its frames at the
/// address `at` (all of them if `None`; the main frame first). `then` gets the frame's
/// place among those, how many there are, and the world's context (`None`: the frame
/// gave none). With no frame, it is called once, with a count of 0.
fn in_worlds(
    core: &ICoreWebView2,
    world: &'static str,
    main_only: bool,
    at: Option<String>,
    then: impl Fn(&ICoreWebView2, usize, usize, Option<i64>) + 'static,
) {
    in_worlds_boxed(core, world, main_only, at, std::rc::Rc::new(then));
}

type InWorld = std::rc::Rc<dyn Fn(&ICoreWebView2, usize, usize, Option<i64>)>;

fn in_worlds_boxed(
    core: &ICoreWebView2,
    world: &'static str,
    main_only: bool,
    at: Option<String>,
    then: InWorld,
) {
    devtools(
        core,
        "Page.getFrameTree",
        crate::json::json!({}),
        move |core, reply| {
            let mut frames = frames_of(reply.as_ref(), at.as_deref());
            if main_only {
                frames.truncate(1);
            }
            if frames.is_empty() {
                return then(core, 0, 0, None);
            }
            let count = frames.len();
            for (index, frame) in frames.into_iter().enumerate() {
                let then = then.clone();
                let params = crate::json::json!({ "frameId": frame, "worldName": world });
                devtools(
                    core,
                    "Page.createIsolatedWorld",
                    params,
                    move |core, reply| {
                        let context = reply
                            .as_ref()
                            .and_then(|reply| reply["executionContextId"].as_i64());
                        then(core, index, count, context);
                    },
                );
            }
        },
    );
}

/// The menu's "Copy", "Copy link address", "Copy image address" and "Copy image"
/// become Fermata's own items, which write to the clipboard marked to stay out of Windows'
/// clipboard history and cloud sync (see `clipboard`). "Copy image" only when the image
/// can be read from what the page loaded and decoded; otherwise the engine's item
/// stays, and Fermata takes its copy over. An image on the web also gets "Open image in
/// new tab" (the engine has none), which opens it as a link to a new tab would.
fn own_copy_items(
    core: &ICoreWebView2,
    tab: u64,
    args: &ICoreWebView2ContextMenuRequestedEventArgs,
) {
    let Ok(items) = (unsafe { args.MenuItems() }) else {
        return;
    };
    let target = unsafe { args.ContextMenuTarget() }.ok();
    let uri = |read: &dyn Fn(
        &ICoreWebView2ContextMenuTarget,
        *mut PWSTR,
    ) -> windows::core::Result<()>| {
        target
            .as_ref()
            .and_then(|target| read_text(|raw| read(target, raw)))
            .unwrap_or_default()
    };
    let link = uri(&|target, raw| unsafe { target.LinkUri(raw) });
    let source = uri(&|target, raw| unsafe { target.SourceUri(raw) });
    let frame = uri(&|target, raw| unsafe { target.FrameUri(raw) });
    let mut count = 0;
    let _ = unsafe { items.Count(&mut count) };
    let mut image = None;
    let mut first_image_item = None;
    for index in 0..count {
        let Ok(item) = (unsafe { items.GetValueAtIndex(index) }) else {
            continue;
        };
        let name = read_text(|raw| unsafe { item.Name(raw) }).unwrap_or_default();
        if name.contains("Image") {
            first_image_item.get_or_insert(index);
        }
        if name == "copy" {
            let (core, frame) = (core.clone(), frame.clone());
            replace_item(&items, index, &item, move || {
                take_copy(&core, Some(frame.clone()), COPY_NOW);
            });
            continue;
        }
        let address = match name.as_str() {
            "copyLinkLocation" => &link,
            "copyImageLocation" | "copyVideoLocation" | "copyAudioLocation" => &source,
            "copyImage" => {
                image = Some(index);
                continue;
            }
            _ => continue,
        };
        if address.is_empty() {
            continue;
        }
        let text = address.clone();
        replace_item(&items, index, &item, move || crate::clipboard::copy(&text));
    }
    let web_image = Url::parse(&source)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"));
    if let (Some(at), Some(url)) = (first_image_item, web_image) {
        let item = own_item("Open image in new tab", move || {
            browser::queue_sleeping_tab(url.clone(), Some(tab), true);
        });
        if item.is_some_and(|item| unsafe { items.InsertValueAtIndex(at, &item) }.is_ok()) {
            image = image.map(|index| if index >= at { index + 1 } else { index });
        }
    }
    let (Some(index), false) = (image, source.is_empty()) else {
        return;
    };
    // The image is read before the menu shows, so the item can stay the engine's when
    // it cannot be.
    let Ok(deferral) = (unsafe { args.GetDeferral() }) else {
        return;
    };
    devtools(
        core,
        "Page.getFrameTree",
        crate::json::json!({}),
        move |core, reply| {
            let mut trees: Vec<&crate::json::Value> =
                reply.iter().map(|reply| &reply["frameTree"]).collect();
            let main = trees.first().and_then(|tree| tree["frame"]["id"].as_str());
            let mut found = main.map(str::to_owned);
            while let Some(tree) = trees.pop() {
                if tree["frame"]["url"].as_str() == Some(frame.as_str()) {
                    found = tree["frame"]["id"].as_str().map(str::to_owned);
                    break;
                }
                trees.extend(tree["childFrames"].as_array().into_iter().flatten());
            }
            let Some(frame) = found else {
                let _ = unsafe { deferral.Complete() };
                return;
            };
            let read = crate::json::json!({ "frameId": frame, "url": source });
            devtools(core, "Page.getResourceContent", read, move |_, reply| {
                let image = reply.and_then(|reply| {
                    let content = reply["content"].as_str()?;
                    if reply["base64Encoded"].as_bool()? {
                        crate::clipboard::from_base64(content)
                    } else {
                        Some(content.as_bytes().to_vec())
                    }
                });
                // Only its size is read now (from its header): it is decoded if "Copy
                // image" is chosen, so opening the menu on an image costs nothing.
                let size = image.as_deref().and_then(crate::clipboard::image_size);
                if let (Some((width, height)), Some(image), Ok(item)) =
                    (size, image, unsafe { items.GetValueAtIndex(index) })
                {
                    replace_item(&items, index, &item, move || {
                        crate::clipboard::copy_image(&image, width, height)
                    });
                }
                let _ = unsafe { deferral.Complete() };
            });
        },
    );
}

/// Puts a command of Fermata's in the menu in place of `item`, with the same label.
fn replace_item(
    items: &ICoreWebView2ContextMenuItemCollection,
    index: u32,
    item: &ICoreWebView2ContextMenuItem,
    chosen: impl Fn() + 'static,
) {
    replace_item_boxed(items, index, item, Box::new(chosen));
}

fn replace_item_boxed(
    items: &ICoreWebView2ContextMenuItemCollection,
    index: u32,
    item: &ICoreWebView2ContextMenuItem,
    chosen: Box<dyn Fn()>,
) {
    let label = read_text(|raw| unsafe { item.Label(raw) }).unwrap_or_default();
    if let Some(own) = own_item_boxed(&label, chosen) {
        unsafe {
            let _ = items.RemoveValueAtIndex(index);
            let _ = items.InsertValueAtIndex(index, &own);
        }
    }
}

/// A menu item of Fermata's: `chosen` runs when it is picked.
fn own_item(label: &str, chosen: impl Fn() + 'static) -> Option<ICoreWebView2ContextMenuItem> {
    own_item_boxed(label, Box::new(chosen))
}

fn own_item_boxed(label: &str, chosen: Box<dyn Fn()>) -> Option<ICoreWebView2ContextMenuItem> {
    let environment = crate::engine::running()?
        .cast::<ICoreWebView2Environment9>()
        .ok()?;
    unsafe {
        let own = environment
            .CreateContextMenuItem(
                &HSTRING::from(label),
                None,
                COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
            )
            .ok()?;
        let mut token = 0;
        let selected = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
            chosen();
            Ok(())
        }));
        own.add_CustomItemSelected(&selected, &mut token).ok()?;
        Some(own)
    }
}

/// Replaces each submenu holding a single item with that item.
fn lift_lone_items(items: &ICoreWebView2ContextMenuItemCollection) -> windows::core::Result<()> {
    let mut count = 0;
    unsafe { items.Count(&mut count)? };
    for index in 0..count {
        let item = unsafe { items.GetValueAtIndex(index)? };
        let mut kind = COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND::default();
        unsafe { item.Kind(&mut kind)? };
        if kind != COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SUBMENU {
            continue;
        }
        let children = unsafe { item.Children()? };
        let mut inside = 0;
        unsafe { children.Count(&mut inside)? };
        if inside == 1 {
            let only = unsafe { children.GetValueAtIndex(0)? };
            unsafe {
                items.RemoveValueAtIndex(index)?;
                items.InsertValueAtIndex(index, &only)?;
            }
        }
    }
    Ok(())
}

/// Calls an engine protocol method, then `then` with the reply (`None` on failure).
pub fn devtools(
    core: &ICoreWebView2,
    method: &str,
    params: crate::json::Value,
    then: impl FnOnce(&ICoreWebView2, Option<crate::json::Value>) + 'static,
) {
    // One copy of the call below serves every caller (it would be compiled again for
    // each one's `then`).
    call_devtools(core, method, params, Box::new(then));
}

type DevtoolsReply = Box<dyn FnOnce(&ICoreWebView2, Option<crate::json::Value>)>;

fn call_devtools(
    core: &ICoreWebView2,
    method: &str,
    mut params: crate::json::Value,
    then: DevtoolsReply,
) {
    // Fermata's own media controls act for the user: pages may only start sound after a
    // user action, and a click on the tab's dot is one (`run_script` says otherwise).
    if method.starts_with("Runtime.") && params.is_object() && params.get("userGesture").is_none() {
        params["userGesture"] = true.into();
    }
    let next = core.clone();
    // Shared with the call below: if the call fails at once, the engine never answers,
    // and `then` is told there is no reply so nothing waits on it.
    let then = Rc::new(Cell::new(Some(then)));
    let waiting = then.clone();
    let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, json| {
        let reply = result.ok().and_then(|()| crate::json::parse(&json));
        if let Some(then) = waiting.take() {
            then(&next, reply);
        }
        Ok(())
    }));
    let called = unsafe {
        core.CallDevToolsProtocolMethod(
            &HSTRING::from(method),
            &HSTRING::from(params.to_string()),
            &done,
        )
    };
    if called.is_err() {
        if let Some(then) = then.take() {
            then(core, None);
        }
    }
}

thread_local! {
    /// What was paused from each tab's sound mark: the tab and the engine's handle on
    /// the paused players.
    static PAUSED_MEDIA: RefCell<Vec<(u64, String)>> = const { RefCell::new(Vec::new()) };
    /// Each tab's media players, as last found: the engine's handle on them.
    static MEDIA_LISTS: RefCell<Vec<(u64, String)>> = const { RefCell::new(Vec::new()) };
}

/// Deletes the cookies of every site that is not open in a tab (awake or asleep):
/// sites whose last tab closed, and sites a page only passed through, such as a
/// tracker that redirects to the real page to set its own cookie on the way. Runs
/// through a live page, or else through the next page that opens.
pub fn forget_unopened_sites(core: Option<&ICoreWebView2>) {
    match core {
        Some(core) => sweep(core),
        None => SWEEP_PENDING.with(|pending| pending.set(true)),
    }
}

fn sweep_if_pending(core: &ICoreWebView2) {
    if SWEEP_PENDING.with(|pending| pending.replace(false)) {
        sweep(core);
    }
}

fn sweep(core: &ICoreWebView2) {
    clear_unopened_storage(core);
    let result = (|| -> windows::core::Result<()> {
        unsafe {
            let manager = core.cast::<ICoreWebView2_2>()?.CookieManager()?;
            let deleter = manager.clone();
            manager.GetCookies(
                &HSTRING::new(),
                &GetCookiesCompletedHandler::create(Box::new(move |result, list| {
                    let Some(list) = list.filter(|_| result.is_ok()) else {
                        return Ok(());
                    };
                    // Read when the list arrives, so a page opened meanwhile counts.
                    let open = open_sites();
                    let mut count = 0;
                    list.Count(&mut count)?;
                    for index in 0..count {
                        let cookie = list.GetValueAtIndex(index)?;
                        let domain = read_text(|raw| cookie.Domain(raw)).unwrap_or_default();
                        let host = domain.trim_start_matches('.');
                        let site = Url::parse(&format!("https://{host}/"))
                            .map(|url| crate::site::site_of(&url))
                            .unwrap_or_default();
                        if !site.is_empty() && !open.contains(&site) && !crate::keep::is_kept(&site)
                        {
                            let _ = deleter.DeleteCookie(&cookie);
                        }
                    }
                    Ok(())
                })),
            )
        }
    })();
    // Fermata has no console to report a failure on (and the code to print one would
    // cost kilobytes); what failed is simply left out.
    let _ = result;
}

/// What sites are told the browser is. WebView2 adds its own brand ("Microsoft Edge
/// WebView2") to the client hints that every request and `navigator.userAgentData`
/// carry, which marks Fermata as an app embedding WebView2: a far smaller crowd than
/// Edge. The real brand list is repeated without that brand, so pages and their frames
/// see plain Edge; nothing else about the browser changes. The list can only be read
/// on a secure page, so it is read on the first HTTPS page and kept in `brands.json`
/// (version numbers only) for the next sessions, until WebView2 updates.
enum Brands {
    /// `brands.json` not looked at yet.
    Unchecked,
    /// To be read on the next HTTPS page.
    Unread,
    Reading,
    /// `Emulation.setUserAgentOverride` parameters.
    Read(Rc<str>),
}

thread_local! {
    static BRANDS: RefCell<Brands> = const { RefCell::new(Brands::Unchecked) };
}

const BRANDS_FILE: &str = "brands.json";
const BRANDS_PROBE: &str = r#"{"expression":"navigator.userAgentData.getHighEntropyValues(['architecture','bitness','fullVersionList','model','platformVersion','wow64']).then(v=>JSON.stringify({...v,userAgent:navigator.userAgent}))","awaitPromise":true,"returnByValue":true}"#;

/// The override that repeats the browser's real client hints minus WebView2's brand.
fn edge_override(probe: &str) -> Option<String> {
    let outer: crate::json::Value = crate::json::parse(probe)?;
    let real: crate::json::Value = crate::json::parse(outer["result"]["value"].as_str()?)?;
    let edge = |list: &crate::json::Value| -> Option<Vec<crate::json::Value>> {
        Some(
            list.as_array()?
                .iter()
                .filter(|brand| !brand["brand"].as_str().unwrap_or("").contains("WebView2"))
                .cloned()
                .collect(),
        )
    };
    let metadata = crate::json::json!({
        "brands": edge(&real["brands"])?,
        "fullVersionList": edge(&real["fullVersionList"])?,
        "platform": real["platform"].as_str()?,
        "platformVersion": real["platformVersion"].as_str()?,
        "architecture": real["architecture"].as_str()?,
        "model": real["model"].as_str()?,
        "mobile": real["mobile"].as_bool()?,
        "bitness": real["bitness"].as_str()?,
        "wow64": real["wow64"].as_bool()?,
    });
    let user_agent = real["userAgent"].as_str()?;
    Some(crate::json::json!({ "userAgent": user_agent, "userAgentMetadata": metadata }).to_string())
}

fn webview2_version(core: &ICoreWebView2) -> Option<String> {
    let environment = unsafe { core.cast::<ICoreWebView2_2>().ok()?.Environment().ok()? };
    read_text(|raw| unsafe { environment.BrowserVersionString(raw) })
}

/// The saved override, if it was read with this WebView2 version.
fn saved_brands(core: &ICoreWebView2) -> Option<Rc<str>> {
    let path = state::config_path(BRANDS_FILE);
    let saved: crate::json::Value = crate::json::parse(fs::read(path).ok()?)?;
    let params = saved["override"].as_str()?;
    (saved["version"].as_str()? == webview2_version(core)? && crate::json::parse(params).is_some())
        .then(|| params.into())
}

/// Tells sites a view is plain Edge, once the brand list is known (see `Brands`).
fn as_edge(core: &ICoreWebView2) {
    let params = BRANDS.with(|brands| {
        let mut brands = brands.borrow_mut();
        if matches!(*brands, Brands::Unchecked) {
            *brands = saved_brands(core).map_or(Brands::Unread, Brands::Read);
        }
        match &*brands {
            Brands::Read(params) => Some(params.clone()),
            _ => None,
        }
    });
    if let Some(params) = params {
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        unsafe {
            let _ = core.CallDevToolsProtocolMethod(
                &HSTRING::from("Emulation.setUserAgentOverride"),
                &HSTRING::from(&*params),
                &done,
            );
        }
    }
}

/// With "Resist fingerprinting" on, a view tells pages the time zone is UTC and the PC
/// has 4 processor cores, as many PCs do, instead of the real values. Set in the
/// engine, so pages cannot detect a script doing it. Frames from other sites run in
/// their own process: the engine holds each one back until it has the same values.
fn fingerprint(core: &ICoreWebView2) {
    let on = state::with(|browser| browser.config.privacy.resist_fingerprinting).unwrap_or(false);
    if !on {
        return;
    }
    for (method, params) in FINGERPRINT {
        devtools(
            core,
            method,
            crate::json::parse(params).unwrap_or_default(),
            |_, _| {},
        );
    }
    let Ok(core11) = core.cast::<ICoreWebView2_11>() else {
        return;
    };
    let attached = unsafe { core.GetDevToolsProtocolEventReceiver(w!("Target.attachedToTarget")) };
    let Ok(attached) = attached else {
        return;
    };
    let mut token = 0;
    let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let json = read_text(|raw| unsafe { args.ParameterObjectAsJson(raw) }).unwrap_or_default();
        let event: crate::json::Value = crate::json::parse(&json).unwrap_or_default();
        let session = event["sessionId"].as_str().unwrap_or_default();
        if session.is_empty() {
            return Ok(());
        }
        let session = HSTRING::from(session);
        let mut calls: Vec<(&str, &str)> = Vec::new();
        if matches!(
            event["targetInfo"]["type"].as_str(),
            Some("iframe" | "worker")
        ) {
            calls.extend(FINGERPRINT);
            // Frames inside it are held back the same way.
            calls.push(("Target.setAutoAttach", AUTO_ATTACH));
        }
        calls.push(("Runtime.runIfWaitingForDebugger", "{}"));
        for (method, params) in calls {
            let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
            unsafe {
                let _ = core11.CallDevToolsProtocolMethodForSession(
                    &session,
                    &HSTRING::from(method),
                    &HSTRING::from(params),
                    &done,
                );
            }
        }
        Ok(())
    }));
    unsafe {
        let _ = attached.add_DevToolsProtocolEventReceived(&handler, &mut token);
    }
    devtools(
        core,
        "Target.setAutoAttach",
        crate::json::parse(AUTO_ATTACH).unwrap_or_default(),
        |_, _| {},
    );
}

/// What "Resist fingerprinting" sets in each page and frame.
const FINGERPRINT: [(&str, &str); 2] = [
    ("Emulation.setTimezoneOverride", r#"{"timezoneId":"UTC"}"#),
    (
        "Emulation.setHardwareConcurrencyOverride",
        r#"{"hardwareConcurrency":4}"#,
    ),
];
/// New frames and workers wait, paused, until Fermata has set them up.
const AUTO_ATTACH: &str = r#"{"autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true}"#;

/// Reads the brand list on a loaded HTTPS page if it is not known yet, then applies it
/// to every live tab and saves it.
/// On a page of this PC or the home network, while the self-hosted engine's address is
/// still to be found: SearXNG says what it is in its pages (`<meta name="generator"
/// content="searxng/…">`), and that page's address becomes the self-hosted one.
fn detect_searxng(core: &ICoreWebView2) {
    let Some(url) = source(core) else {
        return;
    };
    let local = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some_and(browser::is_local_host);
    if !local || !browser::self_hosted_unknown() {
        return;
    }
    let page = url.to_string();
    // Through the DevTools protocol, like `run_script`: not as a user action.
    let check = crate::json::json!({
        "expression": "document.querySelector('meta[name=generator]')?.content",
        "returnByValue": true,
        "userGesture": false,
    });
    devtools(core, "Runtime.evaluate", check, move |_, reply| {
        let generator = reply
            .as_ref()
            .and_then(|reply| reply["result"]["value"].as_str())
            .unwrap_or_default();
        if generator.starts_with("searxng/") {
            browser::searxng_found(&page);
        }
    });
}

fn read_brands(core: &ICoreWebView2) {
    if source(core).is_none_or(|url| url.scheme() != "https") {
        return;
    }
    let unread = BRANDS.with(|brands| {
        let mut brands = brands.borrow_mut();
        let unread = matches!(*brands, Brands::Unread);
        if unread {
            *brands = Brands::Reading;
        }
        unread
    });
    if !unread {
        return;
    }
    let version = webview2_version(core);
    let done =
        CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, probe| {
            let params = result.ok().and_then(|()| edge_override(&probe));
            let Some(params) = params else {
                BRANDS.with(|brands| *brands.borrow_mut() = Brands::Unread);
                return Ok(());
            };
            if let Some((dir, version)) =
                state::with(|browser| browser.config_dir.clone()).zip(version)
            {
                let saved = crate::json::json!({ "version": version, "override": params });
                let _ = fs::write(dir.join(BRANDS_FILE), saved.to_string());
            }
            BRANDS.with(|brands| *brands.borrow_mut() = Brands::Read(params.into()));
            let views = state::with(|browser| {
                browser
                    .tabs
                    .iter()
                    .filter_map(state::Tab::live_view)
                    .collect::<Vec<_>>()
            });
            for view in views.unwrap_or_default() {
                as_edge(&view.core);
            }
            Ok(())
        }));
    let started = unsafe {
        core.CallDevToolsProtocolMethod(
            &HSTRING::from("Runtime.evaluate"),
            &HSTRING::from(BRANDS_PROBE),
            &done,
        )
    };
    if started.is_err() {
        BRANDS.with(|brands| *brands.borrow_mut() = Brands::Unread);
    }
}

/// Sites are told the theme's light or dark (`prefers-color-scheme`), like the toolbar:
/// the one chosen, or Windows' setting for apps, followed when it changes. Only sites
/// with their own light and dark designs change; others look as their authors made
/// them.
pub fn set_color_scheme(core: &ICoreWebView2) {
    use crate::customization::Theme;
    let scheme = match state::with(|browser| browser.config.theme).unwrap_or_default() {
        Theme::Windows => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
        Theme::Light => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
        Theme::Dark => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
    };
    unsafe {
        if let Ok(profile) = core
            .cast::<ICoreWebView2_13>()
            .and_then(|core| core.Profile())
        {
            let _ = profile.SetPreferredColorScheme(scheme);
        }
    }
}

/// A download waiting for the user's answer.
struct Asking {
    tab: u64,
    args: ICoreWebView2DownloadStartingEventArgs,
    deferral: ICoreWebView2Deferral,
    name: String,
    from: String,
    /// The file's address, to recognise the engine resuming it (see `ACCEPTED`).
    uri: String,
    size: i64,
    runnable: bool,
}

/// How often, and for how long after its last try, an accepted download may start
/// again without asking: the engine retries one that broke off up to five times, each
/// as a new download from the start (tested: without this, a download cut off midway
/// asked a second time).
const RESUMES: u8 = 5;
const RESUME_WITHIN: std::time::Duration = std::time::Duration::from_secs(60);

thread_local! {
    /// Downloads the user accepted: address, last try, tries since.
    static ACCEPTED: RefCell<Vec<(String, std::time::Instant, u8)>> =
        const { RefCell::new(Vec::new()) };
    /// A download question is open (its dialog runs the message loop, so the timer can
    /// fire again inside it).
    static ASKING_NOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ASKING: RefCell<Vec<Asking>> = const { RefCell::new(Vec::new()) };
    static SAVING: RefCell<Vec<Saving>> = const { RefCell::new(Vec::new()) };
    /// Views of closed tabs whose downloads still save, by tab.
    static KEPT_FOR_DOWNLOADS: RefCell<Vec<(u64, View)>> = const { RefCell::new(Vec::new()) };
}

/// Keeps the view of a closed tab, hidden, while its downloads save: the engine stops
/// reporting a download once the view that started it closes.
pub fn keep_for_downloads(tab: u64, view: View) {
    unsafe {
        let _ = view.controller.SetIsVisible(false);
    }
    KEPT_FOR_DOWNLOADS.with(|kept| kept.borrow_mut().push((tab, view)));
}

/// A download saving now.
struct Saving {
    tab: u64,
    /// Where it goes once complete; `part` while it saves.
    path: String,
    part: String,
    name: String,
    operation: ICoreWebView2DownloadOperation,
}

/// How many downloads are saving now.
pub fn downloads_saving() -> usize {
    SAVING.with(|saving| saving.borrow().len())
}

/// Stops the download saving to `path`; the engine deletes what it saved so far.
pub fn cancel_download(path: &str) {
    let operation = SAVING.with(|saving| {
        saving
            .borrow()
            .iter()
            .find(|saving| saving.path == path)
            .map(|saving| saving.operation.clone())
    });
    if let Some(operation) = operation {
        unsafe {
            let _ = operation.Cancel();
        }
    }
}

/// Asks before closing while downloads are saving, as closing cancels them.
pub fn may_close() -> bool {
    let count = downloads_saving();
    if count == 0 {
        return true;
    }
    let text = if count == 1 {
        "A download is still saving. Close Fermata and cancel it?".to_owned()
    } else {
        format!("{count} downloads are still saving. Close Fermata and cancel them?")
    };
    let answer = unsafe {
        MessageBoxW(
            Some(crate::window::hwnd()),
            &HSTRING::from(text),
            w!("Fermata"),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    };
    answer == IDYES
}

/// Why a download stopped, in a few words; empty for a cancel.
fn interrupt_reason(operation: &ICoreWebView2DownloadOperation) -> &'static str {
    let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE;
    unsafe {
        let _ = operation.InterruptReason(&mut reason);
    }
    match reason {
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_SHUTDOWN => "",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_NO_SPACE => "disk full",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_ACCESS_DENIED => "no access to the folder",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_NAME_TOO_LONG => "file name too long",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_TOO_LARGE => "file too large",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_MALICIOUS
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_SECURITY_CHECK_FAILED => {
            "blocked by a virus scan"
        }
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_BLOCKED_BY_POLICY => "blocked by policy",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_FAILED
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_DISCONNECTED => "connection lost",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_TIMEOUT => "connection timed out",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_SERVER_DOWN => "server unreachable",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_UNAUTHORIZED
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_FORBIDDEN => "refused by the site",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_CERTIFICATE_PROBLEM => "certificate problem",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_FAILED
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_BAD_CONTENT
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_UNEXPECTED_RESPONSE
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_CONTENT_LENGTH_MISMATCH
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_NO_RANGE
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_CROSS_ORIGIN_REDIRECT => "server error",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_DOWNLOAD_PROCESS_CRASHED => "engine crashed",
        _ => "error",
    }
}

/// Files that run code when opened: programs, scripts, installers, shortcuts and disk
/// images (which can hold programs).
const RUNNABLE: &str = concat!(
    "appinstaller\n",
    "application\n",
    "appref-ms\n",
    "appx\n",
    "appxbundle\n",
    "bat\n",
    "cmd\n",
    "com\n",
    "cpl\n",
    "exe\n",
    "hta\n",
    "img\n",
    "iso\n",
    "jar\n",
    "js\n",
    "jse\n",
    "lnk\n",
    "msi\n",
    "msix\n",
    "msixbundle\n",
    "msp\n",
    "pif\n",
    "ps1\n",
    "psm1\n",
    "reg\n",
    "scr\n",
    "url\n",
    "vbe\n",
    "vbs\n",
    "vhd\n",
    "vhdx\n",
    "wsf\n",
    "wsh\n",
);

fn is_runnable(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            RUNNABLE
                .lines()
                .any(|runnable| runnable.eq_ignore_ascii_case(extension))
        })
}

/// Gives a finished download its name: `path`, or `name (2).ext` and so on if a file
/// took that name meanwhile. Returns the path it has.
fn finish_part(part: &str, path: &str) -> Option<String> {
    let wanted = Path::new(path);
    let stem = wanted.file_stem()?.to_string_lossy().into_owned();
    let extension = wanted
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    let folder = wanted.parent()?;
    (1..100).find_map(|number| {
        let target = if number == 1 {
            wanted.to_path_buf()
        } else {
            folder.join(format!("{stem} ({number}){extension}"))
        };
        // Never over an existing file.
        if target.exists() {
            return None;
        }
        fs::rename(part, &target)
            .ok()
            .map(|()| target.to_string_lossy().into_owned())
    })
}

fn download_file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into())
}

fn download_name(args: &ICoreWebView2DownloadStartingEventArgs) -> String {
    let path = read_text(|raw| unsafe { args.ResultFilePath(raw) }).unwrap_or_default();
    Path::new(&path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into())
}

pub fn size_text(bytes: i64) -> Option<String> {
    let bytes = u64::try_from(bytes).ok().filter(|bytes| *bytes > 0)?;
    let units = [("GB", 1u64 << 30), ("MB", 1 << 20), ("KB", 1 << 10)];
    Some(match units.iter().find(|(_, size)| bytes >= *size) {
        // Whole numbers only: formatting floats would add about 10 KB to the exe.
        Some((unit, size)) => {
            let tenths = (u128::from(bytes) * 10 + u128::from(*size) / 2) / u128::from(*size);
            format!("{}.{} {unit}", tenths / 10, tenths % 10)
        }
        None => format!("{bytes} bytes"),
    })
}

/// Whether a download is the engine resuming one the user accepted (counted).
fn resumes_accepted(uri: &str) -> bool {
    !uri.is_empty()
        && ACCEPTED.with(|accepted| {
            let mut accepted = accepted.borrow_mut();
            let Some(entry) = accepted.iter_mut().find(|(address, at, tries)| {
                address == uri && at.elapsed() < RESUME_WITHIN && *tries < RESUMES
            }) else {
                return false;
            };
            entry.1 = std::time::Instant::now();
            entry.2 += 1;
            true
        })
}

/// Asks about the waiting downloads, one at a time; ones arriving meanwhile wait for
/// the open question.
pub fn ask_downloads() {
    crate::window::kill_timer(crate::window::DOWNLOAD_TIMER);
    if ASKING_NOW.replace(true) {
        return;
    }
    loop {
        let waiting = ASKING.with(|asking| std::mem::take(&mut *asking.borrow_mut()));
        if waiting.is_empty() {
            break;
        }
        ask_each(waiting);
    }
    ASKING_NOW.set(false);
}

fn ask_each(waiting: Vec<Asking>) {
    for download in waiting {
        if resumes_accepted(&download.uri) {
            let _ = start_download(download.tab, &download.args);
            unsafe {
                let _ = download.deferral.Complete();
            }
            continue;
        }
        let mut text = format!("Save \u{201c}{}\u{201d}", download.name);
        if !download.from.is_empty() {
            text.push_str(&format!(" from {}", download.from));
        }
        text.push('?');
        if let Some(size) = size_text(download.size) {
            text.push_str(&format!("\n\n{size}"));
        }
        if download.runnable {
            text.push_str("\n\nThis is a program or script: it can change your PC when run. Save it only if you trust where it comes from.");
        }
        let style = if download.runnable {
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2
        } else {
            MB_YESNO | MB_ICONQUESTION
        };
        let answer = unsafe {
            MessageBoxW(
                Some(crate::window::hwnd()),
                &HSTRING::from(text),
                w!("Download"),
                style,
            )
        };
        if answer == IDYES {
            ACCEPTED.with(|accepted| {
                let mut accepted = accepted.borrow_mut();
                accepted.retain(|(_, at, _)| at.elapsed() < RESUME_WITHIN);
                accepted.push((download.uri.clone(), std::time::Instant::now(), 0));
            });
            let _ = start_download(download.tab, &download.args);
        } else {
            unsafe {
                let _ = download.args.SetCancel(true);
            }
            crate::toolbar::toast(&format!("Not saved: {}", download.name));
        }
        unsafe {
            let _ = download.deferral.Complete();
        }
    }
}

/// Lets a download save to the Downloads folder; the toolbar reports its start and end.
fn start_download(
    tab: u64,
    args: &ICoreWebView2DownloadStartingEventArgs,
) -> windows::core::Result<()> {
    let path = read_text(|raw| unsafe { args.ResultFilePath(raw) }).unwrap_or_default();
    let name = download_name(args);
    // Saved as `name.part` until complete, so an unfinished file is never taken for
    // the real one; the engine deletes it if the download is cancelled.
    let part = format!("{path}.part");
    unsafe { args.SetResultFilePath(&HSTRING::from(part.as_str()))? };
    browser::download_started(tab, &name);
    crate::lists::download_started(&path, &name);
    let operation = unsafe { args.DownloadOperation()? };
    SAVING.with(|saving| {
        saving.borrow_mut().push(Saving {
            tab,
            path: path.clone(),
            part,
            name,
            operation: operation.clone(),
        });
    });
    // Checked on a timer as well as on its events: the events stop when the tab that
    // started it closes, while the download goes on.
    crate::window::set_timer(crate::window::DOWNLOAD_POLL_TIMER, 500);
    let mut token = 0;
    unsafe {
        operation.add_StateChanged(
            &StateChangedEventHandler::create(Box::new(move |_, _| {
                check_downloads();
                Ok(())
            })),
            &mut token,
        )
    }
}

/// Shows how far each saving download got, and finishes those that ended (on
/// `DOWNLOAD_POLL_TIMER` and their events).
pub fn check_downloads() {
    let ended: Vec<(Saving, COREWEBVIEW2_DOWNLOAD_STATE)> = SAVING.with(|saving| {
        let mut saving = saving.borrow_mut();
        let mut ended = Vec::new();
        let mut index = 0;
        // All of them together, for the toolbar's line (`None` once a size is unknown).
        let mut together = Some((0, 0));
        while index < saving.len() {
            let download = &saving[index];
            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
            let (mut received, mut total) = (0, 0);
            unsafe {
                let _ = download.operation.State(&mut state);
                let _ = download.operation.BytesReceived(&mut received);
                let _ = download.operation.TotalBytesToReceive(&mut total);
            }
            if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
                crate::lists::download_progress(&download.path, received, total);
                together = together
                    .filter(|_| total > 0)
                    .map(|(all_received, all_total)| (all_received + received, all_total + total));
                index += 1;
            } else {
                ended.push((saving.remove(index), state));
            }
        }
        if saving.is_empty() {
            crate::window::kill_timer(crate::window::DOWNLOAD_POLL_TIMER);
        }
        crate::toolbar::set_download(
            (!saving.is_empty())
                .then(|| together.map_or(-1.0, |(received, total)| received as f64 / total as f64)),
        );
        ended
    });
    for (download, state) in ended {
        let Saving {
            tab,
            path,
            part,
            mut name,
            operation,
        } = download;
        let mut saved = state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED;
        let mut reason = if saved {
            ""
        } else {
            interrupt_reason(&operation)
        };
        let mut saved_as = path.clone();
        if saved {
            // Before the rename, so a file that cannot be renamed keeps no address
            // either; the rename keeps the stream as it is now.
            forget_download_origin(&part);
            match finish_part(&part, &path) {
                Some(done) => {
                    forget_download_origin(&done);
                    name = download_file_name(&done);
                    saved_as = done;
                }
                None => {
                    saved = false;
                    reason = "could not rename it";
                }
            }
        } else {
            // A download that broke off leaves its part; it cannot be resumed.
            let _ = fs::remove_file(&part);
        }
        browser::download_finished(tab, &name, saved, reason);
        crate::lists::download_finished(&path, saved, reason, &saved_as);
    }
    // Views kept only for downloads that ended close now.
    let done: Vec<View> = KEPT_FOR_DOWNLOADS.with(|kept| {
        let mut kept = kept.borrow_mut();
        let saving: Vec<u64> = SAVING.with(|saving| {
            saving
                .borrow()
                .iter()
                .map(|download| download.tab)
                .collect()
        });
        let mut done = Vec::new();
        kept.retain(|(tab, view)| {
            let keep = saving.contains(tab);
            if !keep {
                done.push(view.clone());
            }
            keep
        });
        done
    });
    for view in &done {
        unsafe {
            let _ = view.controller.Close();
        }
    }
    if downloads_saving() == 0 {
        browser::downloads_ended();
    }
}

/// A permission request waiting for the user's answer.
struct PermissionAsked {
    tab: u64,
    args: ICoreWebView2PermissionRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
    site: String,
    name: &'static str,
}

thread_local! {
    static PERMISSIONS_ASKED: RefCell<Vec<PermissionAsked>> = const { RefCell::new(Vec::new()) };
}

/// What a site asks to do, as the question puts it.
fn permission_question(name: &str) -> &'static str {
    match name {
        "camera" => "use your camera",
        "microphone" => "use your microphone",
        "files" => "edit files and folders you pick",
        "location" => "know your location",
        "notifications" => "show notifications",
        "clipboard" => "read your clipboard",
        "fonts" => "see your installed fonts",
        "screens" => "see how your screens are arranged",
        "sensors" => "use motion and light sensors",
        _ => "download several files at once",
    }
}

/// Asks about waiting permission requests (on `PERMISSION_TIMER`, outside WebView2's
/// event). Answers in ordinary tabs are remembered for the site; isolated tabs leave
/// nothing behind, so there they last only for that request.
pub fn ask_permissions() {
    crate::window::kill_timer(crate::window::PERMISSION_TIMER);
    let waiting = PERMISSIONS_ASKED.with(|asked| std::mem::take(&mut *asked.borrow_mut()));
    for request in waiting {
        let isolated = state::with(|browser| {
            browser
                .tabs
                .iter()
                .any(|tab| tab.id == request.tab && tab.jar.is_some())
        })
        .unwrap_or(true);
        // Asked twice at once (two frames, say): the first answer counts for both. Not
        // in an isolated tab, whose answers are not remembered.
        let known = state::with(|browser| {
            browser
                .config
                .privacy
                .permission_answer(&request.site, request.name)
        })
        .flatten()
        .filter(|_| !isolated);
        let allowed = known.unwrap_or_else(|| {
            let mut text = format!(
                "Allow {} to {}?",
                request.site,
                permission_question(request.name)
            );
            text.push_str(if isolated {
                "\n\nIn an isolated tab, the answer is not remembered."
            } else {
                "\n\nFermata remembers the answer for this site. The menu's Site exceptions can undo it."
            });
            let answer = unsafe {
                MessageBoxW(
                    Some(crate::window::hwnd()),
                    &HSTRING::from(text),
                    w!("Permission"),
                    MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                )
            };
            let allowed = answer == IDYES;
            if !isolated {
                browser::remember_permission(&request.site, request.name, Some(allowed));
            }
            allowed
        });
        unsafe {
            let _ = request.args.SetState(if allowed {
                COREWEBVIEW2_PERMISSION_STATE_ALLOW
            } else {
                COREWEBVIEW2_PERMISSION_STATE_DENY
            });
            let _ = request.deferral.Complete();
        }
    }
}

/// The settings name of a WebView2 permission (see `customization::PERMISSIONS`).
fn permission_name(kind: COREWEBVIEW2_PERMISSION_KIND) -> Option<&'static str> {
    Some(match kind {
        COREWEBVIEW2_PERMISSION_KIND_CAMERA => "camera",
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => "microphone",
        COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE => "files",
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => "location",
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => "notifications",
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => "clipboard",
        COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS => "fonts",
        COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT => "screens",
        COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS => "sensors",
        COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS => "downloads",
        _ => return None,
    })
}

/// Runs a script in a page without waiting for its result. Not with `ExecuteScript`:
/// WebView2 runs those as if the user had acted on the page, which would let it start
/// sound and open pop-ups on its own after every load.
/// Whether the page in `controller` shows something full screen.
fn page_fullscreen(controller: &ICoreWebView2Controller) -> bool {
    let mut on = BOOL::default();
    unsafe {
        controller
            .CoreWebView2()
            .and_then(|core| core.ContainsFullScreenElement(&mut on))
    }
    .is_ok_and(|()| on.as_bool())
}

/// Takes the page out of full screen, if it is (a previewed page kept as a tab, or one
/// back from picture-in-picture, which filled their panel or window). Returns whether
/// it was.
pub fn leave_page_fullscreen(core: &ICoreWebView2) -> bool {
    let mut on = BOOL::default();
    let full = unsafe { core.ContainsFullScreenElement(&mut on) }.is_ok_and(|()| on.as_bool());
    if full {
        run_script(core, "document.exitFullscreen?.()");
    }
    full
}

pub fn run_script(core: &ICoreWebView2, script: &str) {
    let params = crate::json::json!({ "expression": script, "userGesture": false });
    devtools(core, "Runtime.evaluate", params, |_, _| {});
}

fn add_script(core: &ICoreWebView2, script: &str) -> windows::core::Result<()> {
    let done = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe { core.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(script), &done) }
}

/// The page's current address, if it has one.
pub fn source(core: &ICoreWebView2) -> Option<Url> {
    read_uri(|raw| unsafe { core.Source(raw) })
}

/// Sets up a new tab view. `tab` is the tab's id; events that outlive the tab find no
/// tab and do nothing.
pub fn harden(view: &View, tab: u64, background: COREWEBVIEW2_COLOR) -> windows::core::Result<()> {
    let (blocking, banners) = state::with(|browser| {
        let privacy = &browser.config.privacy;
        (privacy.block_trackers, privacy.hide_cookie_banners)
    })
    .unwrap_or((true, true));
    let controller = &view.controller;
    let core = &view.core;
    unsafe {
        // What a new view shows before its page paints, so it never flashes white. Once
        // a page has loaded, white, as in other browsers: a page that paints no
        // background of its own expects white behind its text. Sites with a dark theme
        // use it (when Windows is dark, see `set_color_scheme`) and paint it themselves.
        if let Ok(controller2) = controller.cast::<ICoreWebView2Controller2>() {
            let _ = controller2.SetDefaultBackgroundColor(background);
            let core2: ICoreWebView2_2 = core.cast()?;
            let listener = core.clone();
            let mut loaded_token = 0;
            core2.add_DOMContentLoaded(
                &DOMContentLoadedEventHandler::create(Box::new(move |_, _| {
                    let white = COREWEBVIEW2_COLOR {
                        A: 255,
                        R: 255,
                        G: 255,
                        B: 255,
                    };
                    let _ = controller2.SetDefaultBackgroundColor(white);
                    listen_for_back_button(&listener, tab);
                    Ok(())
                })),
                &mut loaded_token,
            )?;
        }

        as_edge(core);
        fingerprint(core);
        set_color_scheme(core);
        catch_copies(core);

        let settings = core.Settings()?;
        let settings4: ICoreWebView2Settings4 = settings.cast()?;
        settings4.SetIsPasswordAutosaveEnabled(false)?;
        settings4.SetIsGeneralAutofillEnabled(false)?;
        settings4.SetAreDevToolsEnabled(false)?;
        settings4.SetAreHostObjectsAllowed(false)?;
        settings4.SetIsWebMessageEnabled(false)?;
        let (javascript, context_menu) = state::with(|browser| {
            let webpage = &browser.config.webpage;
            (webpage.javascript, webpage.context_menu)
        })
        .unwrap_or((true, true));
        settings.SetIsScriptEnabled(javascript)?;
        settings.SetAreDefaultContextMenusEnabled(context_menu)?;

        let core13: ICoreWebView2_13 = core.cast()?;
        let profile6: ICoreWebView2Profile6 = core13.Profile()?.cast()?;
        profile6.SetPreferredTrackingPreventionLevel(if blocking {
            COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT
        } else {
            COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE
        })?;
        profile6.SetIsPasswordAutosaveEnabled(false)?;
        profile6.SetIsGeneralAutofillEnabled(false)?;

        if banners {
            add_script(core, CONSENT_SCRIPT)?;
        }
        // YouTube opens straight in its dark theme (see youtube.js).
        add_script(core, YOUTUBE_SCRIPT)?;
        // The player's previous, next and seeking (see media.js).
        add_script(
            core,
            &MEDIA_SCRIPT.replace("FERMATA_MEDIA_EVENT", media_event()),
        )?;
        crate::keep::restore(core, tab);
        crate::keep::add_storage(core, tab);
        sweep_if_pending(core);
        if state::with(|browser| browser.config.privacy.no_cross_site_referrer).unwrap_or(false) {
            add_script(core, REFERRER_SCRIPT)?;
        }

        // Tabs only show web pages; anything else is refused.
        let mut token = 0;
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                match read_uri(|raw| args.Uri(raw)) {
                    // Tracking parameters are dropped before the page (or its scripts)
                    // can read them: the page loads again without them.
                    Some(url) if browser::is_allowed_navigation(&url) => {
                        let mut redirected = BOOL::default();
                        args.IsRedirected(&mut redirected)?;
                        let mut navigation = 0;
                        args.NavigationId(&mut navigation)?;
                        if refused_plain_http(&url, redirected.as_bool()) {
                            args.SetCancel(true)?;
                            return Ok(());
                        }
                        passed_through(tab, crate::site::site_of(&url));
                        if redirected.as_bool() {
                            // A hop such as a tracker's redirect: its storage is
                            // cleared once no tab shows its site.
                            stored(crate::site::site_of(&url), Stored::Origin(url.origin()));
                        }
                        upgrade_started(tab, &url, navigation);
                        let clean = browser::without_tracking(&url);
                        let target = clean.as_ref().unwrap_or(&url);
                        let better = upgrade(tab, target, redirected.as_bool()).or(clean);
                        match better {
                            // Started once the cancelled navigation has finished: started
                            // sooner, the engine can take it for the one being cancelled
                            // when it upgrades the same address itself (sites on the HSTS
                            // preload list, such as youtube.com), and a blank page stays.
                            Some(better) => {
                                args.SetCancel(true)?;
                                REPLACING.with(|list| {
                                    let mut list = list.borrow_mut();
                                    list.retain(|(other, _, _)| *other != tab);
                                    list.push((tab, navigation, better));
                                });
                            }
                            None => browser::page_started(tab),
                        }
                    }
                    Some(url) if url.as_str() == BACK_TO_EMPTY => {
                        args.SetCancel(true)?;
                        window::post_action(browser::Action::Later(Box::new(move || {
                            browser::back_to_empty(tab)
                        })));
                    }
                    _ => args.SetCancel(true)?,
                }
                Ok(())
            })),
            &mut token,
        )?;

        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                if let (Some(sender), Some(args)) = (sender, args) {
                    let mut navigation = 0;
                    args.NavigationId(&mut navigation)?;
                    let replacement = REPLACING.with(|list| {
                        let mut list = list.borrow_mut();
                        let index = list
                            .iter()
                            .position(|(other, id, _)| *other == tab && *id == navigation)?;
                        Some(list.remove(index).2)
                    });
                    if let Some(better) = replacement {
                        sender.Navigate(&HSTRING::from(better.as_str()))?;
                        return Ok(());
                    }
                    upgrade_finished(tab, &sender, &args);
                    let mut success = BOOL::default();
                    args.IsSuccess(&mut success)?;
                    let forget = state::with(|browser| browser.config.privacy.forget_closed_sites);
                    if success.as_bool() && forget.unwrap_or(false) {
                        forget_unopened_sites(Some(&sender));
                    }
                    if !success.as_bool() {
                        let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                        args.WebErrorStatus(&mut status)?;
                        let unreachable = [
                            COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT,
                            COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED,
                            COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE,
                            COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT,
                            COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED,
                            COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET,
                            COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED,
                        ];
                        if unreachable.contains(&status) {
                            if let Some(url) = source(&sender) {
                                browser::page_unreachable(tab, url.as_str());
                            }
                        }
                    }
                    if success.as_bool() {
                        browser::page_loaded(tab, &sender);
                        read_brands(&sender);
                        detect_searxng(&sender);
                        if let Some(url) = source(&sender) {
                            let site = crate::site::site_of(&url);
                            if crate::keep::is_kept(&site) {
                                crate::keep::save(&sender, tab, || {});
                            }
                            stored(site, Stored::Origin(url.origin()));
                        }
                    }
                }
                browser::page_finished(tab);
                Ok(())
            })),
            &mut token,
        )?;

        core.add_ContentLoading(
            &ContentLoadingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    // An error page loads content too; only a real page counts.
                    let mut error_page = BOOL::default();
                    args.IsErrorPage(&mut error_page)?;
                    if !error_page.as_bool() {
                        let mut navigation = 0;
                        args.NavigationId(&mut navigation)?;
                        upgrade_loading(tab, navigation);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        core.add_DocumentTitleChanged(
            &DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(sender) = sender {
                    let title = read_text(|raw| sender.DocumentTitle(raw)).unwrap_or_default();
                    browser::title_changed(tab, &title);
                }
                Ok(())
            })),
            &mut token,
        )?;

        // Frames from other sites store under the page's site (see `frame_storage`).
        core.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |sender, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let Some(url) = read_uri(|raw| args.Uri(raw)) else {
                    return Ok(());
                };
                if let Some(page) = sender.as_ref().and_then(source) {
                    stored(crate::site::site_of(&page), frame_storage(&url, &page));
                }
                Ok(())
            })),
            &mut token,
        )?;

        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |sender, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                args.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                {
                    return Ok(());
                }
                let mut key = 0;
                args.VirtualKey(&mut key)?;
                if key == 0x1B
                    && browser::glance_tab() == Some(tab)
                    && !sender.as_ref().is_some_and(page_fullscreen)
                    && held_modifiers() == 0
                {
                    // Escape closes the link preview (in full screen, the page leaves
                    // full screen first).
                    args.SetHandled(true)?;
                    browser::run(browser::Action::CloseGlance);
                } else if let Some(forward) = history_key(key) {
                    args.SetHandled(true)?;
                    browser::history_step(Some(tab), forward, false);
                } else if let Some(action) = forwarded_shortcut(key) {
                    args.SetHandled(true)?;
                    browser::shortcut(action, Some(tab));
                } else if let (true, Some(sender)) = (is_zoom_reset(key), &sender) {
                    args.SetHandled(true)?;
                    sender.SetZoomFactor(1.0)?;
                    // A zoom set from code does not always raise ZoomFactorChanged.
                    browser::zoom_changed(tab, 1.0);
                } else if let (true, Some(sender)) = (is_copy_key(key), &sender) {
                    // The page copies as usual; `copy.js` keeps the copy for Fermata.
                    if let Ok(core) = sender.CoreWebView2() {
                        copy_key_pressed(&core);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        // Clicking into the other page of a split makes it the active tab.
        controller.add_GotFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                browser::view_focused(tab);
                Ok(())
            })),
            &mut token,
        )?;

        // Ctrl+scroll and Ctrl+plus/minus zoom; the toolbar shows the level.
        controller.add_ZoomFactorChanged(
            &ZoomFactorChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(sender) = sender {
                    let mut zoom = 1.0;
                    sender.ZoomFactor(&mut zoom)?;
                    browser::zoom_changed(tab, zoom);
                }
                Ok(())
            })),
            &mut token,
        )?;

        // The tab shows when its page plays sound, so it can be muted.
        if let Ok(core8) = core.cast::<ICoreWebView2_8>() {
            core8.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(sender) = sender.and_then(|s| s.cast::<ICoreWebView2_8>().ok()) {
                        let mut playing = BOOL::default();
                        sender.IsDocumentPlayingAudio(&mut playing)?;
                        browser::audio_changed(tab, playing.as_bool());
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }

        // A submenu left with a single item (Chromium's "More tools" holds only Share
        // here) is replaced by that item.
        if let Ok(core11) = core.cast::<ICoreWebView2_11>() {
            core11.add_ContextMenuRequested(
                &ContextMenuRequestedEventHandler::create(Box::new(move |sender, args| {
                    if let (Some(core), Some(args)) = (sender, args) {
                        lift_lone_items(&args.MenuItems()?)?;
                        own_copy_items(&core, tab, &args);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }

        // A popup the user opened with a size or position (sign-in, payment) becomes an
        // active tab still connected to its opener. Any other new window request becomes
        // a sleeping tab.
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                args.SetHandled(true)?;
                let Some(url) = read_uri(|raw| args.Uri(raw)) else {
                    return Ok(());
                };
                let mut user_initiated = BOOL::default();
                args.IsUserInitiated(&mut user_initiated)?;
                let sized = args.WindowFeatures().is_ok_and(|features| {
                    let (mut has_size, mut has_position) = (BOOL::default(), BOOL::default());
                    let _ = features.HasSize(&mut has_size);
                    let _ = features.HasPosition(&mut has_position);
                    has_size.as_bool() || has_position.as_bool()
                });
                let web = matches!(url.scheme(), "http" | "https");
                if user_initiated.as_bool() && web && glance_click() {
                    browser::open_glance(url, tab);
                } else if user_initiated.as_bool() && sized && web {
                    browser::open_popup(tab, url, args.clone(), args.GetDeferral()?);
                } else {
                    browser::queue_sleeping_tab(url, Some(tab), user_initiated.as_bool());
                }
                Ok(())
            })),
            &mut token,
        )?;

        // Only script-opened windows may close themselves, such as a popup that finished
        // signing in.
        core.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                browser::run(browser::Action::ClosedByPage(tab));
                Ok(())
            })),
            &mut token,
        )?;

        core.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(sender) = sender {
                    let mut on = BOOL::default();
                    sender.ContainsFullScreenElement(&mut on)?;
                    browser::set_fullscreen(tab, on.as_bool());
                }
                Ok(())
            })),
            &mut token,
        )?;

        // Permissions chosen in the settings menu are refused without asking. For the
        // rest Fermata asks, and remembers the answer for the site (see `ask_permissions`);
        // an isolated tab always asks, as answers from ordinary tabs do not carry over.
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                args.PermissionKind(&mut kind)?;
                let Some(name) = permission_name(kind) else {
                    return Ok(());
                };
                let site = read_uri(|raw| args.Uri(raw))
                    .map(|url| crate::site::site_of(&url))
                    .unwrap_or_default();
                let answer = state::with(|browser| {
                    let privacy = &browser.config.privacy;
                    if privacy
                        .refused_permissions
                        .iter()
                        .any(|refused| refused == name)
                    {
                        return Some(false);
                    }
                    let isolated = browser
                        .tabs
                        .iter()
                        .any(|open| open.id == tab && open.jar.is_some());
                    if isolated {
                        return None;
                    }
                    privacy.permission_answer(&site, name)
                })
                .unwrap_or(Some(false));
                match answer {
                    Some(allowed) => args.SetState(if allowed {
                        COREWEBVIEW2_PERMISSION_STATE_ALLOW
                    } else {
                        COREWEBVIEW2_PERMISSION_STATE_DENY
                    })?,
                    None if site.is_empty() => {
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    }
                    None => {
                        let deferral = args.GetDeferral()?;
                        PERMISSIONS_ASKED.with(|asked| {
                            asked.borrow_mut().push(PermissionAsked {
                                tab,
                                args,
                                deferral,
                                site,
                                name,
                            });
                        });
                        crate::window::set_timer(crate::window::PERMISSION_TIMER, 1);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        // Downloads go to the Downloads folder without WebView2's download panel, after
        // asking first (see `ask_downloads`).
        let core4: ICoreWebView2_4 = core.cast()?;
        core4.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |sender, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                args.SetHandled(true)?;
                let name = download_name(&args);
                let runnable = is_runnable(&name);
                let operation = args.DownloadOperation()?;
                let from = read_uri(|raw| operation.Uri(raw))
                    .filter(|url| url.host_str().is_some())
                    .or_else(|| sender.as_ref().and_then(source))
                    .and_then(|url| url.host_str().map(str::to_owned))
                    .unwrap_or_default();
                let uri = read_text(|raw| operation.Uri(raw)).unwrap_or_default();
                // The engine resuming a download the user accepted: no new question.
                if resumes_accepted(&uri) {
                    return start_download(tab, &args);
                }
                let mut size = 0;
                let _ = operation.TotalBytesToReceive(&mut size);
                let deferral = args.GetDeferral()?;
                ASKING.with(|asking| {
                    asking.borrow_mut().push(Asking {
                        tab,
                        args: args.clone(),
                        deferral,
                        name,
                        from,
                        uri,
                        size,
                        runnable,
                    });
                });
                // Asked from the window's message loop, not inside WebView2's event.
                crate::window::set_timer(crate::window::DOWNLOAD_TIMER, 1);
                Ok(())
            })),
            &mut token,
        )?;

        core.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(sender) = sender {
                    if let Some(url) = read_uri(|raw| sender.Source(raw)) {
                        browser::address_changed(tab, &url);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

/// Applies a changed tracker-blocking setting to a live tab.
pub fn apply_optional_protections(core: &ICoreWebView2, ad_tracker_blocking: bool) {
    let result = (|| -> windows::core::Result<()> {
        unsafe {
            let core13: ICoreWebView2_13 = core.cast()?;
            let profile6: ICoreWebView2Profile6 = core13.Profile()?.cast()?;
            profile6.SetPreferredTrackingPreventionLevel(if ad_tracker_blocking {
                COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT
            } else {
                COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE
            })
        }
    })();
    let _ = result;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_upgrade_waits_its_own_time() {
        use std::time::{Duration, Instant};
        let now = Instant::now() + Duration::from_secs(10);
        let ago = |ms: u64| Some(now - Duration::from_millis(ms));
        // Waited 3.5 s or exactly 3 s: due. Waited 1 s: 2 s left. Not started: no wait.
        assert_eq!(upgrade_left(ago(3500), now), Some(Duration::ZERO));
        assert_eq!(upgrade_left(ago(3000), now), Some(Duration::ZERO));
        assert_eq!(
            upgrade_left(ago(1000), now),
            Some(Duration::from_millis(2000))
        );
        assert_eq!(upgrade_left(None, now), None);
    }

    #[test]
    fn downloads_forget_where_they_came_from_before_the_rename() {
        let folder = std::env::temp_dir().join(format!("fermata-origin-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let part = folder.join("file.bin.part").to_str().unwrap().to_owned();
        fs::write(&part, b"data").unwrap();
        fs::write(
            format!("{part}:Zone.Identifier"),
            "[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://a.example/page\r\nHostUrl=https://a.example/file.bin\r\n",
        )
        .unwrap();
        forget_download_origin(&part);
        // The rename (which may fail in Fermata) keeps the stream as it already is.
        let done = folder.join("file.bin");
        fs::rename(&part, &done).unwrap();
        let stream = fs::read_to_string(format!("{}:Zone.Identifier", done.display()));
        let _ = fs::remove_dir_all(&folder);
        assert_eq!(stream.unwrap(), "[ZoneTransfer]\r\nZoneId=3\r\n");
    }

    #[test]
    fn sites_see_edge_without_the_webview2_brand() {
        let real = crate::json::json!({
            "brands": [{"brand": "Microsoft Edge", "version": "158"}, {"brand": "Chromium", "version": "158"},
                {"brand": "Not.A/Brand", "version": "24"}, {"brand": "Microsoft Edge WebView2", "version": "158"}],
            "fullVersionList": [{"brand": "Microsoft Edge", "version": "158.0.4370.61"},
                {"brand": "Microsoft Edge WebView2", "version": "158.0.4370.61"}],
            "platform": "Windows", "platformVersion": "10.0.0", "architecture": "x86", "model": "",
            "mobile": false, "bitness": "64", "wow64": false, "userAgent": "Mozilla/5.0 Edg/158.0.0.0",
        });
        let probe =
            crate::json::json!({ "result": { "type": "string", "value": real.to_string() } });
        let params: crate::json::Value =
            crate::json::parse(edge_override(&probe.to_string()).unwrap()).unwrap();
        let text = params.to_string();
        assert!(!text.contains("WebView2") && text.contains("Not.A/Brand"));
        assert_eq!(params["userAgent"], "Mozilla/5.0 Edg/158.0.0.0");
        assert_eq!(
            params["userAgentMetadata"]["fullVersionList"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(edge_override(r#"{"result":{"type":"undefined"}}"#).is_none());
    }

    #[test]
    fn programs_and_scripts_are_warned_about() {
        for name in [
            "setup.EXE",
            "run.ps1",
            "invoice.pdf.exe",
            "disk.iso",
            "go.lnk",
        ] {
            assert!(is_runnable(name), "{name}");
        }
        for name in ["photo.jpg", "notes.pdf", "archive.zip", "exe", "file"] {
            assert!(!is_runnable(name), "{name}");
        }
        assert_eq!(size_text(1536).as_deref(), Some("1.5 KB"));
        assert_eq!(size_text(3 << 20).as_deref(), Some("3.0 MB"));
        assert_eq!(size_text(-1), None);
    }

    #[test]
    fn frames_from_other_sites_are_cleared_by_their_storage_key() {
        let page = Url::parse("https://www.example.com/news").unwrap();
        let tracker = Url::parse("https://httpbin.org/html").unwrap();
        // The key WebView2 reported for this frame in a live test.
        assert!(
            frame_storage(&tracker, &page)
                == Stored::Partition("https://httpbin.org/^0https://example.com".into())
        );
        let own = Url::parse("https://cdn.example.com/x").unwrap();
        assert!(frame_storage(&own, &page) == Stored::Origin(own.origin()));
    }
}
