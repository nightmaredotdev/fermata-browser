//! Browser state. Fermata runs on one thread, so the state lives in a thread-local cell.
//! Borrows must stay short and never span a Win32 or WebView2 call, since those can
//! deliver messages that read the state again.

use crate::customization::{self, CustomizationConfig};
use crate::split::Pane;
use std::{cell::RefCell, fs::File, path::PathBuf, time::Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2Controller};

/// An empty tab: it has no page and no view.
pub const HOME_URL: &str = "still:home";

#[derive(Clone)]
pub struct View {
    pub controller: ICoreWebView2Controller,
    pub core: ICoreWebView2,
}

pub enum ViewState {
    /// Asleep, or an empty tab.
    None,
    /// A view is being created; the number tells this request apart from later ones.
    Pending(u64),
    Live(View),
}

pub struct Tab {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub active: bool,
    pub loading: bool,
    pub last_active: Instant,
    /// The tab whose script opened this one as a popup; both stay awake while it is open.
    pub opener: Option<u64>,
    /// Downloads in progress; closing the view would cancel them, so it stays awake.
    pub downloads: u32,
    pub view: ViewState,
    /// Whether the live view is currently visible; background views are paused.
    pub shown: bool,
    /// The page zoom, 1.0 for 100%; reapplied when a sleeping tab wakes.
    pub zoom: f64,
    /// The page is playing sound.
    pub audible: bool,
    /// Muted by the user; reapplied when a sleeping tab wakes.
    pub muted: bool,
    /// When the page last stopped playing sound: a background tab gets the full time
    /// before sleeping, so a pause between songs does not end the music.
    pub heard: Option<Instant>,
    /// Its media was paused from the tab's sound mark; clicking the mark plays it again.
    pub paused: bool,
    /// An isolated tab's cookie jar: its own, kept only in memory and thrown away when
    /// the last tab using it closes. Tabs it opens share it.
    pub jar: Option<u64>,
    /// Opened from a link and not looked at yet: it loads at once and stays awake
    /// (outside the live-tab limit) until it has been shown.
    pub unseen: bool,
    /// Hidden and suspended by the engine (scripts and timers stopped) until shown.
    pub frozen: bool,
    /// The page may hold text the user typed: set when it is shown, then answered by
    /// the page once hidden (see `privacy::check_typed`). Such a page is never put to
    /// sleep while hidden.
    pub typed: bool,
    /// Where the page was scrolled when last hidden (its address, x, y), so a page
    /// woken from sleep opens where it was left.
    pub scroll: Option<(String, f64, f64)>,
    /// Set when a view is made for a sleeping tab: the scroll position to go back to
    /// once its page has loaded.
    pub restore: Option<(String, f64, f64)>,
    /// Where the page's video or audio had got to when the tab went to sleep (its
    /// address, seconds, whether paused), so it goes on from there once woken.
    pub media: Option<(String, f64, bool)>,
    /// Sites the tab's page went through since an address was last chosen in Fermata
    /// (redirects, sign-in pages on another site): they count as open, so forgetting
    /// closed sites does not end a sign-in halfway (see `privacy::open_sites`).
    pub passed: Vec<String>,
    /// The pages this tab went through, oldest first, ending with the current one.
    /// The engine's own history ends when a sleeping tab wakes; this lets Back go on.
    pub trail: Vec<String>,
    /// The pages Back left, nearest last: Forward goes on through them once the
    /// engine's history ends (the tab slept, or Back emptied it).
    pub ahead: Vec<String>,
}

impl Tab {
    pub fn new(id: u64, url: String, title: String, active: bool) -> Self {
        Self {
            id,
            title,
            url,
            active,
            loading: false,
            last_active: Instant::now(),
            opener: None,
            downloads: 0,
            view: ViewState::None,
            shown: false,
            zoom: 1.0,
            audible: false,
            muted: false,
            heard: None,
            paused: false,
            jar: None,
            unseen: false,
            frozen: false,
            typed: false,
            scroll: None,
            restore: None,
            media: None,
            passed: Vec::new(),
            trail: Vec::new(),
            ahead: Vec::new(),
        }
    }

    pub fn has_view(&self) -> bool {
        !matches!(self.view, ViewState::None)
    }

    pub fn is_empty(&self) -> bool {
        self.url == HOME_URL
    }

    pub fn live_view(&self) -> Option<View> {
        match &self.view {
            ViewState::Live(view) => Some(view.clone()),
            _ => None,
        }
    }

    pub fn dto(&self) -> TabDto {
        TabDto {
            id: self.id,
            title: self.title.clone(),
            url: self.url.clone(),
            active: self.active,
            sleeping: !self.has_view() && !self.is_empty(),
            loading: self.loading,
            zoom_percent: (self.zoom * 100.0).round() as u32,
            paired: false,
            grouped: false,
            audible: self.audible && self.has_view(),
            muted: self.muted,
            isolated: self.jar.is_some(),
            paused: self.paused && self.has_view(),
        }
    }
}

/// What the toolbar shows of a tab.
#[derive(Debug, Clone)]
pub struct TabDto {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub active: bool,
    pub sleeping: bool,
    pub loading: bool,
    pub zoom_percent: u32,
    /// On screen beside the active tab in a split.
    pub paired: bool,
    /// Part of the split, on screen or not.
    pub grouped: bool,
    pub audible: bool,
    pub muted: bool,
    pub isolated: bool,
    pub paused: bool,
}

pub struct Browser {
    pub tabs: Vec<Tab>,
    pub next_id: u64,
    pub session_dir: PathBuf,
    pub session_lock: Option<File>,
    pub config_dir: PathBuf,
    pub config: CustomizationConfig,
    pub shortcut_keys: Vec<(&'static str, (u32, u8))>,
    /// Addresses of recently closed tabs and where they were on the strip, newest last,
    /// kept only in memory.
    pub closed: Vec<(String, usize)>,
    /// Tabs in the order they were last chosen, latest last: closing the active tab
    /// goes back to the one before.
    pub recent: Vec<u64>,
    /// Pages visited since Fermata started (address, title), newest last, each address
    /// once. Kept only in memory, so closing Fermata forgets them.
    pub history: Vec<(String, String)>,
    /// The tab showing a fullscreen element.
    pub fullscreen: Option<u64>,
    /// Tabs sharing the page area; shown while one of them is active, and counted as
    /// one tab towards the live-tab limit. Always at least two tabs when set.
    pub split: Option<Pane>,
    /// The tab shown in the picture-in-picture window: never the active tab and never
    /// part of the split.
    pub pip: Option<u64>,
    /// The tab in the link preview (see `glance`), if one is open.
    pub glance: Option<u64>,
    pub closing: bool,
}

impl Browser {
    pub fn new(
        session_dir: PathBuf,
        session_lock: File,
        config_dir: PathBuf,
        config: CustomizationConfig,
    ) -> Self {
        let mut browser = Self {
            tabs: Vec::new(),
            next_id: 1,
            session_dir,
            session_lock: Some(session_lock),
            config_dir,
            config: CustomizationConfig::default(),
            shortcut_keys: Vec::new(),
            closed: Vec::new(),
            recent: Vec::new(),
            history: Vec::new(),
            fullscreen: None,
            split: None,
            pip: None,
            glance: None,
            closing: false,
        };
        browser.set_config(config);
        browser
    }

    pub fn set_config(&mut self, config: CustomizationConfig) {
        self.shortcut_keys = customization::shortcut_keys(&config.shortcuts);
        self.config = config;
    }

    pub fn tab(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    pub fn active(&self) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.active)
    }

    /// The split, while one of its tabs is active.
    pub fn shown_split(&self) -> Option<&Pane> {
        let active = self.active()?.id;
        self.split.as_ref().filter(|split| split.has(active))
    }

    /// What the toolbar shows of every tab.
    pub fn tab_dtos(&self) -> Vec<TabDto> {
        let split = self.shown_split();
        // The tab in the picture-in-picture window has left the strip.
        self.tabs
            .iter()
            .filter(|tab| self.pip != Some(tab.id) && self.glance != Some(tab.id))
            .map(|tab| {
                let mut dto = tab.dto();
                dto.paired = !tab.active && split.is_some_and(|split| split.has(tab.id));
                dto.grouped = self.split.as_ref().is_some_and(|split| split.has(tab.id));
                dto
            })
            .collect()
    }

    pub fn blocking(&self) -> bool {
        self.config.privacy.aggressive_ad_tracker_blocking
    }
}

thread_local! {
    static BROWSER: RefCell<Option<Browser>> = const { RefCell::new(None) };
}

pub fn init(browser: Browser) {
    BROWSER.with(|cell| *cell.borrow_mut() = Some(browser));
}

/// Takes the state out at exit, so its WebView2 objects are released in order.
pub fn take() -> Option<Browser> {
    BROWSER.with(|cell| cell.borrow_mut().take())
}

/// A file or folder in Fermata's settings folder (empty before startup).
pub fn config_path(name: &str) -> std::path::PathBuf {
    with(|browser| browser.config_dir.join(name)).unwrap_or_default()
}

/// Runs `f` on the state. Returns `None` before startup, after exit, or if the state
/// is already borrowed further up the stack.
pub fn with<R>(f: impl FnOnce(&mut Browser) -> R) -> Option<R> {
    BROWSER.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}
