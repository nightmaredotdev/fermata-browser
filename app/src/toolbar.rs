//! Fermata's toolbar, drawn natively with GDI in a child window of the main window: the
//! address box (a standard Windows edit control), the tab strip, the settings menu and
//! the window controls. No webview or renderer process is spent on Fermata's own interface.
//!
//! Everything runs on the UI thread. The public functions post messages to the toolbar
//! window rather than drawing at once, so they are safe to call from any handler.

use crate::state::{TabDto, HOME_URL};
use url::Url;

/// Toolbar height in logical pixels; pages are placed below it.
pub const HEIGHT: f64 = 56.0;

/// The address shown for a tab: host, path and query, or nothing for the home page.
pub fn display_url(url: &str) -> String {
    if url.is_empty() || url == HOME_URL {
        return String::new();
    }
    let Ok(parsed) = Url::parse(url) else {
        return url.to_owned();
    };
    let Some(host) = parsed.host_str() else {
        return url.to_owned();
    };
    let mut text = host.to_owned();
    if let Some(port) = parsed.port() {
        text.push(':');
        text.push_str(&port.to_string());
    }
    if parsed.path() != "/" {
        text.push_str(parsed.path());
    }
    if let Some(query) = parsed.query().filter(|query| !query.is_empty()) {
        text.push('?');
        text.push_str(query);
    }
    text
}

fn tab_title(tab: &TabDto) -> &str {
    let title = tab.title.trim();
    if title.is_empty() {
        "New tab"
    } else {
        title
    }
}

pub use native::*;

mod native {
    use super::{display_url, tab_title, HEIGHT};
    use crate::{
        browser::{self, Action},
        customization::{CustomizationConfig, SEARCH_ENGINES},
        state::{self, TabDto},
        window,
    };
    use std::{
        cell::{Cell, RefCell},
        sync::atomic::{AtomicIsize, Ordering},
    };
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_COLOR;
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{
        COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
    };
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetDoubleClickTime, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent,
        TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_MENU,
        VK_RETURN, VK_SHIFT, VK_UP,
    };
    use windows::Win32::UI::WindowsAndMessaging::*;

    const WM_TABS: u32 = WM_APP + 1;
    const WM_TOAST: u32 = WM_APP + 2;
    const WM_FOCUS_ADDRESS: u32 = WM_APP + 3;
    const WM_SETTINGS: u32 = WM_APP + 5;
    const WM_MODE: u32 = WM_APP + 6;
    // Edit control messages, defined here to avoid the large Win32_UI_Controls feature.
    const EM_GETSEL: u32 = 0x00b0;
    const EM_SETSEL: u32 = 0x00b1;
    const EM_REPLACESEL: u32 = 0x00c2;
    const EM_SETMARGINS: u32 = 0x00d3;
    const EM_GETMODIFY: u32 = 0x00b8;
    const EM_SETCUEBANNER: u32 = 0x1501;
    const WM_MOUSELEAVE: u32 = 0x02a3;
    const TOAST_TIMER: usize = 1;
    /// Redraws the loading line while it moves.
    const LOAD_TIMER: usize = 2;
    const LOAD_FRAME_MS: u32 = 50;
    /// How long the full line stays once the page has loaded.
    const LOAD_DONE_MS: u128 = 250;
    const TOAST_FOR_MS: u32 = 3200;
    const LIVE_TAB_PRESETS: [usize; 4] = [1, 2, 4, 8];

    static TOOLBAR: AtomicIsize = AtomicIsize::new(0);
    static ROOT: AtomicIsize = AtomicIsize::new(0);
    static EDIT_PROC: AtomicIsize = AtomicIsize::new(0);

    thread_local! {
        static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
        static PENDING_TOAST: RefCell<Option<String>> = const { RefCell::new(None) };
        /// Set when a key press in the address box was handled, so its character is dropped.
        static SUPPRESS_CHAR: Cell<bool> = const { Cell::new(false) };
        /// Set while Fermata itself changes the address box's text: no suggestions.
        static SETTING_TEXT: Cell<bool> = const { Cell::new(false) };
        /// The picture-in-picture tab and where its sound controls are in its strip.
        static PIP_SOUND: Cell<Option<(u64, SoundZones)>> = const { Cell::new(None) };
        /// Since when the picture-in-picture page loads, for the line under its strip.
        static PIP_LOAD: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
        /// Set once typing has asked for the engine to warm up, until the box is left.
        static WARM_SENT: Cell<bool> = const { Cell::new(false) };
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Palette {
        ink: u32,
        muted: u32,
        faint: u32,
        shell: u32,
        panel: u32,
        active_tab: u32,
        /// Windows' high contrast: lines and the active tab are outlined in full ink,
        /// since its colours cannot be blended.
        contrast: bool,
    }

    const DARK: Palette = Palette {
        ink: 0xf1f1f1,
        muted: 0xa9a9a9,
        faint: 0x797979,
        shell: 0x171717,
        panel: 0x1d1d1d,
        active_tab: 0x252525,
        contrast: false,
    };

    const LIGHT: Palette = Palette {
        ink: 0x1a1a1a,
        muted: 0x575757,
        faint: 0x878787,
        shell: 0xebebeb,
        panel: 0xf7f7f7,
        active_tab: 0xffffff,
        contrast: false,
    };

    impl Palette {
        fn raised(&self) -> u32 {
            mix(self.panel, self.ink, 83)
        }

        fn stroke(&self) -> u32 {
            if self.contrast {
                self.ink
            } else {
                mix(self.ink, self.shell, 15)
            }
        }
    }

    thread_local! {
        static THEME: Cell<Palette> = const { Cell::new(DARK) };
        /// How far the downloads saving have got, in thousandths, or `None` while none
        /// is (see `set_download`).
        static DOWNLOAD: Cell<Option<u16>> = const { Cell::new(None) };
    }

    /// Shows how far the downloads saving have got together (0 to 1, or below 0 when
    /// their size is not known), as a ring around the address box filling from the
    /// left; `None` takes it away.
    pub fn set_download(progress: Option<f64>) {
        let thousandths = progress.map(|progress| (progress.clamp(-0.001, 1.0) * 1000.0) as i16);
        // Redrawn only when it moved a pixel's worth (two thousandths).
        let before = DOWNLOAD.get();
        let now = thousandths.map(|value| value.max(-1) as u16);
        let moved = match (before, now) {
            (Some(before), Some(now)) => {
                before.abs_diff(now) >= 2 || (before == u16::MAX) != (now == u16::MAX)
            }
            (before, now) => before.is_some() != now.is_some(),
        };
        if moved {
            DOWNLOAD.set(now);
            if let Some(hwnd) = hwnd_of(&TOOLBAR) {
                unsafe { invalidate(hwnd) };
            }
        }
    }

    /// The colours in use (see `read_theme`).
    fn palette() -> Palette {
        THEME.get()
    }

    /// Windows' high-contrast colours when that is on; otherwise the theme chosen in the
    /// menu, by default light or dark as Windows is set for apps (Settings →
    /// Personalization → Colors).
    fn read_theme() -> Palette {
        use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
        let mut contrast = HIGHCONTRASTW {
            cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let high = unsafe {
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                Some(&mut contrast as *mut _ as *mut std::ffi::c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        }
        .is_ok()
            && contrast.dwFlags.contains(HCF_HIGHCONTRASTON);
        if high {
            let system = |index| {
                let bgr = unsafe { GetSysColor(index) };
                ((bgr & 0xff) << 16) | (bgr & 0xff00) | ((bgr >> 16) & 0xff)
            };
            let ink = system(COLOR_WINDOWTEXT);
            let shell = system(COLOR_WINDOW);
            return Palette {
                ink,
                muted: ink,
                faint: system(COLOR_GRAYTEXT),
                shell,
                panel: shell,
                active_tab: shell,
                contrast: true,
            };
        }
        if light_chosen() {
            LIGHT
        } else {
            DARK
        }
    }

    /// Whether the theme in use is light (high contrast aside).
    pub fn light_chosen() -> bool {
        use crate::customization::Theme;
        match state::with(|browser| browser.config.theme).unwrap_or_default() {
            Theme::Light => true,
            Theme::Dark => false,
            Theme::Windows => crate::window::apps_use_light_theme(),
        }
    }

    /// Windows' colours changed: everything Fermata draws is drawn again in the new ones.
    pub fn theme_changed() {
        crate::set_menu_theme();
        let theme = read_theme();
        if THEME.replace(theme) == theme {
            return;
        }
        with(|ui| unsafe {
            let old = std::mem::replace(&mut ui.panel_brush, CreateSolidBrush(color(theme.panel)));
            let _ = DeleteObject(old.into());
        });
        crate::window::redraw_all();
    }

    /// `percent` of `a` over `b`, like CSS `color-mix`.
    fn mix(a: u32, b: u32, percent: u32) -> u32 {
        let channel = |shift: u32| {
            let (a, b) = ((a >> shift) & 0xff, (b >> shift) & 0xff);
            ((a * percent + b * (100 - percent) + 50) / 100) << shift
        };
        channel(16) | channel(8) | channel(0)
    }

    fn color(rgb: u32) -> COLORREF {
        COLORREF(((rgb >> 16) & 0xff) | (rgb & 0xff00) | ((rgb & 0xff) << 16))
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Hit {
        None,
        Empty,
        Address,
        Tab(usize),
        Settings,
        Minimize,
        Maximize,
        Close,
    }

    /// The address box also finds in the page, and searches the history, bookmarks
    /// and downloads (see `lists`).
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Mode {
        Address,
        Find,
        List(crate::lists::Kind),
    }

    struct Ui {
        hwnd: HWND,
        edit: HWND,
        width: i32,
        dpi: u32,
        address_font: HFONT,
        address_height: i32,
        tab_font: HFONT,
        toast_font: HFONT,
        panel_brush: HBRUSH,
        tabs: Vec<TabDto>,
        tab_rects: Vec<RECT>,
        scroll: i32,
        reveal_active: bool,
        active_id: Option<u64>,
        address_tab: Option<u64>,
        focused: bool,
        hover: Hit,
        pressed: Hit,
        tracking: bool,
        toast: Option<String>,
        /// The loading line: since when the active page loads (and which tab), and
        /// since when it has finished, while the line fills and goes.
        load_started: Option<(u64, std::time::Instant)>,
        load_done: Option<std::time::Instant>,
        last_click: Option<(i32, i32, i32)>,
        /// A pressed tab: its id, where the press started, and whether it is being dragged.
        drag: Option<(u64, POINT, bool)>,
        /// The dragged tab left the window and went to picture-in-picture, which
        /// follows the pointer until the button is let go.
        torn: bool,
        /// Where the split's tabs are drawn together, as last painted.
        group: Option<RECT>,
        /// The last press on a tab: when, and which tab, to notice a double-click.
        last_tab_click: Option<(i32, u64)>,
        /// What the address box is for right now.
        mode: Mode,
        /// "3/12" while finding in the page.
        find_label: Option<String>,
        /// Where each tab's dot and sound mark are, for tabs playing sound or muted.
        sound_rects: Vec<Option<SoundZones>>,
        /// Smooth shapes, drawn once at 4x and scaled down (see `cached`).
        shapes: Vec<(Shape, HBITMAP)>,
    }

    impl Ui {
        /// Drops the cached shapes after the display scale changed.
        fn clear_shapes(&mut self) {
            for (_, bitmap) in self.shapes.drain(..) {
                unsafe {
                    let _ = DeleteObject(bitmap.into());
                }
            }
        }
    }

    struct Layout {
        pill: RECT,
        tabs: RECT,
        settings: RECT,
        controls: [RECT; 3],
        narrow: bool,
    }

    /// Runs `f` on the toolbar state. Returns `None` while the state is already in use,
    /// so a message that arrives re-entrantly is skipped instead of panicking.
    fn with<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        UI.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
    }

    fn px(dpi: u32, value: f64) -> i32 {
        (value * f64::from(dpi) / 96.0).round() as i32
    }

    fn layout(width: i32, dpi: u32) -> Layout {
        let s = |value: f64| px(dpi, value);
        let narrow = f64::from(width) * 96.0 / f64::from(dpi) <= 760.0;
        let right = width - s(10.0);
        let control = |index: i32| RECT {
            left: right - s(28.0) * (3 - index),
            top: s(14.0),
            right: right - s(28.0) * (2 - index),
            bottom: s(42.0),
        };
        let controls = [control(0), control(1), control(2)];
        let settings = RECT {
            left: controls[0].left - s(40.0),
            top: s(10.0),
            right: controls[0].left - s(4.0),
            bottom: s(46.0),
        };
        let tabs_right = settings.left - s(6.0);
        let basis = s(if narrow { 240.0 } else { 380.0 });
        let room = tabs_right - s(6.0 + 8.0 + 48.0 + 90.0);
        let pill_width = basis.min(room).max(s(120.0));
        let pill = RECT {
            left: s(6.0),
            top: s(9.0),
            right: s(6.0) + pill_width,
            bottom: s(47.0),
        };
        // Tabs follow the address box; the strip ends 48 px before the settings icon, so
        // that much empty top bar is always left for double-clicking a new tab.
        let tabs_left = pill.right + s(8.0);
        let tabs = RECT {
            left: tabs_left,
            top: 0,
            right: (tabs_right - s(48.0)).max(tabs_left),
            bottom: s(HEIGHT),
        };
        Layout {
            pill,
            tabs,
            settings,
            controls,
            narrow,
        }
    }

    /// What shows at the end of the address box: the matches while finding, otherwise
    /// the active tab's zoom (none at 100%).
    fn zoom_label(ui: &Ui) -> Option<String> {
        match ui.mode {
            Mode::Find => ui.find_label.clone(),
            Mode::List(_) => None,
            Mode::Address => {
                let percent = ui.tabs.iter().find(|tab| tab.active)?.zoom_percent;
                (percent != 100).then(|| format!("{percent}%"))
            }
        }
    }

    /// Whether `x`, `y` is on the match count while finding: a click there goes to the
    /// next match (with Shift, the previous one), and the wheel steps through them.
    fn on_find_label(ui: &Ui, x: i32, y: i32) -> bool {
        if ui.mode != Mode::Find || ui.find_label.is_none() {
            return false;
        }
        let pill = layout(ui.width, ui.dpi).pill;
        let right = pill.right - px(ui.dpi, 13.0);
        inside(
            &RECT {
                left: right - zoom_room(ui),
                right,
                ..pill
            },
            x,
            y,
        )
    }

    /// The room that label takes at the end of the address box.
    fn zoom_room(ui: &Ui) -> i32 {
        match zoom_label(ui) {
            Some(_) if ui.mode == Mode::Find => px(ui.dpi, 56.0),
            Some(_) => px(ui.dpi, 40.0),
            None => 0,
        }
    }

    fn inside(rect: &RECT, x: i32, y: i32) -> bool {
        x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
    }

    /// The room a tab's sound bars take after its dot, at 100% scale.
    const SOUND_WIDTH: f64 = 19.0;

    /// Where a tab's sound controls are: its dot plays or pauses (while it has sound to
    /// pause), the small bar turns the sound down and the big bar turns it up.
    #[derive(Clone, Copy)]
    pub struct SoundZones {
        dot: Option<RECT>,
        down: RECT,
        up: RECT,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum SoundHit {
        Play,
        Down,
        Up,
    }

    impl SoundZones {
        fn hit(&self, x: i32, y: i32) -> Option<SoundHit> {
            if self.dot.is_some_and(|dot| inside(&dot, x, y)) {
                Some(SoundHit::Play)
            } else if inside(&self.down, x, y) {
                Some(SoundHit::Down)
            } else if inside(&self.up, x, y) {
                Some(SoundHit::Up)
            } else {
                None
            }
        }
    }

    /// What a click on a tab's sound controls does: left plays, pauses or changes the
    /// volume; right mutes or unmutes.
    fn sound_click(id: u64, hit: SoundHit, right: bool) {
        browser::run(match (right, hit) {
            (true, _) => Action::ToggleMute(Some(id)),
            (false, SoundHit::Play) => Action::TogglePlay(id),
            (false, SoundHit::Down) => Action::Volume(id, -0.1),
            (false, SoundHit::Up) => Action::Volume(id, 0.1),
        });
    }

    /// A tab's dot: filled, hollow while loading, or half its size while its sound is
    /// paused.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_dot(
        ui: &mut Ui,
        dc: HDC,
        tab: &TabDto,
        center_x: i32,
        center_y: i32,
        dot: u32,
        behind: u32,
        dpi: u32,
    ) {
        let s = |value: f64| px(dpi, value);
        if tab.paused {
            // An odd size, so it sits centred in the ring like the full dot.
            circle(ui, dc, center_x, center_y, s(4.0) | 1, dot, None, behind);
            return;
        }
        let outline = tab.loading.then_some((dot, s(1.5).max(1)));
        let inner = if tab.loading { behind } else { dot };
        circle(ui, dc, center_x, center_y, s(7.0), inner, outline, behind);
    }

    /// A tab's sound bars after its dot: full while it plays, faded while paused or
    /// muted, struck through when muted. Returns where its controls are within `area`.
    unsafe fn draw_sound(
        dc: HDC,
        tab: &TabDto,
        center_x: i32,
        area: RECT,
        dot: u32,
        dpi: u32,
    ) -> SoundZones {
        let palette = palette();
        let s = |value: f64| px(dpi, value);
        let center_y = (area.top + area.bottom) / 2;
        // Clear of the ring an active or isolated tab's dot has (13 px across).
        let left = center_x + s(10.0);
        let bars = if tab.muted || (tab.paused && !tab.audible) {
            palette.faint
        } else {
            dot
        };
        let brush = CreateSolidBrush(color(bars));
        for (offset, height) in [(0.0, 6.0), (6.0, 10.0)] {
            let bar = RECT {
                left: left + s(offset),
                right: left + s(offset) + s(2.0).max(1),
                top: center_y - s(height) / 2,
                bottom: center_y + s(height) / 2,
            };
            FillRect(dc, &bar, brush);
        }
        let _ = DeleteObject(brush.into());
        if tab.muted {
            let pen = CreatePen(PS_SOLID, s(1.5).max(1), color(palette.muted));
            let previous = SelectObject(dc, pen.into());
            let _ = MoveToEx(dc, left - s(1.0), center_y + s(6.0), None);
            let _ = LineTo(dc, left + s(9.0), center_y - s(6.0));
            SelectObject(dc, previous);
            let _ = DeleteObject(pen.into());
        }
        SoundZones {
            dot: (tab.audible || tab.paused).then_some(RECT {
                right: left - s(2.0),
                ..area
            }),
            down: RECT {
                left: left - s(2.0),
                right: left + s(4.0),
                ..area
            },
            up: RECT {
                left: left + s(4.0),
                right: left + s(SOUND_WIDTH) - s(3.0),
                ..area
            },
        }
    }

    fn hit_at(ui: &Ui, x: i32, y: i32) -> Hit {
        let layout = layout(ui.width, ui.dpi);
        let [minimize, maximize, close] = &layout.controls;
        if inside(minimize, x, y) {
            Hit::Minimize
        } else if inside(maximize, x, y) {
            Hit::Maximize
        } else if inside(close, x, y) {
            Hit::Close
        } else if inside(&layout.settings, x, y) {
            Hit::Settings
        } else if inside(&layout.pill, x, y) {
            Hit::Address
        } else if x >= layout.tabs.left && x < layout.tabs.right {
            ui.tab_rects
                .iter()
                .position(|rect| inside(rect, x, y))
                .map_or(Hit::Empty, Hit::Tab)
        } else {
            Hit::Empty
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn hwnd_of(handle: &AtomicIsize) -> Option<HWND> {
        let value = handle.load(Ordering::Acquire);
        (value != 0).then_some(HWND(value as *mut _))
    }

    fn post(message: u32) {
        if let Some(hwnd) = hwnd_of(&TOOLBAR) {
            unsafe {
                let _ = PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Shows the current tabs and address.
    pub fn refresh() {
        post(WM_TABS);
        crate::recovery::changed();
        crate::pip::repaint();
        crate::glance::repaint();
    }

    /// Draws the tab or history list: rows like tabs (dot and title, the site muted at
    /// the end), the marked row on the active tab's plate.
    pub fn paint_panel(
        dc: HDC,
        rect: RECT,
        rows: &[crate::panel::Row],
        highlight: Option<usize>,
        empty: &str,
        dpi: u32,
    ) {
        let palette = palette();
        let s = |value: f64| px(dpi, value);
        let row_height = s(f64::from(crate::panel::ROW));
        let pad = s(f64::from(crate::panel::PAD));
        unsafe {
            let brush = CreateSolidBrush(color(palette.panel));
            FillRect(dc, &rect, brush);
            let _ = DeleteObject(brush.into());
            let border = CreateSolidBrush(color(palette.stroke()));
            FrameRect(dc, &rect, border);
            let _ = DeleteObject(border.into());
        }
        with(|ui| unsafe {
            let previous = SelectObject(dc, ui.tab_font.into());
            SetBkMode(dc, TRANSPARENT);
            if rows.is_empty() && !empty.is_empty() {
                let line = RECT {
                    left: rect.left + s(14.0),
                    right: rect.right - s(14.0),
                    top: rect.top + pad,
                    bottom: rect.top + pad + row_height,
                };
                text(dc, empty, line, palette.faint);
            }
            for (index, row) in rows.iter().enumerate() {
                let top = rect.top + pad + index as i32 * row_height;
                let line = RECT {
                    left: rect.left + pad,
                    right: rect.right - pad,
                    top,
                    bottom: top + row_height,
                };
                let marked = highlight == Some(index);
                let background = if marked {
                    let outline = palette.contrast.then(|| (palette.ink, s(1.0).max(1)));
                    rounded(
                        ui,
                        dc,
                        line,
                        s(9.0),
                        palette.raised(),
                        outline,
                        palette.panel,
                    );
                    palette.raised()
                } else {
                    palette.panel
                };
                let center_y = (line.top + line.bottom) / 2;
                let mut left = line.left + s(10.0);
                if let Some(live) = row.dot {
                    let dot = if marked {
                        palette.ink
                    } else if live {
                        palette.faint
                    } else {
                        mix(palette.faint, background, 35)
                    };
                    circle(
                        ui,
                        dc,
                        left + s(3.5),
                        center_y,
                        s(7.0),
                        dot,
                        None,
                        background,
                    );
                    left += s(15.0);
                }
                let mut title = RECT {
                    left,
                    right: line.right - s(10.0),
                    ..line
                };
                if !row.detail.is_empty() {
                    let width = text_width(dc, &row.detail).min((title.right - title.left) / 3);
                    let detail = RECT {
                        left: title.right - width,
                        ..title
                    };
                    text(dc, &row.detail, detail, palette.faint);
                    title.right = detail.left - s(10.0);
                }
                let ink = if marked { palette.ink } else { palette.muted };
                text(dc, &row.title, title, ink);
            }
            SelectObject(dc, previous);
        });
    }

    /// Draws the picture-in-picture window's strip like the active tab: its dot (hollow
    /// while loading) and title, which hides when the window is too narrow for it, and
    /// the toolbar's loading line along its bottom. Returns whether the page loads (the
    /// line then moves).
    pub fn paint_pip_strip(dc: HDC, strip: RECT, label_text: Option<String>, dpi: u32) -> bool {
        let id = crate::browser::pip_tab().unwrap_or(u64::MAX);
        paint_tab_strip(dc, strip, id, label_text, dpi, true);
        let loading =
            state::with(|browser| browser.tab(id).is_some_and(|tab| tab.loading)).unwrap_or(false);
        let started = loading.then(|| PIP_LOAD.get().unwrap_or_else(std::time::Instant::now));
        PIP_LOAD.set(started);
        if let Some(started) = started {
            let progress = load_progress(started.elapsed().as_secs_f64());
            let width = f64::from(strip.right - strip.left);
            let line = RECT {
                top: strip.bottom - px(dpi, 2.0).max(2),
                right: strip.left + (width * progress) as i32,
                ..strip
            };
            unsafe { fill(dc, line, palette().ink) };
        }
        loading
    }

    /// How far the loading line goes after `seconds`: it eases towards 80% (pages do
    /// not say how far along they are).
    fn load_progress(seconds: f64) -> f64 {
        0.1 + 0.7 * (1.0 - (-seconds / 2.0).exp())
    }

    /// A strip showing a tab like the active one in the toolbar: dot, sound and title.
    /// `pip` marks the picture-in-picture strip, whose sound controls are clickable.
    pub fn paint_tab_strip(
        dc: HDC,
        strip: RECT,
        id: u64,
        label_text: Option<String>,
        dpi: u32,
        pip: bool,
    ) {
        let palette = palette();
        let background = palette.active_tab;
        let s = |value: f64| px(dpi, value);
        let tab = state::with(|browser| {
            browser
                .tabs
                .iter()
                .find(|tab| tab.id == id)
                .map(|tab| tab.dto())
        })
        .flatten();
        unsafe {
            let brush = CreateSolidBrush(color(background));
            FillRect(dc, &strip, brush);
            let _ = DeleteObject(brush.into());
        }
        if pip {
            PIP_SOUND.set(None);
        }
        let Some(tab) = tab else {
            return;
        };
        with(|ui| unsafe {
            let center_x = strip.left + s(14.0) + s(3.5);
            let center_y = (strip.top + strip.bottom) / 2;
            let halo = mix(palette.ink, background, 16);
            circle(ui, dc, center_x, center_y, s(13.0), halo, None, background);
            if tab.isolated {
                let ring = Some((palette.ink, s(1.0).max(1)));
                circle(ui, dc, center_x, center_y, s(13.0), halo, ring, background);
            }
            draw_dot(ui, dc, &tab, center_x, center_y, palette.ink, halo, dpi);
            let sound = tab.audible || tab.muted || tab.paused;
            let zones = sound.then(|| draw_sound(dc, &tab, center_x, strip, palette.ink, dpi));
            if pip {
                PIP_SOUND.set(zones.map(|zones| (tab.id, zones)));
            }
            let label = RECT {
                left: strip.left + s(29.0) + if sound { s(SOUND_WIDTH) } else { 0 },
                right: strip.right - s(14.0),
                ..strip
            };
            if label.right - label.left >= s(40.0) {
                let previous = SelectObject(dc, ui.tab_font.into());
                SetBkMode(dc, TRANSPARENT);
                let title = label_text.as_deref().unwrap_or(tab_title(&tab));
                text(dc, title, label, palette.ink);
                SelectObject(dc, previous);
            }
        });
    }

    /// Where the picture-in-picture player's controls are.
    #[derive(Clone, Copy, Default)]
    pub struct PlayerZones {
        pub play: RECT,
        pub previous: RECT,
        pub next: RECT,
        pub progress: RECT,
        pub slider: RECT,
        pub label: RECT,
    }

    /// A time as the player shows it: 3:07, or 1:02:09.
    fn clock(seconds: f64) -> String {
        let total = seconds.max(0.0) as u64;
        let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);
        if hours > 0 {
            format!("{hours}:{minutes:02}:{seconds:02}")
        } else {
            format!("{minutes}:{seconds:02}")
        }
    }

    /// What the picture-in-picture player shows besides the tab.
    pub struct PlayerView<'a> {
        pub volume: Option<u32>,
        pub now: Option<&'a crate::privacy::NowPlaying>,
        /// Where the progress bar is being dragged to (0 to 1).
        pub seeking: Option<f64>,
    }

    /// Draws the picture-in-picture player shown instead of a page with sound when the
    /// window is short (the strip above it shows the title): the artist and the site,
    /// a progress bar that seeks, previous / play or pause / next (previous and next when the page
    /// has them), the volume as a slider, and the level (or "Muted"), which mutes when
    /// clicked.
    pub fn paint_pip_player(dc: HDC, area: RECT, view: PlayerView, dpi: u32) -> PlayerZones {
        let palette = palette();
        let s = |value: f64| px(dpi, value);
        let background = palette.shell;
        let tab = state::with(|browser| {
            let id = browser.pip?;
            browser
                .tabs
                .iter()
                .find(|tab| tab.id == id)
                .map(|tab| tab.dto())
        })
        .flatten();
        let Some(tab) = tab else {
            return PlayerZones::default();
        };
        let now = view.now.cloned().unwrap_or_default();
        with(|ui| unsafe {
            SetBkMode(dc, TRANSPARENT);
            let pad = s(10.0);
            let left = area.left + pad;
            let right = area.right - pad;
            let column = |top: i32, height: i32| RECT {
                left,
                right,
                top,
                bottom: top + height,
            };
            let top = (area.top + area.bottom) / 2 - s(42.0);

            // The artist and the site.
            let site = url::Url::parse(&tab.url)
                .ok()
                .and_then(|url| {
                    url.host_str()
                        .map(|host| host.trim_start_matches("www.").to_owned())
                })
                .unwrap_or_default();
            let subtitle = [now.artist.trim(), site.as_str()]
                .iter()
                .filter(|part| !part.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join("  \u{b7}  ");
            let previous_font = SelectObject(dc, ui.toast_font.into());
            text(dc, &subtitle, column(top, s(16.0)), palette.muted);

            // The progress bar, with the time played and the length.
            let row = top + s(34.0);
            let mut progress = RECT::default();
            match (now.position, now.duration) {
                (Some(position), Some(duration)) if duration > 0.0 => {
                    let fraction = view.seeking.unwrap_or(position / duration).clamp(0.0, 1.0);
                    let times = s(42.0);
                    let played = RECT {
                        right: left + times,
                        ..column(row - s(8.0), s(16.0))
                    };
                    let length = RECT {
                        left: right - times,
                        ..column(row - s(8.0), s(16.0))
                    };
                    text(dc, &clock(fraction * duration), played, palette.muted);
                    let mut length_text = wide(&clock(duration));
                    let mut length_rect = length;
                    SetTextColor(dc, color(palette.muted));
                    DrawTextW(
                        dc,
                        &mut length_text,
                        &mut length_rect,
                        DT_SINGLELINE | DT_VCENTER | DT_RIGHT | DT_NOPREFIX,
                    );
                    let track = RECT {
                        left: played.right + s(4.0),
                        right: length.left - s(4.0),
                        top: row - s(2.0),
                        bottom: row + s(2.0),
                    };
                    if track.right > track.left {
                        rounded(ui, dc, track, s(2.0), palette.active_tab, None, background);
                        let to = track.left + ((track.right - track.left) as f64 * fraction) as i32;
                        let filled = RECT {
                            right: to.max(track.left + s(4.0)),
                            ..track
                        };
                        rounded(ui, dc, filled, s(2.0), palette.ink, None, background);
                        circle(ui, dc, to, row, s(10.0), palette.ink, None, background);
                        progress = RECT {
                            top: row - s(9.0),
                            bottom: row + s(9.0),
                            ..track
                        };
                    }
                }
                (Some(_), None) => {
                    text(dc, "Live", column(row - s(8.0), s(16.0)), palette.muted);
                }
                _ => {}
            }
            SelectObject(dc, previous_font);

            // Previous, play or pause, next. Previous and next keep their places (so
            // play does not move under the pointer), dimmed when the page has none.
            let center_y = top + s(69.0);
            let ink = color(palette.ink);
            let dim = color(palette.faint);
            let brush = CreateSolidBrush(ink);
            let dim_brush = CreateSolidBrush(dim);
            let pen = CreatePen(PS_SOLID, 1, ink);
            let dim_pen = CreatePen(PS_SOLID, 1, dim);
            let previous_pen = SelectObject(dc, pen.into());
            let previous_brush = SelectObject(dc, brush.into());
            // A triangle pointing right (or left), `size` tall, centred on `x`.
            let triangle = |x: i32, size: i32, forward: bool| {
                let (back, tip) = if forward {
                    (x - size / 2, x + size / 2)
                } else {
                    (x + size / 2, x - size / 2)
                };
                let _ = Polygon(
                    dc,
                    &[
                        POINT {
                            x: back,
                            y: center_y - size / 2,
                        },
                        POINT {
                            x: tip,
                            y: center_y,
                        },
                        POINT {
                            x: back,
                            y: center_y + size / 2,
                        },
                    ],
                );
            };
            let bar = |x: i32, brush: HBRUSH| {
                let rect = RECT {
                    left: x,
                    right: x + s(2.5),
                    top: center_y - s(5.5),
                    bottom: center_y + s(5.5),
                };
                FillRect(dc, &rect, brush);
            };
            let zone = |x: i32, size: i32| RECT {
                left: x - size / 2,
                right: x + size / 2,
                top: center_y - size / 2,
                bottom: center_y + size / 2,
            };
            // Draws previous or next in its color; its zone only when the page has it.
            let skip = |center: i32, forward: bool, offered: bool| {
                let brush = if offered { brush } else { dim_brush };
                SelectObject(dc, if offered { pen } else { dim_pen }.into());
                SelectObject(dc, brush.into());
                if forward {
                    triangle(center - s(1.0), s(11.0), true);
                    bar(center + s(4.0), brush);
                } else {
                    bar(center - s(6.0), brush);
                    triangle(center + s(1.0), s(11.0), false);
                }
                SelectObject(dc, pen.into());
                SelectObject(dc, brush.into());
                if offered {
                    zone(center, s(26.0))
                } else {
                    RECT::default()
                }
            };
            let first = left + s(13.0);
            let previous = skip(first, false, now.handles("previoustrack"));
            let size = s(30.0);
            let center_x = first + s(16.0) + size / 2;
            SelectObject(dc, brush.into());
            circle(
                ui,
                dc,
                center_x,
                center_y,
                size,
                palette.active_tab,
                None,
                background,
            );
            SelectObject(dc, brush.into());
            let paused = view.now.map_or(tab.paused, |now| !now.playing);
            if paused {
                triangle(center_x + s(1.0), s(12.0), true);
            } else {
                for bar_left in [center_x - s(5.0), center_x + s(1.5)] {
                    let rect = RECT {
                        left: bar_left,
                        right: bar_left + s(3.5),
                        top: center_y - s(6.0),
                        bottom: center_y + s(6.0),
                    };
                    FillRect(dc, &rect, brush);
                }
            }
            let play = zone(center_x, size);
            let next_center = play.right + s(6.0) + s(9.0);
            let next = skip(next_center, true, now.handles("nexttrack"));
            let x = next_center + s(16.0);
            SelectObject(dc, previous_brush);
            SelectObject(dc, previous_pen);
            for object in [pen, dim_pen] {
                let _ = DeleteObject(object.into());
            }
            for object in [brush, dim_brush] {
                let _ = DeleteObject(object.into());
            }

            // The level, or "Muted", and the volume slider.
            let label = RECT {
                left: right - s(46.0),
                right,
                top: center_y - s(12.0),
                bottom: center_y + s(12.0),
            };
            let previous_font = SelectObject(dc, ui.tab_font.into());
            let level = if tab.muted {
                "Muted".to_owned()
            } else {
                view.volume
                    .map_or_else(|| "\u{2026}".to_owned(), |volume| format!("{volume}%"))
            };
            let level_ink = if tab.muted {
                palette.faint
            } else {
                palette.muted
            };
            text(dc, &level, label, level_ink);
            SelectObject(dc, previous_font);
            let track = RECT {
                left: x + s(12.0),
                right: label.left - s(10.0),
                top: center_y - s(2.0),
                bottom: center_y + s(2.0),
            };
            if track.right - track.left > s(24.0) {
                let ink = if tab.muted {
                    palette.faint
                } else {
                    palette.ink
                };
                rounded(ui, dc, track, s(2.0), palette.active_tab, None, background);
                if let Some(volume) = view.volume {
                    let filled_to =
                        track.left + (track.right - track.left) * volume.min(100) as i32 / 100;
                    let filled = RECT {
                        right: filled_to.max(track.left + s(4.0)),
                        ..track
                    };
                    rounded(ui, dc, filled, s(2.0), ink, None, background);
                    circle(ui, dc, filled_to, center_y, s(12.0), ink, None, background);
                }
            }
            PlayerZones {
                play,
                previous,
                next,
                progress,
                slider: RECT {
                    top: center_y - s(12.0),
                    bottom: center_y + s(12.0),
                    left: track.left - s(6.0),
                    right: track.right + s(6.0),
                },
                label,
            }
        })
        .unwrap_or_default()
    }

    /// Whether a point in the picture-in-picture window is on its sound controls.
    pub fn pip_sound_at(x: i32, y: i32) -> bool {
        PIP_SOUND
            .get()
            .is_some_and(|(_, zones)| zones.hit(x, y).is_some())
    }

    /// A click in the picture-in-picture window, on its sound controls if there.
    pub fn pip_sound_click(x: i32, y: i32, right: bool) {
        if let Some((id, zones)) = PIP_SOUND.get() {
            if let Some(hit) = zones.hit(x, y) {
                sound_click(id, hit, right);
            }
        }
    }

    /// Shows a short message in the toolbar.
    pub fn toast(message: &str) {
        PENDING_TOAST.with(|pending| *pending.borrow_mut() = Some(message.to_owned()));
        post(WM_TOAST);
    }

    /// Turns the address box into a find field for the active page.
    pub fn start_find() {
        post_with(WM_MODE, 1);
    }

    /// Turns the address box into a search through the history, bookmarks or
    /// downloads.
    pub fn start_list(kind: crate::lists::Kind) {
        post_with(
            WM_MODE,
            match kind {
                crate::lists::Kind::Bookmarks => 3,
                crate::lists::Kind::Downloads => 4,
                _ => 2,
            },
        );
    }

    /// Turns the address box back after a list entry was opened with the mouse.
    pub fn leave_list() {
        unsafe {
            leave_mode();
        }
    }

    fn post_with(message: u32, value: usize) {
        if let Some(toolbar) = hwnd_of(&TOOLBAR) {
            unsafe {
                let _ = PostMessageW(Some(toolbar), message, WPARAM(value), LPARAM(0));
            }
        }
    }

    /// Shows how many matches finding found ("3/12"), or nothing.
    pub fn set_find_label(label: Option<String>) {
        let changed = with(|ui| {
            let changed = ui.find_label != label;
            ui.find_label = label;
            changed
        });
        if changed == Some(true) {
            unsafe {
                place_edit();
                if let Some(toolbar) = hwnd_of(&TOOLBAR) {
                    invalidate(toolbar);
                }
            }
        }
    }

    /// The address box on the screen, for the history list under it.
    pub fn address_screen_rect() -> RECT {
        let Some((pill, toolbar)) = with(|ui| (layout(ui.width, ui.dpi).pill, ui.hwnd)) else {
            return RECT::default();
        };
        let mut corners = [
            POINT {
                x: pill.left,
                y: pill.top,
            },
            POINT {
                x: pill.right,
                y: pill.bottom,
            },
        ];
        unsafe {
            for corner in &mut corners {
                let _ = ClientToScreen(toolbar, corner);
            }
        }
        RECT {
            left: corners[0].x,
            top: corners[0].y,
            right: corners[1].x,
            bottom: corners[1].y,
        }
    }

    /// Moves keyboard focus to the address box and selects its text.
    pub fn focus_address() {
        post(WM_FOCUS_ADDRESS);
    }

    /// Opens the settings menu under its icon.
    pub fn show_settings() {
        post(WM_SETTINGS);
    }

    /// Hides the toolbar while a page is fullscreen.
    pub fn set_visible(visible: bool) {
        if let Some(hwnd) = hwnd_of(&TOOLBAR) {
            unsafe {
                let _ = ShowWindowAsync(hwnd, if visible { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }

    /// What a screen reader sees of the toolbar (see `uia`): the tab strip's area, then
    /// each part with its name, state and place on screen. Empty while the toolbar is
    /// busy (a re-entrant call).
    pub fn accessible() -> (RECT, Vec<crate::uia::Item>) {
        use crate::uia::{Item, Part};
        with(|ui| unsafe {
            let mut origin = POINT::default();
            let _ = ClientToScreen(ui.hwnd, &mut origin);
            let screen = |rect: &RECT| RECT {
                left: rect.left + origin.x,
                top: rect.top + origin.y,
                right: rect.right + origin.x,
                bottom: rect.bottom + origin.y,
            };
            let layout = layout(ui.width, ui.dpi);
            let mut items: Vec<Item> = ui
                .tabs
                .iter()
                .zip(&ui.tab_rects)
                .map(|(tab, rect)| {
                    let mut status = Vec::new();
                    if tab.loading {
                        status.push("loading");
                    }
                    if tab.sleeping {
                        status.push("asleep");
                    }
                    if tab.audible && !tab.muted {
                        status.push("playing sound");
                    }
                    if tab.muted {
                        status.push("muted");
                    }
                    if tab.isolated {
                        status.push("isolated");
                    }
                    if tab.paired {
                        status.push("split");
                    }
                    Item {
                        part: Part::Tab(tab.id),
                        name: tab_title(tab).to_owned(),
                        status: status.join(", "),
                        rect: screen(rect),
                        selected: tab.active,
                        offscreen: rect.right <= layout.tabs.left || rect.left >= layout.tabs.right,
                    }
                })
                .collect();
            let maximized = IsZoomed(crate::window::hwnd()).as_bool();
            for (part, name, rect) in [
                (Part::Settings, "Settings", &layout.settings),
                (Part::Minimize, "Minimize", &layout.controls[0]),
                (
                    Part::Maximize,
                    if maximized { "Restore" } else { "Maximize" },
                    &layout.controls[1],
                ),
                (Part::Close, "Close", &layout.controls[2]),
            ] {
                items.push(Item {
                    part,
                    name: name.to_owned(),
                    status: String::new(),
                    rect: screen(rect),
                    selected: false,
                    offscreen: false,
                });
            }
            (screen(&layout.tabs), items)
        })
        .unwrap_or_default()
    }

    /// The toolbar height in physical pixels at the window's display scale.
    pub fn height_px() -> i32 {
        hwnd_of(&ROOT).map_or(56, |root| px(unsafe { GetDpiForWindow(root) }, HEIGHT))
    }

    fn shell() -> u32 {
        palette().shell
    }

    /// The window color behind the toolbar, which is all an empty tab shows.
    /// The notes' font and colours: font, ink, panel, border, and a panel brush.
    pub fn notes_style() -> Option<(HFONT, COLORREF, COLORREF, COLORREF, HBRUSH)> {
        let palette = palette();
        with(|ui| {
            (
                ui.address_font,
                color(palette.ink),
                color(palette.panel),
                color(palette.stroke()),
                ui.panel_brush,
            )
        })
    }

    pub fn background() -> COLORREF {
        color(shell())
    }

    /// The line between split pages, like the toolbar's bottom edge.
    pub fn line_color() -> COLORREF {
        color(palette().stroke())
    }

    /// The frame around the focused page of a split.
    pub fn focus_color() -> COLORREF {
        let palette = palette();
        color(mix(palette.ink, palette.shell, 45))
    }

    /// The drop preview's colour (drawn see-through): a middle gray that shows over both
    /// light and dark pages.
    pub fn preview_color() -> COLORREF {
        let palette = palette();
        color(mix(palette.ink, palette.shell, 50))
    }

    /// What a new tab view shows before its page paints.
    pub fn view_background() -> COREWEBVIEW2_COLOR {
        let rgb = shell();
        COREWEBVIEW2_COLOR {
            A: 255,
            R: (rgb >> 16) as u8,
            G: (rgb >> 8) as u8,
            B: rgb as u8,
        }
    }

    /// Keeps the toolbar as wide as the window.
    pub fn resize() {
        let (Some(hwnd), Some(root)) = (hwnd_of(&TOOLBAR), hwnd_of(&ROOT)) else {
            return;
        };
        unsafe {
            let mut client = RECT::default();
            if GetClientRect(root, &mut client).is_err() {
                return;
            }
            let height = px(GetDpiForWindow(hwnd), HEIGHT);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                client.right,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Creates the toolbar inside the main window.
    pub fn create(root: HWND) -> Result<(), String> {
        THEME.set(read_theme());
        unsafe {
            let instance = HINSTANCE(
                GetModuleHandleW(None)
                    .map_err(|error| format!("Could not read the module handle: {error}"))?
                    .0,
            );
            let class = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(toolbar_proc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: w!("FermataToolbar"),
                ..Default::default()
            };
            RegisterClassW(&class);

            let dpi = GetDpiForWindow(root);
            let mut client = RECT::default();
            let _ = GetClientRect(root, &mut client);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("FermataToolbar"),
                w!(""),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                0,
                0,
                client.right,
                px(dpi, HEIGHT),
                Some(root),
                None,
                Some(instance),
                None,
            )
            .map_err(|error| format!("Could not create the toolbar: {error}"))?;
            let edit = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("EDIT"),
                w!(""),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                0,
                0,
                Some(hwnd),
                None,
                Some(instance),
                None,
            )
            .map_err(|error| format!("Could not create the address box: {error}"))?;
            EDIT_PROC.store(
                SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize),
                Ordering::Release,
            );

            let ui = Ui {
                hwnd,
                edit,
                width: client.right,
                dpi,
                address_font: HFONT::default(),
                address_height: 0,
                tab_font: HFONT::default(),
                toast_font: HFONT::default(),
                panel_brush: CreateSolidBrush(color(palette().panel)),
                tabs: Vec::new(),
                tab_rects: Vec::new(),
                scroll: 0,
                reveal_active: false,
                active_id: None,
                address_tab: None,
                focused: false,
                hover: Hit::None,
                pressed: Hit::None,
                tracking: false,
                toast: None,
                load_started: None,
                load_done: None,
                last_click: None,
                drag: None,
                torn: false,
                group: None,
                last_tab_click: None,
                mode: Mode::Address,
                find_label: None,
                sound_rects: Vec::new(),
                shapes: Vec::new(),
            };
            UI.with(|cell| *cell.borrow_mut() = Some(ui));
            TOOLBAR.store(hwnd.0 as isize, Ordering::Release);
            ROOT.store(root.0 as isize, Ordering::Release);

            apply_fonts();
            let cue = HSTRING::from("Search");
            SendMessageW(
                edit,
                EM_SETCUEBANNER,
                Some(WPARAM(1)),
                Some(LPARAM(cue.as_ptr() as isize)),
            );
        }
        Ok(())
    }

    unsafe fn font(dpi: u32, size: f64, weight: u32) -> HFONT {
        CreateFontW(
            -px(dpi, size),
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        )
    }

    /// Creates the fonts for the current DPI and hands the address font to the edit box.
    unsafe fn apply_fonts() {
        let Some((edit, address_font)) = with(|ui| {
            for old in [ui.address_font, ui.tab_font, ui.toast_font] {
                if !old.is_invalid() {
                    let _ = DeleteObject(old.into());
                }
            }
            ui.address_font = font(ui.dpi, 14.56, FW_NORMAL.0);
            ui.tab_font = font(ui.dpi, 13.0, FW_SEMIBOLD.0);
            ui.toast_font = font(ui.dpi, 11.0, FW_NORMAL.0);
            let dc = GetDC(Some(ui.hwnd));
            let previous = SelectObject(dc, ui.address_font.into());
            let mut metrics = TEXTMETRICW::default();
            let _ = GetTextMetricsW(dc, &mut metrics);
            SelectObject(dc, previous);
            ReleaseDC(Some(ui.hwnd), dc);
            ui.address_height = metrics.tmHeight;
            (ui.edit, ui.address_font)
        }) else {
            return;
        };
        SendMessageW(
            edit,
            WM_SETFONT,
            Some(WPARAM(address_font.0 as usize)),
            Some(LPARAM(1)),
        );
        SendMessageW(
            edit,
            EM_SETMARGINS,
            Some(WPARAM((EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize)),
            Some(LPARAM(0)),
        );
        place_edit();
    }

    /// Centers the edit box inside the address pill.
    unsafe fn place_edit() {
        let Some((edit, rect)) = with(|ui| {
            let pill = layout(ui.width, ui.dpi).pill;
            let inset = px(ui.dpi, 13.0);
            let top = (pill.top + pill.bottom - ui.address_height) / 2;
            let rect = RECT {
                left: pill.left + inset,
                top,
                right: (pill.right - inset - zoom_room(ui)).max(pill.left + inset + 1),
                bottom: top + ui.address_height,
            };
            (ui.edit, rect)
        }) else {
            return;
        };
        let _ = SetWindowPos(
            edit,
            None,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }

    unsafe fn invalidate(hwnd: HWND) {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }

    unsafe extern "system" fn toolbar_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let x = (lparam.0 & 0xffff) as u16 as i16 as i32;
        let y = ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32;
        match message {
            WM_GETOBJECT => {
                if let Some(result) = crate::uia::get_object(hwnd, wparam, lparam) {
                    return result;
                }
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                paint(hwnd);
                return LRESULT(0);
            }
            WM_SIZE => {
                with(|ui| ui.width = x.max(0));
                place_edit();
            }
            WM_NCHITTEST => {
                // The top edge resizes the window, which has no frame above the toolbar.
                let mut point = POINT { x, y };
                let _ = ScreenToClient(hwnd, &mut point);
                let dpi = GetDpiForWindow(hwnd);
                if point.y < window::resize_band(dpi)
                    && !window::is_maximized()
                    && !window::is_fullscreen()
                {
                    return LRESULT(HTTRANSPARENT as isize);
                }
                return LRESULT(HTCLIENT as isize);
            }
            WM_DPICHANGED_AFTERPARENT => {
                with(|ui| {
                    ui.dpi = GetDpiForWindow(hwnd);
                    ui.clear_shapes();
                });
                apply_fonts();
                invalidate(hwnd);
            }
            WM_CTLCOLOREDIT => {
                if let Some(brush) = with(|ui| ui.panel_brush) {
                    let palette = palette();
                    let dc = HDC(wparam.0 as *mut _);
                    SetTextColor(dc, color(palette.ink));
                    SetBkColor(dc, color(palette.panel));
                    return LRESULT(brush.0 as isize);
                }
            }
            WM_COMMAND => {
                match ((wparam.0 >> 16) & 0xffff) as u32 {
                    EN_SETFOCUS => {
                        with(|ui| ui.focused = true);
                        WARM_SENT.set(false);
                        invalidate(hwnd);
                    }
                    EN_CHANGE => {
                        if let Some((mode, edit)) = with(|ui| (ui.mode, ui.edit)) {
                            match mode {
                                Mode::Find => crate::find::search(&edit_text(edit)),
                                Mode::List(kind) => crate::lists::filter(kind, &edit_text(edit)),
                                // Only what the user types, not addresses Fermata shows.
                                Mode::Address
                                    if !SETTING_TEXT.get()
                                        && with(|ui| ui.focused).unwrap_or(false) =>
                                {
                                    crate::lists::suggest(&edit_text(edit));
                                }
                                Mode::Address => crate::lists::close_suggestions(),
                            }
                        }
                    }
                    EN_KILLFOCUS => {
                        with(|ui| ui.focused = false);
                        crate::lists::close_suggestions();
                        // Find stays, with its highlights and count, while there is
                        // something to find: Escape in the box, emptying it or another
                        // tab ends it.
                        let finding = with(|ui| (ui.mode == Mode::Find).then_some(ui.edit))
                            .flatten()
                            .is_some_and(|edit| GetWindowTextLengthW(edit) > 0);
                        if !finding {
                            leave_mode();
                            restore_address();
                        }
                        // Leaving the box without opening a page drops the warmed-up view.
                        browser::run(Action::CoolDown);
                        invalidate(hwnd);
                    }
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                mouse_move(hwnd, x, y);
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                with(|ui| {
                    ui.tracking = false;
                    ui.hover = Hit::None;
                });
                invalidate(hwnd);
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                left_down(x, y);
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                left_up(hwnd, x, y);
                return LRESULT(0);
            }
            // Right-clicking a tab's sound mark mutes or unmutes it.
            WM_RBUTTONUP => {
                let found = with(|ui| match hit_at(ui, x, y) {
                    Hit::Tab(index) => ui
                        .sound_rects
                        .get(index)
                        .copied()
                        .flatten()
                        .and_then(|zones| zones.hit(x, y))
                        .zip(ui.tabs.get(index).map(|tab| tab.id)),
                    _ => None,
                })
                .flatten();
                if let Some((hit, id)) = found {
                    sound_click(id, hit, true);
                    return LRESULT(0);
                }
                // Alt+right-click puts the tab below the active page, with Ctrl above it
                // (see Alt+click).
                if GetKeyState(VK_MENU.0 as i32) < 0 {
                    let tab = with(|ui| match hit_at(ui, x, y) {
                        Hit::Tab(index) => ui.tabs.get(index).map(|tab| tab.id),
                        _ => None,
                    })
                    .flatten();
                    let active =
                        state::with(|browser| browser.active().map(|tab| tab.id)).flatten();
                    if let (Some(id), Some(target)) = (tab, active) {
                        if id != target {
                            let before = GetKeyState(VK_CONTROL.0 as i32) < 0;
                            browser::split_beside(target, id, false, !before);
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_SETCURSOR if (lparam.0 & 0xffff) as u32 == HTCLIENT => {
                // The move cursor over a split tab, which can be dragged onto the pages.
                let mut point = POINT::default();
                if GetCursorPos(&mut point).is_ok() && ScreenToClient(hwnd, &mut point).as_bool() {
                    let grouped = with(|ui| match hit_at(ui, point.x, point.y) {
                        Hit::Tab(index) => ui.tabs.get(index).is_some_and(|tab| tab.grouped),
                        _ => false,
                    })
                    .unwrap_or(false);
                    if grouped {
                        if let Ok(cursor) = LoadCursorW(None, IDC_SIZEALL) {
                            SetCursor(Some(cursor));
                            return LRESULT(1);
                        }
                    }
                }
            }
            WM_CAPTURECHANGED => {
                // The drag was cut short, for example by a menu or Alt+Tab.
                if with(|ui| {
                    ui.torn = false;
                    ui.drag.take()
                })
                .flatten()
                .is_some()
                {
                    crate::split::show_preview(None);
                }
            }
            WM_MBUTTONDOWN => {
                let tab = with(|ui| match hit_at(ui, x, y) {
                    Hit::Tab(index) => ui.tabs.get(index).map(|tab| tab.id),
                    _ => None,
                })
                .flatten();
                if let Some(id) = tab {
                    browser::run(Action::Close(id));
                }
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xffff) as u16 as i16 as i32;
                let mut point = POINT {
                    x: (lparam.0 & 0xffff) as u16 as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32,
                };
                let _ = ScreenToClient(hwnd, &mut point);
                if with(|ui| on_find_label(ui, point.x, point.y)).unwrap_or(false) {
                    crate::find::step(delta < 0);
                    return LRESULT(0);
                }
                with(|ui| ui.scroll -= delta * px(ui.dpi, 100.0) / WHEEL_DELTA as i32);
                invalidate(hwnd);
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == LOAD_TIMER => {
                let finished = with(|ui| {
                    let over = ui
                        .load_done
                        .is_some_and(|done| done.elapsed().as_millis() > LOAD_DONE_MS);
                    if over {
                        ui.load_started = None;
                        ui.load_done = None;
                    }
                    over || ui.load_started.is_none()
                })
                .unwrap_or(true);
                if finished {
                    let _ = KillTimer(Some(hwnd), LOAD_TIMER);
                }
                invalidate(hwnd);
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TOAST_TIMER => {
                let _ = KillTimer(Some(hwnd), TOAST_TIMER);
                with(|ui| ui.toast = None);
                invalidate(hwnd);
                return LRESULT(0);
            }
            WM_TABS => {
                refresh_tabs(hwnd);
                return LRESULT(0);
            }
            WM_TOAST => {
                let text = PENDING_TOAST.with(|pending| pending.borrow_mut().take());
                if let Some(text) = text {
                    crate::uia::announce(hwnd, &text);
                    with(|ui| ui.toast = Some(text));
                    SetTimer(Some(hwnd), TOAST_TIMER, TOAST_FOR_MS, None);
                    invalidate(hwnd);
                }
                return LRESULT(0);
            }
            WM_FOCUS_ADDRESS => {
                if let Some(edit) = with(|ui| ui.edit) {
                    let _ = SetFocus(Some(edit));
                    SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                }
                return LRESULT(0);
            }
            WM_SETTINGS => {
                show_settings_menu(hwnd);
                return LRESULT(0);
            }
            WM_MODE => {
                let mode = match wparam.0 {
                    1 => Mode::Find,
                    3 => Mode::List(crate::lists::Kind::Bookmarks),
                    4 => Mode::List(crate::lists::Kind::Downloads),
                    _ => Mode::List(crate::lists::Kind::History),
                };
                enter_mode(mode);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }

    unsafe fn mouse_move(hwnd: HWND, x: i32, y: i32) {
        drag_tab();
        let Some((changed, start_tracking)) = with(|ui| {
            let hit = hit_at(ui, x, y);
            let changed = hit != ui.hover;
            ui.hover = hit;
            let start_tracking = !ui.tracking;
            ui.tracking = true;
            (changed, start_tracking)
        }) else {
            return;
        };
        if start_tracking {
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut track);
        }
        if changed {
            invalidate(hwnd);
        }
    }

    /// A pressed tab that moves past the drag distance is being dragged; over the page
    /// it shows where it would split.
    unsafe fn drag_tab() {
        let mut point = POINT::default();
        if GetCursorPos(&mut point).is_err() {
            return;
        }
        let dragged = with(|ui| {
            let (id, start, dragging) = ui.drag.as_mut()?;
            if !*dragging {
                *dragging = (point.x - start.x).abs() > GetSystemMetrics(SM_CXDRAG)
                    || (point.y - start.y).abs() > GetSystemMetrics(SM_CYDRAG);
            }
            dragging.then_some(*id)
        })
        .flatten();
        let Some(id) = dragged else {
            return;
        };
        let mut window = RECT::default();
        let _ = GetWindowRect(crate::window::hwnd(), &mut window);
        let torn = with(|ui| ui.torn).unwrap_or(false);
        let back = inside(&window, point.x, point.y);
        if torn {
            crate::pip::follow_pointer(point, !back);
            if !back {
                crate::split::show_preview(None);
                return;
            }
            // Back over the strip, it is a tab again (in the background) and drags as
            // one: its place shows as it moves, and out of the window it goes back.
            let on_strip = with(|ui| {
                let mut client = point;
                let _ = ScreenToClient(ui.hwnd, &mut client);
                client.y >= 0 && client.y < px(ui.dpi, HEIGHT)
            })
            .unwrap_or(false);
            if on_strip {
                browser::return_from_pip(id);
                with(|ui| ui.torn = false);
            }
        }
        if !back {
            // Out of the window: the tab goes to picture-in-picture at once, and the
            // window follows the pointer.
            // The move is queued, so the window follows from the next pointer move on.
            crate::split::show_preview(None);
            if crate::browser::pip_tab() != Some(id) {
                browser::run(Action::Pip(Some(id)));
            }
            with(|ui| ui.torn = true);
            return;
        }
        // Along the strip, the tab takes the place of the one under the pointer.
        let mut client = point;
        let over = with(|ui| {
            let _ = ScreenToClient(ui.hwnd, &mut client);
            if client.y < 0 || client.y >= px(ui.dpi, HEIGHT) {
                return None;
            }
            let Hit::Tab(index) = hit_at(ui, client.x, client.y) else {
                return Some(None);
            };
            let target = ui.tabs.get(index)?;
            let dragged = ui.tabs.iter().find(|tab| tab.id == id)?;
            // A split's own tabs keep their order on screen; dropped outside the group
            // they leave it (see `left_up`).
            if target.id == id || dragged.grouped {
                return Some(None);
            }
            if target.grouped {
                // Over a split's group, the tab goes past the whole group, on the side
                // of its middle the pointer is on (so it does not jump back and forth).
                let Some(group) = ui.group else {
                    return Some(None);
                };
                return Some(Some((
                    target.id,
                    Some(client.x > (group.left + group.right) / 2),
                )));
            }
            Some(Some((target.id, None)))
        })
        .flatten();
        match over {
            Some(target) => {
                crate::split::show_preview(None);
                match target {
                    Some((_, Some(after))) => browser::move_past_split(id, after),
                    Some((target, None)) => browser::move_tab(id, target),
                    None => {}
                }
            }
            None => crate::split::show_preview(crate::split::drop_at(id, point).as_ref()),
        }
    }

    unsafe fn left_down(x: i32, y: i32) {
        if with(|ui| on_find_label(ui, x, y)).unwrap_or(false) {
            crate::find::step(GetKeyState(i32::from(VK_SHIFT.0)) >= 0);
            return;
        }
        let Some((hit, double, edit)) = with(|ui| {
            let hit = hit_at(ui, x, y);
            ui.pressed = hit;
            let now = GetMessageTime();
            let double = hit == Hit::Empty
                && ui.last_click.is_some_and(|(time, last_x, last_y)| {
                    now.wrapping_sub(time) as u32 <= GetDoubleClickTime()
                        && (x - last_x).abs() * 2 <= GetSystemMetrics(SM_CXDOUBLECLK)
                        && (y - last_y).abs() * 2 <= GetSystemMetrics(SM_CYDOUBLECLK)
                });
            ui.last_click = (hit == Hit::Empty && !double).then_some((now, x, y));
            (hit, double, ui.edit)
        }) else {
            return;
        };
        match hit {
            // Double-clicking empty toolbar space opens a tab; a single press drags the window.
            Hit::Empty if double => browser::run(Action::NewTab),
            Hit::Empty => {
                let (Some(root), mut point) = (hwnd_of(&ROOT), POINT::default()) else {
                    return;
                };
                if GetCursorPos(&mut point).is_ok() {
                    let _ = ReleaseCapture();
                    let packed = ((point.y as u16 as isize) << 16) | point.x as u16 as isize;
                    let _ = PostMessageW(
                        Some(root),
                        WM_NCLBUTTONDOWN,
                        WPARAM(HTCAPTION as usize),
                        LPARAM(packed),
                    );
                }
            }
            Hit::Address => {
                let _ = SetFocus(Some(edit));
            }
            Hit::Tab(index) => {
                let mut point = POINT::default();
                let id = with(|ui| ui.tabs.get(index).map(|tab| tab.id)).flatten();
                // Double-clicking a split tab pops it out of the split and shows it alone.
                let popped = with(|ui| {
                    let now = GetMessageTime();
                    let tab = ui.tabs.get(index)?;
                    let double = ui.last_tab_click.is_some_and(|(time, last)| {
                        last == tab.id && now.wrapping_sub(time) as u32 <= GetDoubleClickTime()
                    });
                    ui.last_tab_click = (!double).then_some((now, tab.id));
                    (double && tab.grouped).then_some(tab.id)
                })
                .flatten();
                if let Some(id) = popped {
                    with(|ui| ui.pressed = Hit::None);
                    browser::run(Action::PopOut(id));
                    return;
                }
                if let (Some(id), Ok(()), Some(toolbar)) =
                    (id, GetCursorPos(&mut point), hwnd_of(&TOOLBAR))
                {
                    with(|ui| ui.drag = Some((id, point, false)));
                    SetCapture(toolbar);
                }
            }
            _ => {}
        }
    }

    unsafe fn left_up(hwnd: HWND, x: i32, y: i32) {
        // Read before the capture is released, which clears it.
        let torn = with(|ui| std::mem::take(&mut ui.torn)).unwrap_or(false);
        let drag = with(|ui| {
            let drag = ui.drag.take();
            if drag.is_some_and(|(_, _, dragging)| dragging) {
                ui.pressed = Hit::None;
            }
            drag
        })
        .flatten();
        if drag.is_some() {
            let _ = ReleaseCapture();
        }
        if let (Some((id, _, true)), true) = (drag, torn) {
            // Torn off into picture-in-picture, then dragged back: dropped on the strip
            // (passing over it already makes it a tab again), it returns where it was
            // dropped, in the background; on the pages, it splits as any dragged tab.
            // Anywhere else it stays.
            let mut point = POINT::default();
            let mut window = RECT::default();
            let _ = GetCursorPos(&mut point);
            let _ = GetWindowRect(crate::window::hwnd(), &mut window);
            let on_strip = inside(&window, point.x, point.y)
                && with(|ui| y >= 0 && y < px(ui.dpi, HEIGHT)).unwrap_or(false);
            let in_pip = crate::browser::pip_tab() == Some(id);
            let drop = (!on_strip)
                .then(|| crate::split::drop_at(id, point))
                .flatten();
            if in_pip && (on_strip || drop.is_some()) {
                if drop.is_some() {
                    crate::split::drop_tab(id, point);
                } else {
                    // Its tab is not on the strip while away, so it moves only now.
                    let under = with(|ui| match hit_at(ui, x, y) {
                        Hit::Tab(index) => ui
                            .tabs
                            .get(index)
                            .filter(|tab| !tab.grouped)
                            .map(|tab| tab.id),
                        _ => None,
                    })
                    .flatten();
                    browser::return_from_pip(id);
                    if let Some(under) = under.filter(|under| *under != id) {
                        browser::move_tab(id, under);
                    }
                }
            } else {
                crate::split::show_preview(None);
                crate::pip::follow_pointer(point, true);
            }
            return;
        }
        if let Some((id, _, true)) = drag {
            // A split tab dropped on the strip outside its group leaves the split, and
            // takes the place of the tab it was dropped on.
            let (leaves, under) = with(|ui| {
                let grouped = ui.tabs.iter().any(|tab| tab.id == id && tab.grouped);
                let on_strip = y >= 0 && y < px(ui.dpi, HEIGHT);
                let in_group = ui.group.is_some_and(|group| inside(&group, x, y));
                let under = match hit_at(ui, x, y) {
                    Hit::Tab(index) => ui
                        .tabs
                        .get(index)
                        .filter(|tab| !tab.grouped)
                        .map(|tab| tab.id),
                    _ => None,
                };
                (grouped && on_strip && !in_group, under)
            })
            .unwrap_or((false, None));
            let mut point = POINT::default();
            let mut window = RECT::default();
            let _ = GetCursorPos(&mut point);
            let _ = GetWindowRect(crate::window::hwnd(), &mut window);
            let outside = !inside(&window, point.x, point.y);
            if leaves {
                browser::run(Action::LeaveSplit(Some(id)));
                if let Some(under) = under {
                    browser::move_tab(id, under);
                }
            } else if outside {
                // Dropped outside the window: the tab goes to picture-in-picture.
                crate::split::show_preview(None);
                browser::run(Action::Pip(Some(id)));
            } else {
                crate::split::drop_tab(id, point);
            }
            return;
        }
        let Some((hit, tab, sound)) = with(|ui| {
            let hit = hit_at(ui, x, y);
            let pressed = std::mem::replace(&mut ui.pressed, Hit::None);
            let (tab, sound) = match hit {
                Hit::Tab(index) => (
                    ui.tabs.get(index).map(|tab| tab.id),
                    ui.sound_rects
                        .get(index)
                        .copied()
                        .flatten()
                        .and_then(|zones| zones.hit(x, y)),
                ),
                _ => (None, None),
            };
            (if hit == pressed { hit } else { Hit::None }, tab, sound)
        }) else {
            return;
        };
        match hit {
            // The tab's sound controls: its dot and bars.
            Hit::Tab(_) if sound.is_some() => {
                if let (Some(id), Some(sound)) = (tab, sound) {
                    sound_click(id, sound, false);
                }
            }
            Hit::Tab(_) => {
                let Some(id) = tab else {
                    return;
                };
                let active = state::with(|browser| browser.active().map(|tab| tab.id)).flatten();
                match active {
                    Some(target) if GetKeyState(VK_MENU.0 as i32) < 0 && target != id => {
                        // With Ctrl too, left of the active page.
                        let before = GetKeyState(VK_CONTROL.0 as i32) < 0;
                        browser::split_beside(target, id, true, !before);
                    }
                    _ => browser::run(Action::Activate(id)),
                }
            }
            Hit::Settings => show_settings_menu(hwnd),
            Hit::Minimize => window::minimize(),
            Hit::Maximize => window::toggle_maximize(),
            Hit::Close => window::close(),
            _ => {}
        }
    }

    unsafe fn refresh_tabs(hwnd: HWND) {
        let Some(tabs) = state::with(|browser| browser.tab_dtos()) else {
            return;
        };
        // Whether the address box holds text the user typed, which a page update must
        // not overwrite. Showing an address clears the flag.
        let typed = with(|ui| ui.edit)
            .is_some_and(|edit| SendMessageW(edit, EM_GETMODIFY, None, None).0 != 0);
        let update = with(|ui| {
            let active = tabs.iter().find(|tab| tab.active);
            let active_id = active.map(|tab| tab.id);
            let address = display_url(active.map_or("", |tab| tab.url.as_str()));
            if active_id != ui.active_id {
                ui.reveal_active = true;
                ui.active_id = active_id;
                if let Some(id) = active_id {
                    crate::uia::tab_selected(ui.hwnd, id);
                }
            }
            // Typed text is kept until the active tab changes, since it belonged to that tab.
            let switched = active_id != ui.address_tab;
            ui.address_tab = active_id;
            let text = ((switched || !ui.focused || !typed) && ui.mode == Mode::Address)
                .then_some(address);
            let stop_finding = switched && ui.mode == Mode::Find;
            let room = zoom_room(ui);
            // The loading line follows the active page.
            let loading = active.filter(|tab| tab.loading).map(|tab| tab.id);
            let animate = match (loading, ui.load_started) {
                (Some(id), Some((started, _))) if id == started && ui.load_done.is_none() => false,
                (Some(id), _) => {
                    ui.load_started = Some((id, std::time::Instant::now()));
                    ui.load_done = None;
                    true
                }
                (None, Some(_)) if ui.load_done.is_none() => {
                    ui.load_done = Some(std::time::Instant::now());
                    true
                }
                _ => false,
            };
            if animate {
                SetTimer(Some(ui.hwnd), LOAD_TIMER, LOAD_FRAME_MS, None);
            }
            ui.tabs = tabs;
            (ui.edit, text, room != zoom_room(ui), stop_finding)
        });
        if let Some((edit, text, resize, stop_finding)) = update {
            if stop_finding {
                leave_mode();
            }
            if let Some(text) = text {
                set_edit_text(edit, &text);
            }
            if resize {
                place_edit();
            }
        }
        invalidate(hwnd);
    }

    /// Turns the address box into a find or history field, empty and focused.
    unsafe fn enter_mode(mode: Mode) {
        let Some((edit, previous)) = with(|ui| (ui.edit, std::mem::replace(&mut ui.mode, mode)))
        else {
            return;
        };
        if previous == mode {
            SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            let _ = SetFocus(Some(edit));
            return;
        }
        match previous {
            Mode::Find => crate::find::end(),
            Mode::List(_) => crate::lists::close(),
            Mode::Address => {}
        }
        set_cue(
            edit,
            match mode {
                Mode::Find => "Find in page",
                Mode::List(crate::lists::Kind::Bookmarks) => "Search bookmarks",
                Mode::List(crate::lists::Kind::Downloads) => "Search this session's downloads",
                _ => "Search this session's history",
            },
        );
        set_edit_text(edit, "");
        let _ = SetFocus(Some(edit));
        place_edit();
        if let Mode::List(kind) = mode {
            crate::lists::filter(kind, "");
        }
        if let Some(toolbar) = hwnd_of(&TOOLBAR) {
            invalidate(toolbar);
        }
    }

    /// Turns the address box back into the address box.
    unsafe fn leave_mode() {
        let Some((edit, previous)) =
            with(|ui| (ui.edit, std::mem::replace(&mut ui.mode, Mode::Address)))
        else {
            return;
        };
        match previous {
            Mode::Find => crate::find::end(),
            Mode::List(_) => crate::lists::close(),
            Mode::Address => return,
        }
        set_cue(edit, "Search");
        restore_address();
        place_edit();
        if let Some(toolbar) = hwnd_of(&TOOLBAR) {
            invalidate(toolbar);
        }
    }

    unsafe fn set_cue(edit: HWND, text: &str) {
        let cue = HSTRING::from(text);
        SendMessageW(
            edit,
            EM_SETCUEBANNER,
            Some(WPARAM(1)),
            Some(LPARAM(cue.as_ptr() as isize)),
        );
    }

    /// Shows the active tab's address again, dropping anything typed.
    unsafe fn restore_address() {
        let Some((edit, text)) = with(|ui| {
            let url = ui
                .tabs
                .iter()
                .find(|tab| tab.active)
                .map_or("", |tab| tab.url.as_str());
            (ui.edit, display_url(url))
        }) else {
            return;
        };
        set_edit_text(edit, &text);
    }

    unsafe fn edit_text(edit: HWND) -> String {
        let length = GetWindowTextLengthW(edit).max(0) as usize;
        let mut buffer = vec![0u16; length + 1];
        let copied = GetWindowTextW(edit, &mut buffer).max(0) as usize;
        String::from_utf16_lossy(&buffer[..copied])
    }

    unsafe fn set_edit_text(edit: HWND, text: &str) {
        if edit_text(edit) != text {
            SETTING_TEXT.set(true);
            let _ = SetWindowTextW(edit, &HSTRING::from(text));
            SETTING_TEXT.set(false);
        }
    }

    unsafe extern "system" fn edit_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let previous: WNDPROC = std::mem::transmute(EDIT_PROC.load(Ordering::Acquire));
        match message {
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let handled = handle_key(hwnd, wparam.0 as u32);
                SUPPRESS_CHAR.set(handled);
                if handled {
                    return LRESULT(0);
                }
            }
            // Enter, Escape, Ctrl+A, Ctrl+Enter and Ctrl+Backspace would otherwise beep
            // or insert a control character.
            WM_CHAR | WM_SYSCHAR
                if SUPPRESS_CHAR.replace(false)
                    || matches!(wparam.0, 0x01 | 0x0a | 0x0d | 0x1b | 0x7f) =>
            {
                return LRESULT(0);
            }
            WM_CHAR if wparam.0 >= 0x20 => warm_up(),
            WM_PASTE => warm_up(),
            WM_GETOBJECT => crate::uia::name_address_box(hwnd),
            // Copies go through Fermata, so Windows keeps them out of clipboard history.
            WM_COPY | WM_CUT => {
                copy_selection(hwnd, message == WM_CUT);
                return LRESULT(0);
            }
            _ => {}
        }
        CallWindowProcW(previous, hwnd, message, wparam, lparam)
    }

    /// The first character typed in an empty tab starts the engine, so the page can
    /// open without waiting for it when Enter is pressed.
    fn warm_up() {
        if !WARM_SENT.replace(true) {
            browser::run(Action::WarmUp);
        }
    }

    unsafe fn handle_key(edit: HWND, key: u32) -> bool {
        if let Some(action) = crate::privacy::forwarded_shortcut(key) {
            browser::shortcut(action, None);
            return true;
        }
        if let Some(forward) = crate::privacy::history_key(key) {
            browser::history_step(None, forward, false);
            return true;
        }
        let ctrl = GetKeyState(i32::from(VK_CONTROL.0)) < 0;
        let shift = GetKeyState(i32::from(VK_SHIFT.0)) < 0;
        let mode = with(|ui| ui.mode).unwrap_or(Mode::Address);
        if mode != Mode::Address && key == u32::from(VK_ESCAPE.0) {
            leave_mode();
            browser::run(Action::FocusPage);
        } else if mode == Mode::Find && key == u32::from(VK_RETURN.0) {
            crate::find::step(!shift);
        } else if matches!(mode, Mode::List(_)) && key == u32::from(VK_RETURN.0) {
            if crate::lists::open(shift) {
                leave_mode();
            }
        } else if matches!(mode, Mode::List(_)) && shift && key == u32::from(VK_DELETE.0) {
            crate::lists::remove();
        } else if (matches!(mode, Mode::List(_)) || crate::lists::suggesting())
            && (key == u32::from(VK_UP.0) || key == u32::from(VK_DOWN.0))
        {
            crate::lists::move_mark(if key == u32::from(VK_UP.0) { -1 } else { 1 });
        } else if ctrl && key == u32::from(VK_RETURN.0) {
            // Ctrl+Enter: a quick look in the picture-in-picture window.
            browser::run(Action::QuickLook(edit_text(edit)));
            restore_address();
        } else if key == u32::from(VK_RETURN.0) {
            let typed = crate::lists::marked_suggestion().unwrap_or_else(|| edit_text(edit));
            crate::lists::close_suggestions();
            browser::run(Action::Navigate(typed));
        } else if key == u32::from(VK_ESCAPE.0) && crate::lists::suggesting() {
            // The first Escape only closes the suggestions.
            crate::lists::close_suggestions();
        } else if key == u32::from(VK_ESCAPE.0) {
            // Leaves the address box, restores the address and returns to the page.
            restore_address();
            WARM_SENT.set(false);
            browser::run(Action::CoolDown);
            browser::run(Action::FocusPage);
        } else if ctrl && key == u32::from(b'A') {
            SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        } else if ctrl && key == u32::from(VK_BACK.0) {
            delete_word(edit, false);
        } else if ctrl && key == u32::from(VK_DELETE.0) {
            delete_word(edit, true);
        } else if ctrl && key == u32::from(b'C') {
            SendMessageW(edit, WM_COPY, None, None);
        } else if ctrl && key == u32::from(b'X') {
            SendMessageW(edit, WM_CUT, None, None);
        } else {
            return false;
        }
        true
    }

    /// Copies (or cuts) the selected text through `clipboard`.
    unsafe fn copy_selection(edit: HWND, cut: bool) {
        let (mut start, mut end) = (0u32, 0u32);
        SendMessageW(
            edit,
            EM_GETSEL,
            Some(WPARAM(std::ptr::from_mut(&mut start) as usize)),
            Some(LPARAM(std::ptr::from_mut(&mut end) as isize)),
        );
        let text: Vec<u16> = edit_text(edit).encode_utf16().collect();
        let (start, end) = (start as usize, (end as usize).min(text.len()));
        if start >= end {
            return;
        }
        crate::clipboard::copy(&String::from_utf16_lossy(&text[start..end]));
        if cut {
            SendMessageW(
                edit,
                EM_REPLACESEL,
                Some(WPARAM(1)),
                Some(LPARAM(w!("").as_ptr() as isize)),
            );
        }
    }

    /// Ctrl+Backspace (Ctrl+Delete with `forward`): deletes the selection, or the word
    /// before (after) the caret. Also used by the notes.
    pub unsafe fn delete_word(edit: HWND, forward: bool) {
        let (mut start, mut end) = (0u32, 0u32);
        SendMessageW(
            edit,
            EM_GETSEL,
            Some(WPARAM(std::ptr::from_mut(&mut start) as usize)),
            Some(LPARAM(std::ptr::from_mut(&mut end) as isize)),
        );
        if start == end {
            let text: Vec<u16> = edit_text(edit).encode_utf16().collect();
            let separator = |unit: u16| {
                char::from_u32(u32::from(unit))
                    .is_some_and(|c| c.is_whitespace() || "/.?&=:-_#".contains(c))
            };
            let mut index = (start as usize).min(text.len());
            if forward {
                while index < text.len() && separator(text[index]) {
                    index += 1;
                }
                while index < text.len() && !separator(text[index]) {
                    index += 1;
                }
            } else {
                while index > 0 && separator(text[index - 1]) {
                    index -= 1;
                }
                while index > 0 && !separator(text[index - 1]) {
                    index -= 1;
                }
            }
            SendMessageW(
                edit,
                EM_SETSEL,
                Some(WPARAM(index)),
                Some(LPARAM(start as isize)),
            );
        }
        let empty = [0u16];
        SendMessageW(
            edit,
            EM_REPLACESEL,
            Some(WPARAM(1)),
            Some(LPARAM(empty.as_ptr() as isize)),
        );
    }

    /// The settings menu: tabs kept in RAM, blocking, software rendering, the privacy
    /// switches and the permissions refused without asking. Each choice is saved and
    /// applied at once.
    /// The settings menu's switches: id, label, and where each lives in the settings.
    /// Where a switch lives in the settings.
    pub(super) type Field = fn(&mut CustomizationConfig) -> &mut bool;
    pub(super) const SWITCHES: [(usize, &str, Field); 16] = [
        (31, "Block ads (uBlock Origin Lite)", |config| {
            &mut config.privacy.aggressive_ad_tracker_blocking
        }),
        (47, "Block trackers && third-party cookies", |config| {
            &mut config.privacy.block_trackers
        }),
        (48, "Refuse and hide cookie banners", |config| {
            &mut config.privacy.hide_cookie_banners
        }),
        (
            43,
            "Resist fingerprinting (UTC time zone, 4 cores)",
            |config| &mut config.privacy.resist_fingerprinting,
        ),
        (32, "Software rendering (less RAM, more CPU)", |config| {
            &mut config.performance.software_rendering
        }),
        (33, "Encrypted DNS (Quad9)", |config| {
            &mut config.privacy.encrypted_dns
        }),
        (34, "Forget sites that are not open in a tab", |config| {
            &mut config.privacy.forget_closed_sites
        }),
        (35, "JavaScript", |config| &mut config.webpage.javascript),
        (40, "Right-click menu on pages", |config| {
            &mut config.webpage.context_menu
        }),
        (46, "Play DRM-protected media (Widevine)", |config| {
            &mut config.webpage.drm
        }),
        (36, "Strict HTTPS (refuse sites without it)", |config| {
            &mut config.privacy.strict_https
        }),
        (38, "No referrer to other sites", |config| {
            &mut config.privacy.no_cross_site_referrer
        }),
        (41, "Fall back when a service is down", |config| {
            &mut config.privacy.fallbacks
        }),
        (49, "Let the network pick a proxy (WPAD)", |config| {
            &mut config.privacy.proxy_auto_detect
        }),
        (39, "Hide from screenshots and screen sharing", |config| {
            &mut config.privacy.hide_from_capture
        }),
        (45, "Clear copies after 10 seconds", |config| {
            &mut config.privacy.clear_copies
        }),
    ];
    /// The group a switch is listed in: privacy (0), connection (1), pages (2) or
    /// performance (3).
    fn switch_group(id: usize) -> usize {
        match id {
            33 | 36 | 41 | 49 => 1,
            35 | 40 | 46 => 2,
            32 => 3,
            _ => 0,
        }
    }

    // Menu items that are not switches.
    /// The actions of the Shortcuts submenu (see `ACTIONS`), from this id on.
    const ACTION_IDS: usize = 130;
    /// Shortcut names (see `browser::shortcut`) and labels, with `None` between groups.
    /// The first group of page actions needs a web page.
    const ACTIONS: [Option<(&str, &str)>; 18] = [
        Some(("newTab", "New tab")),
        Some(("isolatedTab", "New isolated tab")),
        Some(("reopenTab", "Reopen closed tab")),
        Some(("duplicateTab", "Duplicate tab")),
        None,
        Some(("bookmark", "Bookmark this page")),
        Some(("bookmarks", "Bookmarks")),
        Some(("history", "History")),
        Some(("downloads", "Downloads")),
        None,
        Some(("find", "Find in page")),
        Some(("copyLink", "Copy page address")),
        Some(("pictureInPicture", "Picture-in-picture")),
        Some(("pipOverlay", "Picture-in-picture overlay")),
        Some(("toggleMute", "Mute or unmute tab")),
        Some(("notes", "Notes")),
        Some(("fillLogin", "Fill login from KeePassXC")),
        Some(("devTools", "Developer tools")),
    ];
    const KEEP_SITE: usize = 104;
    const ENGINES: usize = 110;
    const ALLOW_PLAIN_HTTP: usize = 105;
    const SELF_HOSTED: usize = 106;
    const REOPEN_LEFT: usize = 107;
    const UNBLOCK_SITE: usize = 108;
    const THEMES: usize = 120;
    const EXCEPTIONS: usize = 200;
    const EXCEPTIONS_MAX: usize = 500;
    const IMPORT_BOOKMARKS: usize = 900;
    const DEFAULT_BROWSER: usize = 901;
    const CHECK_UPDATES: usize = 903;
    const EXTENSIONS_FOLDER: usize = 904;
    /// The extensions found (see `extensions`): on or off.
    const EXTENSIONS: usize = 700;
    /// Opening a loaded extension's page.
    const EXTENSION_PAGES: usize = 750;
    const EXTENSIONS_MAX: usize = 50;
    const UNREGISTER: usize = 902;

    /// A per-site choice, listed under "Site exceptions" to be undone.
    enum Exception {
        KeptSignedIn(String),
        PlainHttp(String),
        Unblocked(String),
        /// Site, permission name, allowed.
        Permission(String, String, bool),
    }

    impl Exception {
        fn label(&self) -> String {
            match self {
                Exception::KeptSignedIn(site) => format!("{site}: kept signed in"),
                Exception::PlainHttp(host) => format!("{host}: allowed without HTTPS"),
                Exception::Unblocked(site) => format!("{site}: blocking off"),
                Exception::Permission(site, name, allowed) => {
                    let label = crate::customization::PERMISSIONS
                        .iter()
                        .find(|(known, _, _)| known == name)
                        .map_or(name.as_str(), |(_, label, _)| label);
                    let answer = if *allowed { "allowed" } else { "refused" };
                    format!("{site}: {label} {answer}")
                }
            }
        }

        fn site(&self) -> &str {
            match self {
                Exception::KeptSignedIn(site)
                | Exception::PlainHttp(site)
                | Exception::Unblocked(site)
                | Exception::Permission(site, _, _) => site,
            }
        }
    }

    /// Every per-site choice, grouped by site.
    fn site_exceptions(config: &CustomizationConfig) -> Vec<Exception> {
        let privacy = &config.privacy;
        let mut list: Vec<Exception> = privacy
            .keep_signed_in
            .iter()
            .map(|site| Exception::KeptSignedIn(site.clone()))
            .chain(
                privacy
                    .plain_http_sites
                    .iter()
                    .map(|host| Exception::PlainHttp(host.clone())),
            )
            .chain(
                privacy
                    .unblocked_sites
                    .iter()
                    .map(|site| Exception::Unblocked(site.clone())),
            )
            .chain(privacy.site_permissions.iter().filter_map(|entry| {
                let (site, name, allowed) = crate::customization::site_permission(entry)?;
                Some(Exception::Permission(site.into(), name.into(), allowed))
            }))
            .collect();
        list.sort_by(|a, b| a.site().cmp(b.site()));
        list
    }

    /// Asks for an exported bookmarks file and adds its bookmarks.
    unsafe fn import_bookmarks(owner: HWND) {
        use windows::Win32::UI::Controls::Dialogs::{
            GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OPENFILENAMEW,
        };
        let mut file = vec![0u16; 1024];
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: w!("Exported bookmarks (*.html)\0*.html;*.htm\0All files\0*.*\0"),
            lpstrFile: windows::core::PWSTR(file.as_mut_ptr()),
            nMaxFile: file.len() as u32,
            lpstrTitle: w!("Import bookmarks exported from another browser"),
            Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if !GetOpenFileNameW(&mut dialog).as_bool() {
            return;
        }
        let length = file
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(file.len());
        let path = std::path::PathBuf::from(String::from_utf16_lossy(&file[..length]));
        match crate::bookmarks::import(&path) {
            Ok(0) => toast("Those bookmarks were all bookmarked already"),
            Ok(1) => toast("Imported 1 bookmark"),
            Ok(count) => toast(&format!("Imported {count} bookmarks")),
            Err(error) => toast(&error),
        }
    }

    /// Marks a setting changed from its default in the menu.
    const CHANGED: &str = "  \u{2022}";

    /// Whether a permission is refused without asking.
    fn refuses(config: &CustomizationConfig, name: &str) -> bool {
        config
            .privacy
            .refused_permissions
            .iter()
            .any(|refused| refused == name)
    }

    unsafe fn show_settings_menu(hwnd: HWND) {
        let Some(mut config) = state::with(|browser| browser.config.clone()) else {
            return;
        };
        let (Some(anchor), Some(root)) =
            (with(|ui| layout(ui.width, ui.dpi).settings), hwnd_of(&ROOT))
        else {
            return;
        };
        let (
            Ok(menu),
            Ok(live_tabs),
            Ok(permissions),
            Ok(engines),
            Ok(exceptions_menu),
            Ok(themes),
            Ok(actions),
        ) = (
            CreatePopupMenu(),
            CreatePopupMenu(),
            CreatePopupMenu(),
            CreatePopupMenu(),
            CreatePopupMenu(),
            CreatePopupMenu(),
            CreatePopupMenu(),
        )
        else {
            return;
        };
        // The settings, in groups, so the menu's first level stays short.
        let (Ok(privacy_menu), Ok(connection_menu), Ok(pages_menu), Ok(performance_menu)) = (
            CreatePopupMenu(),
            CreatePopupMenu(),
            CreatePopupMenu(),
            CreatePopupMenu(),
        ) else {
            return;
        };
        let item = |checked: bool| {
            if checked {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            }
        };
        let mark = |changed: bool| if changed { CHANGED } else { "" };
        let mut defaults = CustomizationConfig::default();

        let current = config.performance.max_live_tabs;
        let default_count = defaults.performance.max_live_tabs;
        let mut counts = LIVE_TAB_PRESETS.to_vec();
        if !counts.contains(&current) {
            counts.push(current);
            counts.sort_unstable();
        }
        for count in counts {
            let label = format!(
                "{count} tab{}{}",
                if count == 1 { "" } else { "s" },
                if count == default_count {
                    " (default)"
                } else {
                    ""
                }
            );
            let _ = AppendMenuW(
                live_tabs,
                item(count == current),
                10 + count,
                &HSTRING::from(label),
            );
        }
        let live_tabs_changed = current != default_count;

        let mut permissions_changed = false;
        for (index, (name, label, _)) in crate::customization::PERMISSIONS.iter().enumerate() {
            let refused = refuses(&config, name);
            let changed = refused != refuses(&defaults, name);
            permissions_changed |= changed;
            let _ = AppendMenuW(
                permissions,
                item(refused),
                50 + index,
                &HSTRING::from(format!("{label}{}", mark(changed))),
            );
        }

        // Tabs a crash left, while they wait (see `recovery`).
        let left = crate::recovery::waiting();
        if left > 0 {
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                REOPEN_LEFT,
                &HSTRING::from(format!(
                    "Reopen {left} tab{} from last time",
                    if left == 1 { "" } else { "s" }
                )),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        // Every action first, in one submenu, each with its key so the menu teaches them.
        let page = browser::active_page();
        let bookmarked = page
            .as_ref()
            .is_some_and(|(url, _, _)| crate::bookmarks::contains(url));
        let combos = config.shortcuts.actions();
        for (index, action) in ACTIONS.iter().enumerate() {
            let Some((name, label)) = action else {
                let _ = AppendMenuW(actions, MF_SEPARATOR, 0, PCWSTR::null());
                continue;
            };
            let combo = combos
                .iter()
                .find_map(|(known, combo)| (known == name).then_some(*combo))
                .unwrap_or_default();
            let needs_page = matches!(*name, "bookmark" | "copyLink" | "fillLogin");
            let mut flags = item(*name == "bookmark" && bookmarked);
            if needs_page && page.is_none() {
                flags |= MF_GRAYED;
            }
            let _ = AppendMenuW(
                actions,
                flags,
                ACTION_IDS + index,
                &HSTRING::from(format!("{label}\t{combo}")),
            );
        }
        let _ = AppendMenuW(menu, MF_POPUP, actions.0 as usize, w!("Shortcuts"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let active_site = browser::active_site();
        if let Some(site) = &active_site {
            let kept = config.privacy.keep_signed_in.contains(site);
            let _ = AppendMenuW(
                menu,
                item(kept),
                KEEP_SITE,
                &HSTRING::from(format!("Keep {site} signed in")),
            );
            // Only while uBlock Origin Lite runs (isolated tabs have none).
            if crate::ublock::loaded() {
                let _ = AppendMenuW(
                    menu,
                    item(config.privacy.unblocked_sites.contains(site)),
                    UNBLOCK_SITE,
                    &HSTRING::from(format!("Turn off blocking on {site}")),
                );
            }
        }
        // Offered once strict HTTPS has refused the active page's host.
        let plain_host = browser::active_host().filter(|host| {
            config.privacy.strict_https
                && (config.privacy.plain_http_sites.contains(host)
                    || crate::privacy::refused_page(host).is_some())
        });
        if let Some(host) = &plain_host {
            let _ = AppendMenuW(
                menu,
                item(config.privacy.plain_http_sites.contains(host)),
                ALLOW_PLAIN_HTTP,
                &HSTRING::from(format!("Allow {host} without HTTPS")),
            );
        }
        // Closes the site's items; without any, the line above already divides.
        if active_site.is_some() || plain_host.is_some() {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        // Each switch in its group: privacy, connection, pages, performance.
        let mut changed_in = [false; 4];
        let groups = [privacy_menu, connection_menu, pages_menu, performance_menu];
        for (id, label, field) in SWITCHES {
            let group = switch_group(id);
            let on = *field(&mut config);
            let changed = on != *field(&mut defaults);
            changed_in[group] |= changed;
            let _ = AppendMenuW(
                groups[group],
                item(on),
                id,
                &HSTRING::from(format!("{label}{}", mark(changed))),
            );
        }
        let Ok(extensions_menu) = CreatePopupMenu() else {
            return;
        };
        let found = crate::extensions::found();
        let mut pages = Vec::new();
        for (index, name) in found.iter().enumerate().take(EXTENSIONS_MAX) {
            let on = !crate::extensions::is_off(name);
            let _ = AppendMenuW(
                extensions_menu,
                item(on),
                EXTENSIONS + index,
                &HSTRING::from(name.as_str()),
            );
            if on && crate::extensions::page(name).is_some() {
                pages.push((index, name));
            }
        }
        if !found.is_empty() {
            let _ = AppendMenuW(extensions_menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        for (index, name) in pages {
            let _ = AppendMenuW(
                extensions_menu,
                MF_STRING,
                EXTENSION_PAGES + index,
                &HSTRING::from(format!("Open {name}'s page")),
            );
        }
        let _ = AppendMenuW(
            extensions_menu,
            MF_STRING,
            EXTENSIONS_FOLDER,
            w!("Open the extensions folder"),
        );
        let _ = AppendMenuW(pages_menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            pages_menu,
            MF_POPUP,
            extensions_menu.0 as usize,
            w!("Extensions"),
        );
        let _ = AppendMenuW(privacy_menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            privacy_menu,
            MF_POPUP,
            permissions.0 as usize,
            &HSTRING::from(format!(
                "Refuse without asking{}",
                mark(permissions_changed)
            )),
        );
        changed_in[0] |= permissions_changed;
        let _ = AppendMenuW(
            performance_menu,
            MF_POPUP,
            live_tabs.0 as usize,
            &HSTRING::from(format!("Tabs kept in RAM{}", mark(live_tabs_changed))),
        );
        changed_in[3] |= live_tabs_changed;

        let mut known_engine = false;
        for (index, (name, template)) in SEARCH_ENGINES.iter().enumerate() {
            let chosen = config.search_url == *template;
            known_engine |= chosen;
            let label = if index == 0 {
                format!("{name} (default)")
            } else {
                (*name).to_owned()
            };
            let _ = AppendMenuW(
                engines,
                item(chosen),
                ENGINES + index,
                &HSTRING::from(label),
            );
        }
        if !known_engine {
            let _ = AppendMenuW(
                engines,
                MF_STRING | MF_CHECKED | MF_GRAYED,
                0,
                w!("Custom (set in preferences.json)"),
            );
        }
        // A self-hosted engine (such as SearXNG) first; the one checked above takes over
        // while it is down.
        let self_hosted = url::Url::parse(&config.self_hosted_search_url.replace("%s", ""))
            .ok()
            .and_then(|url| {
                let host = url.host_str()?.to_owned();
                Some(
                    url.port()
                        .map_or(host.clone(), |port| format!("{host}:{port}")),
                )
            })
            .unwrap_or_default();
        let _ = AppendMenuW(engines, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            engines,
            item(config.self_hosted_search),
            SELF_HOSTED,
            &HSTRING::from(format!("Self-hosted first ({self_hosted})")),
        );
        let search_changed = config.search_url != defaults.search_url
            || config.self_hosted_search != defaults.self_hosted_search;
        let _ = AppendMenuW(
            menu,
            MF_POPUP,
            engines.0 as usize,
            &HSTRING::from(format!("Search engine{}", mark(search_changed))),
        );
        use crate::customization::Theme;
        for (index, (theme, label)) in [
            (Theme::Windows, "Follow Windows (default)"),
            (Theme::Light, "Light"),
            (Theme::Dark, "Dark"),
        ]
        .into_iter()
        .enumerate()
        {
            let _ = AppendMenuW(
                themes,
                item(config.theme == theme),
                THEMES + index,
                &HSTRING::from(label),
            );
        }
        let _ = AppendMenuW(
            menu,
            MF_POPUP,
            themes.0 as usize,
            &HSTRING::from(format!("Theme{}", mark(config.theme != defaults.theme))),
        );
        let exceptions = site_exceptions(&config);
        for (index, exception) in exceptions.iter().enumerate().take(EXCEPTIONS_MAX) {
            let _ = AppendMenuW(
                exceptions_menu,
                MF_STRING | MF_CHECKED,
                EXCEPTIONS + index,
                &HSTRING::from(exception.label()),
            );
        }
        let exceptions_flags = if exceptions.is_empty() {
            MF_POPUP | MF_GRAYED
        } else {
            MF_POPUP
        };
        let _ = AppendMenuW(
            privacy_menu,
            exceptions_flags,
            exceptions_menu.0 as usize,
            w!("Site exceptions (click one to undo it)"),
        );
        for (group, label) in ["Privacy", "Connection", "Pages", "Performance"]
            .into_iter()
            .enumerate()
        {
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                groups[group].0 as usize,
                &HSTRING::from(format!("{label}{}", mark(changed_in[group]))),
            );
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            IMPORT_BOOKMARKS,
            w!("Import bookmarks\u{2026}"),
        );
        let registered = crate::default_browser::is_registered();
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            DEFAULT_BROWSER,
            w!("Set as default browser\u{2026}"),
        );
        if registered {
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                UNREGISTER,
                w!("Remove Fermata from Windows' browsers"),
            );
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CHECK_UPDATES,
            &HSTRING::from(format!(
                "Check for updates (Fermata {})",
                env!("CARGO_PKG_VERSION")
            )),
        );

        let mut point = POINT {
            x: anchor.right,
            y: anchor.bottom,
        };
        let _ = ClientToScreen(hwnd, &mut point);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTALIGN,
            point.x,
            point.y,
            None,
            root,
            None,
        )
        .0 as usize;
        let _ = DestroyMenu(menu);

        // What opens or does something rather than change a setting.
        match command {
            id if (ACTION_IDS..ACTION_IDS + ACTIONS.len()).contains(&id) => {
                if let Some((name, _)) = ACTIONS[id - ACTION_IDS] {
                    browser::shortcut(name, None);
                }
                return;
            }
            KEEP_SITE => {
                if let Some(site) = active_site {
                    browser::toggle_keep_signed_in(&site);
                }
                return;
            }
            UNBLOCK_SITE => {
                if let Some(site) = active_site {
                    browser::toggle_blocking_on(&site);
                }
                return;
            }
            ALLOW_PLAIN_HTTP => {
                if let Some(host) = plain_host {
                    browser::toggle_plain_http(&host);
                }
                return;
            }
            IMPORT_BOOKMARKS => return import_bookmarks(root),
            EXTENSIONS_FOLDER => return crate::extensions::open_folder(),
            id if (EXTENSION_PAGES..EXTENSION_PAGES + EXTENSIONS_MAX).contains(&id) => {
                let page = crate::extensions::found()
                    .get(id - EXTENSION_PAGES)
                    .and_then(|name| crate::extensions::page(name));
                if let Some(page) = page {
                    browser::run(Action::OpenLink(page));
                }
                return;
            }
            id if (EXTENSIONS..EXTENSIONS + EXTENSIONS_MAX).contains(&id) => {
                let Some(name) = crate::extensions::found().into_iter().nth(id - EXTENSIONS) else {
                    return;
                };
                let off = &mut config.webpage.extensions_off;
                if off.contains(&name) {
                    off.retain(|other| *other != name);
                } else {
                    off.push(name);
                }
                return browser::run(Action::Preferences(Box::new(config)));
            }
            REOPEN_LEFT => return browser::run(browser::Action::ReopenLeft),
            // Only when asked: Fermata never checks for updates by itself.
            CHECK_UPDATES => return crate::update::check(),
            DEFAULT_BROWSER => {
                if let Err(error) = crate::default_browser::register() {
                    toast(&error);
                }
                return;
            }
            UNREGISTER => {
                crate::default_browser::unregister();
                return toast("Fermata is no longer offered as a browser in Windows");
            }
            _ => {}
        }
        if let Some(exception) = command
            .checked_sub(EXCEPTIONS)
            .filter(|index| *index < EXCEPTIONS_MAX)
            .and_then(|index| exceptions.get(index))
        {
            return match exception {
                Exception::KeptSignedIn(site) => browser::toggle_keep_signed_in(site),
                Exception::PlainHttp(host) => browser::toggle_plain_http(host),
                Exception::Unblocked(site) => browser::toggle_blocking_on(site),
                Exception::Permission(site, name, _) => {
                    browser::remember_permission(site, name, None);
                    toast(&format!("{site} will be asked again"));
                }
            };
        }

        match command {
            SELF_HOSTED => config.self_hosted_search = !config.self_hosted_search,
            id if (THEMES..THEMES + 3).contains(&id) => {
                config.theme = [Theme::Windows, Theme::Light, Theme::Dark][id - THEMES];
            }
            11..=22 => config.performance.max_live_tabs = command - 10,
            id if (ENGINES..ENGINES + SEARCH_ENGINES.len()).contains(&id) => {
                config.search_url = SEARCH_ENGINES[id - ENGINES].1.to_owned();
            }
            50..=69 => {
                let Some((name, _, _)) = crate::customization::PERMISSIONS.get(command - 50) else {
                    return;
                };
                let refused = &mut config.privacy.refused_permissions;
                if refused.iter().any(|refused| refused == name) {
                    refused.retain(|refused| refused != name);
                } else {
                    refused.push((*name).to_owned());
                }
            }
            _ => {
                let Some((_, _, field)) = SWITCHES.into_iter().find(|(id, _, _)| *id == command)
                else {
                    return;
                };
                let value = field(&mut config);
                *value = !*value;
            }
        }
        browser::run(Action::Preferences(Box::new(config)));
    }

    unsafe fn paint(hwnd: HWND) {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut paint);
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        let (width, height) = (client.right, client.bottom);
        if width > 0 && height > 0 {
            // Drawn off-screen first, so the toolbar never flickers.
            let buffer = CreateCompatibleDC(Some(dc));
            let bitmap = CreateCompatibleBitmap(dc, width, height);
            let previous = SelectObject(buffer, bitmap.into());
            with(|ui| draw(ui, buffer, width, height));
            let _ = BitBlt(dc, 0, 0, width, height, Some(buffer), 0, 0, SRCCOPY);
            SelectObject(buffer, previous);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(buffer);
        }
        let _ = EndPaint(hwnd, &paint);
    }

    unsafe fn fill(dc: HDC, rect: RECT, rgb: u32) {
        let brush = CreateSolidBrush(color(rgb));
        FillRect(dc, &rect, brush);
        let _ = DeleteObject(brush.into());
    }

    /// Shapes are drawn at this many times their size and scaled down, since GDI cannot
    /// smooth edges itself.
    const SUPERSAMPLE: i32 = 4;

    /// A cached smooth shape. Colors are part of the key since the bitmaps are opaque.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Shape {
        /// The two ends of a rounded rectangle: a `2 * radius` wide rounded rectangle
        /// whose halves become the left and right ends.
        Ends {
            radius: i32,
            height: i32,
            fill: u32,
            outline: (u32, i32),
            background: u32,
        },
        /// The ends of the focused address pill inside its focus ring.
        RingEnds {
            radius: i32,
            height: i32,
            inset: i32,
            ring: u32,
            fill: u32,
            outline: (u32, i32),
            background: u32,
        },
        Circle {
            size: i32,
            fill: u32,
            outline: (u32, i32),
            background: u32,
        },
    }

    /// Returns the bitmap for `shape`, drawing it the first time: `draw` paints it at
    /// `SUPERSAMPLE` times the size, then it is scaled down with averaging.
    unsafe fn cached(
        ui: &mut Ui,
        dc: HDC,
        shape: Shape,
        size: (i32, i32),
        background: u32,
        draw: impl FnOnce(HDC),
    ) -> HBITMAP {
        if let Some((_, bitmap)) = ui.shapes.iter().find(|(key, _)| *key == shape) {
            return *bitmap;
        }
        let (width, height) = size;
        let big = CreateCompatibleDC(Some(dc));
        let big_bitmap = CreateCompatibleBitmap(dc, width * SUPERSAMPLE, height * SUPERSAMPLE);
        let previous_big = SelectObject(big, big_bitmap.into());
        fill(
            big,
            RECT {
                left: 0,
                top: 0,
                right: width * SUPERSAMPLE,
                bottom: height * SUPERSAMPLE,
            },
            background,
        );
        draw(big);
        let small = CreateCompatibleDC(Some(dc));
        let bitmap = CreateCompatibleBitmap(dc, width, height);
        let previous_small = SelectObject(small, bitmap.into());
        SetStretchBltMode(small, HALFTONE);
        let _ = SetBrushOrgEx(small, 0, 0, None);
        let _ = StretchBlt(
            small,
            0,
            0,
            width,
            height,
            Some(big),
            0,
            0,
            width * SUPERSAMPLE,
            height * SUPERSAMPLE,
            SRCCOPY,
        );
        SelectObject(small, previous_small);
        let _ = DeleteDC(small);
        SelectObject(big, previous_big);
        let _ = DeleteObject(big_bitmap.into());
        let _ = DeleteDC(big);
        ui.shapes.push((shape, bitmap));
        bitmap
    }

    /// Copies part of a cached bitmap: `source` is (x, y, width, height) in the bitmap.
    unsafe fn blit(dc: HDC, bitmap: HBITMAP, source: (i32, i32, i32, i32), x: i32, y: i32) {
        let memory = CreateCompatibleDC(Some(dc));
        let previous = SelectObject(memory, bitmap.into());
        let (source_x, source_y, width, height) = source;
        let _ = BitBlt(
            dc,
            x,
            y,
            width,
            height,
            Some(memory),
            source_x,
            source_y,
            SRCCOPY,
        );
        SelectObject(memory, previous);
        let _ = DeleteDC(memory);
    }

    /// Selects a brush for `fill` and a pen drawn inside the shape's edge for `outline`
    /// (color, width), or no pen, then runs `draw`.
    unsafe fn with_tools(dc: HDC, fill: u32, outline: (u32, i32), draw: impl FnOnce()) {
        let brush = CreateSolidBrush(color(fill));
        let pen = if outline.1 > 0 {
            CreatePen(PS_INSIDEFRAME, outline.1, color(outline.0))
        } else {
            HPEN(GetStockObject(NULL_PEN).0)
        };
        let previous_brush = SelectObject(dc, brush.into());
        let previous_pen = SelectObject(dc, pen.into());
        draw();
        SelectObject(dc, previous_brush);
        SelectObject(dc, previous_pen);
        let _ = DeleteObject(brush.into());
        if outline.1 > 0 {
            let _ = DeleteObject(pen.into());
        }
    }

    /// A smooth rounded rectangle of any width: cached ends with a plain middle.
    #[allow(clippy::too_many_arguments)]
    unsafe fn rounded(
        ui: &mut Ui,
        dc: HDC,
        rect: RECT,
        radius: i32,
        fill_color: u32,
        outline: Option<(u32, i32)>,
        background: u32,
    ) {
        let height = rect.bottom - rect.top;
        let radius = radius
            .min(height / 2)
            .min((rect.right - rect.left) / 2)
            .max(1);
        let outline = outline.unwrap_or((fill_color, 0));
        let shape = Shape::Ends {
            radius,
            height,
            fill: fill_color,
            outline,
            background,
        };
        let bitmap = cached(ui, dc, shape, (radius * 2, height), background, |big| {
            let scale = SUPERSAMPLE;
            with_tools(big, fill_color, (outline.0, outline.1 * scale), || {
                let _ = RoundRect(
                    big,
                    0,
                    0,
                    radius * 2 * scale + 1,
                    height * scale + 1,
                    radius * 2 * scale,
                    radius * 2 * scale,
                );
            });
        });
        blit(dc, bitmap, (0, 0, radius, height), rect.left, rect.top);
        blit(
            dc,
            bitmap,
            (radius, 0, radius, height),
            rect.right - radius,
            rect.top,
        );
        let middle = RECT {
            left: rect.left + radius,
            right: rect.right - radius,
            ..rect
        };
        if middle.right > middle.left {
            fill(dc, middle, fill_color);
            if outline.1 > 0 {
                fill(
                    dc,
                    RECT {
                        bottom: middle.top + outline.1,
                        ..middle
                    },
                    outline.0,
                );
                fill(
                    dc,
                    RECT {
                        top: middle.bottom - outline.1,
                        ..middle
                    },
                    outline.0,
                );
            }
        }
    }

    /// The focused address pill: `pill` with `outline`, inside a ring `inset` pixels
    /// wide. Both are cached together, since the ring curves away from the pill's
    /// corners.
    #[allow(clippy::too_many_arguments)]
    unsafe fn ringed(
        ui: &mut Ui,
        dc: HDC,
        pill: RECT,
        inset: i32,
        ring_color: u32,
        fill_color: u32,
        outline: (u32, i32),
        background: u32,
    ) {
        let ring = RECT {
            left: pill.left - inset,
            top: pill.top - inset,
            right: pill.right + inset,
            bottom: pill.bottom + inset,
        };
        let height = ring.bottom - ring.top;
        let radius = height / 2;
        let inner = radius - inset;
        let shape = Shape::RingEnds {
            radius,
            height,
            inset,
            ring: ring_color,
            fill: fill_color,
            outline,
            background,
        };
        let bitmap = cached(ui, dc, shape, (radius * 2, height), background, |big| {
            let k = SUPERSAMPLE;
            with_tools(big, ring_color, (ring_color, 0), || {
                let _ = RoundRect(
                    big,
                    0,
                    0,
                    radius * 2 * k + 1,
                    height * k + 1,
                    radius * 2 * k,
                    radius * 2 * k,
                );
            });
            with_tools(big, fill_color, (outline.0, outline.1 * k), || {
                let _ = RoundRect(
                    big,
                    inset * k,
                    inset * k,
                    (inset + inner * 2) * k + 1,
                    (height - inset) * k + 1,
                    inner * 2 * k,
                    inner * 2 * k,
                );
            });
        });
        blit(dc, bitmap, (0, 0, radius, height), ring.left, ring.top);
        blit(
            dc,
            bitmap,
            (radius, 0, radius, height),
            ring.right - radius,
            ring.top,
        );
        let middle = RECT {
            left: ring.left + radius,
            right: ring.right - radius,
            ..ring
        };
        if middle.right > middle.left {
            fill(dc, middle, ring_color);
            let inside = RECT {
                top: pill.top,
                bottom: pill.bottom,
                ..middle
            };
            fill(dc, inside, fill_color);
            fill(
                dc,
                RECT {
                    bottom: inside.top + outline.1,
                    ..inside
                },
                outline.0,
            );
            fill(
                dc,
                RECT {
                    top: inside.bottom - outline.1,
                    ..inside
                },
                outline.0,
            );
        }
    }

    /// A smooth circle `size` pixels across, centered on (`x`, `y`).
    #[allow(clippy::too_many_arguments)]
    unsafe fn circle(
        ui: &mut Ui,
        dc: HDC,
        x: i32,
        y: i32,
        size: i32,
        fill_color: u32,
        outline: Option<(u32, i32)>,
        background: u32,
    ) {
        let size = size.max(2);
        let outline = outline.unwrap_or((fill_color, 0));
        let shape = Shape::Circle {
            size,
            fill: fill_color,
            outline,
            background,
        };
        let bitmap = cached(ui, dc, shape, (size, size), background, |big| {
            let scale = SUPERSAMPLE;
            with_tools(big, fill_color, (outline.0, outline.1 * scale), || {
                let _ = Ellipse(big, 0, 0, size * scale + 1, size * scale + 1);
            });
        });
        blit(dc, bitmap, (0, 0, size, size), x - size / 2, y - size / 2);
    }

    unsafe fn text(dc: HDC, value: &str, mut rect: RECT, rgb: u32) {
        SetTextColor(dc, color(rgb));
        let mut value = wide(value);
        DrawTextW(
            dc,
            &mut value,
            &mut rect,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }

    unsafe fn text_width(dc: HDC, value: &str) -> i32 {
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &wide(value), &mut size);
        size.cx
    }

    /// The settings icon: three vertical dots, on a plate while hovered.
    unsafe fn settings_icon(ui: &mut Ui, dc: HDC, rect: RECT, hovered: bool) {
        let palette = palette();
        let dpi = ui.dpi;
        let s = |value: f64| px(dpi, value);
        let ink = if hovered { palette.ink } else { palette.muted };
        let mut background = palette.shell;
        if hovered {
            background = mix(palette.ink, palette.shell, 8);
            rounded(ui, dc, rect, s(9.0), background, None, palette.shell);
        }
        let x = (rect.left + rect.right) / 2;
        let y = (rect.top + rect.bottom) / 2;
        for offset in [-s(6.0), 0, s(6.0)] {
            circle(ui, dc, x, y + offset, s(4.0), ink, None, background);
        }
    }

    unsafe fn draw(ui: &mut Ui, dc: HDC, width: i32, height: i32) {
        let palette = palette();
        let dpi = ui.dpi;
        let s = |value: f64| px(dpi, value);
        let layout = layout(width, dpi);
        let line = s(1.0).max(1);
        SetBkMode(dc, TRANSPARENT);

        fill(
            dc,
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            palette.shell,
        );
        fill(
            dc,
            RECT {
                left: 0,
                top: height - line,
                right: width,
                bottom: height,
            },
            palette.stroke(),
        );
        // The loading line along the bottom: it eases towards 80% while the page loads
        // (pages do not say how far along they are), then fills and goes.
        if let Some((_, started)) = ui.load_started {
            let seconds = started.elapsed().as_secs_f64();
            let progress = match ui.load_done {
                Some(_) => 1.0,
                None => load_progress(seconds),
            };
            fill(
                dc,
                RECT {
                    left: 0,
                    // A dark pixel below keeps it apart from a white page.
                    top: height - line - s(2.0).max(2),
                    right: (f64::from(width) * progress) as i32,
                    bottom: height - line,
                },
                palette.ink,
            );
        }

        // Address pill, with a ring while the address box has focus.
        if ui.focused {
            let ring_color = if palette.contrast {
                palette.ink
            } else {
                mix(palette.ink, palette.shell, 13)
            };
            let border = mix(palette.ink, palette.stroke(), 65);
            ringed(
                ui,
                dc,
                layout.pill,
                s(3.0),
                ring_color,
                palette.panel,
                (border, line),
                palette.shell,
            );
        } else {
            rounded(
                ui,
                dc,
                layout.pill,
                s(18.0),
                palette.panel,
                palette.contrast.then_some((palette.ink, line)),
                palette.shell,
            );
        }

        // Downloads saving: a ring around the address box fills from the left as far
        // as they have got together (all round, fainter, while a size is not known).
        if let Some(done) = DOWNLOAD.get() {
            let inset = s(3.0);
            let (reach, strength) = if done == u16::MAX {
                (layout.pill.right + inset, 30)
            } else {
                let span = layout.pill.right - layout.pill.left + 2 * inset;
                (
                    layout.pill.left - inset + (span * i32::from(done) / 1000).max(s(12.0)),
                    60,
                )
            };
            let saved = SaveDC(dc);
            IntersectClipRect(
                dc,
                layout.pill.left - inset,
                layout.pill.top - inset,
                reach,
                layout.pill.bottom + inset,
            );
            let border = if ui.focused {
                (mix(palette.ink, palette.stroke(), 65), line)
            } else {
                (palette.panel, 0)
            };
            ringed(
                ui,
                dc,
                layout.pill,
                inset,
                mix(palette.ink, palette.shell, strength),
                palette.panel,
                border,
                palette.shell,
            );
            let _ = RestoreDC(dc, saved);
        }

        if let Some(label) = zoom_label(ui) {
            SelectObject(dc, ui.toast_font.into());
            let right = layout.pill.right - s(13.0);
            let mut rect = RECT {
                left: right - zoom_room(ui),
                right,
                ..layout.pill
            };
            let mut value = wide(&label);
            SetTextColor(dc, color(palette.muted));
            DrawTextW(
                dc,
                &mut value,
                &mut rect,
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT | DT_NOPREFIX,
            );
        }

        draw_tabs(ui, dc, &layout);
        settings_icon(ui, dc, layout.settings, ui.hover == Hit::Settings);

        // Window controls: three outlined circles, filled on hover.
        for (rect, hit) in layout
            .controls
            .iter()
            .zip([Hit::Minimize, Hit::Maximize, Hit::Close])
        {
            let fill_color = if ui.hover == hit {
                palette.faint
            } else {
                palette.shell
            };
            circle(
                ui,
                dc,
                (rect.left + rect.right) / 2,
                (rect.top + rect.bottom) / 2,
                s(16.0),
                fill_color,
                Some((palette.faint, s(1.5).max(1))),
                palette.shell,
            );
        }

        // Messages such as download progress, centered over the tab strip.
        if let Some(message) = ui.toast.clone() {
            SelectObject(dc, ui.toast_font.into());
            let area = layout.tabs.right - layout.tabs.left;
            let max = (area - s(32.0)).min(s(420.0)).max(s(80.0));
            let toast_width = (text_width(dc, &message) + s(28.0) + 2 * line).min(max);
            let left = (layout.tabs.left + layout.tabs.right - toast_width) / 2;
            let rect = RECT {
                left,
                top: s(9.0),
                right: left + toast_width,
                bottom: s(47.0),
            };
            rounded(
                ui,
                dc,
                rect,
                s(18.0),
                palette.raised(),
                Some((palette.stroke(), line)),
                palette.shell,
            );
            let inner = RECT {
                left: rect.left + s(14.0),
                right: rect.right - s(14.0),
                ..rect
            };
            text(dc, &message, inner, palette.ink);
        }
    }

    unsafe fn draw_tabs(ui: &mut Ui, dc: HDC, layout: &Layout) {
        let palette = palette();
        let dpi = ui.dpi;
        let s = |value: f64| px(dpi, value);
        SelectObject(dc, ui.tab_font.into());
        let padding = s(if layout.narrow { 8.0 } else { 14.0 });
        let max_width = s(if layout.narrow { 118.0 } else { 200.0 });
        let mut widths: Vec<i32> = ui
            .tabs
            .iter()
            .map(|tab| {
                let sound = if tab.audible || tab.muted || tab.paused {
                    s(SOUND_WIDTH)
                } else {
                    0
                };
                (padding * 2 + s(15.0) + sound + text_width(dc, tab_title(tab)))
                    .clamp(s(62.0), max_width)
            })
            .collect();
        let gap = s(6.0);
        let area = layout.tabs.right - layout.tabs.left;
        // Tabs shrink to fit, down to their dot and a few letters of the title; beyond
        // that the strip scrolls.
        let letters = s(40.0);
        let natural: i32 = widths.iter().map(|width| width + gap).sum();
        if natural > area && !widths.is_empty() {
            let fit = (area / widths.len() as i32 - gap).max(padding * 2 + s(15.0) + letters);
            for width in &mut widths {
                *width = (*width).min(fit);
            }
        }
        let total: i32 = widths.iter().map(|width| width + gap).sum();

        // Scrolls the newly active tab into view.
        if std::mem::take(&mut ui.reveal_active) {
            if let Some(index) = ui.tabs.iter().position(|tab| tab.active) {
                let start: i32 = widths[..index].iter().map(|width| width + gap).sum();
                let end = start + widths[index] + gap;
                if start < ui.scroll {
                    ui.scroll = start;
                } else if end > ui.scroll + area {
                    ui.scroll = end - area;
                }
            }
        }
        ui.scroll = ui.scroll.clamp(0, (total - area).max(0));

        IntersectClipRect(
            dc,
            layout.tabs.left,
            layout.tabs.top,
            layout.tabs.right,
            layout.tabs.bottom,
        );
        ui.tab_rects.clear();
        ui.sound_rects.clear();
        let mut x = layout.tabs.left - ui.scroll;
        let tabs = ui.tabs.clone();
        let rects = widths
            .iter()
            .map(|width| {
                let rect = RECT {
                    left: x + s(3.0),
                    top: s(11.0),
                    right: x + s(3.0) + width,
                    bottom: s(45.0),
                };
                x += width + gap;
                rect
            })
            .collect::<Vec<_>>();

        // The tabs of a split sit together on one plate while on screen, and inside a
        // faint outline while another tab is shown.
        let shared = mix(palette.active_tab, palette.shell, 60);
        let grouped = tabs.iter().enumerate().filter(|(_, tab)| tab.grouped);
        let indexes = grouped.map(|(index, _)| index).collect::<Vec<_>>();
        let on_screen = tabs
            .iter()
            .any(|tab| tab.grouped && (tab.active || tab.paired));
        ui.group = None;
        if let (Some(&first), Some(&last)) = (indexes.first(), indexes.last()) {
            let group = RECT {
                left: rects[first].left - s(3.0),
                top: s(8.0),
                right: rects[last].right + s(3.0),
                bottom: s(48.0),
            };
            let outline = (palette.stroke(), s(1.0).max(1));
            ui.group = Some(group);
            let fill = if on_screen { shared } else { palette.shell };
            rounded(ui, dc, group, s(12.0), fill, Some(outline), palette.shell);
        }

        for (tab, rect) in tabs.iter().zip(rects) {
            let group_color = if tab.grouped && on_screen {
                shared
            } else {
                palette.shell
            };
            let background = if tab.active {
                let outline = palette.contrast.then(|| (palette.ink, s(1.0).max(1)));
                rounded(
                    ui,
                    dc,
                    rect,
                    s(9.0),
                    palette.active_tab,
                    outline,
                    group_color,
                );
                palette.active_tab
            } else {
                group_color
            };
            let dot = if tab.active {
                palette.ink
            } else if tab.paired {
                palette.muted
            } else if tab.sleeping {
                mix(palette.faint, background, 35)
            } else {
                palette.faint
            };
            let center_x = rect.left + padding + s(3.5);
            let center_y = (rect.top + rect.bottom) / 2;
            let mut behind_dot = background;
            if tab.active {
                behind_dot = mix(palette.ink, background, 16);
                circle(
                    ui,
                    dc,
                    center_x,
                    center_y,
                    s(13.0),
                    behind_dot,
                    None,
                    background,
                );
            }
            // An isolated tab's dot has a ring around it.
            if tab.isolated {
                circle(
                    ui,
                    dc,
                    center_x,
                    center_y,
                    s(13.0),
                    behind_dot,
                    Some((dot, s(1.0).max(1))),
                    background,
                );
            }
            draw_dot(ui, dc, tab, center_x, center_y, dot, behind_dot, dpi);
            // A shrunk tab keeps its letters and drops the sound bars.
            let room = rect.right - rect.left - padding * 2 - s(15.0);
            let sound =
                (tab.audible || tab.muted || tab.paused) && room >= s(SOUND_WIDTH) + letters;
            let zones = sound.then(|| draw_sound(dc, tab, center_x, rect, dot, dpi));
            let label = RECT {
                left: rect.left + padding + s(15.0) + if sound { s(SOUND_WIDTH) } else { 0 },
                right: rect.right - padding,
                ..rect
            };
            ui.sound_rects.push(zones);
            if label.right > label.left {
                let ink = if tab.active {
                    palette.ink
                } else if tab.paired {
                    palette.muted
                } else {
                    palette.faint
                };
                text(dc, tab_title(tab), label, ink);
            }
            ui.tab_rects.push(rect);
        }
        SelectClipRgn(dc, None);
    }
}

#[cfg(test)]
mod tests {
    use super::display_url;
    use super::native::SWITCHES;
    use crate::customization::CustomizationConfig;

    #[test]
    fn every_switch_has_its_own_id_and_field() {
        let mut config = CustomizationConfig::default();
        let mut ids: Vec<usize> = SWITCHES.iter().map(|(id, _, _)| *id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), SWITCHES.len());
        // Flipping one switch must change only that switch.
        for (index, (_, label, field)) in SWITCHES.iter().enumerate() {
            let value = field(&mut config);
            *value = !*value;
            for (other, (_, _, other_field)) in SWITCHES.iter().enumerate() {
                let mut defaults = CustomizationConfig::default();
                let differs = *other_field(&mut config) != *other_field(&mut defaults);
                assert_eq!(differs, index == other, "{label}");
            }
            let value = field(&mut config);
            *value = !*value;
        }
    }

    #[test]
    fn addresses_show_host_path_and_query() {
        assert_eq!(display_url("still:home"), "");
        assert_eq!(display_url("https://example.com/"), "example.com");
        assert_eq!(
            display_url("http://localhost:8080/search?q=a+b#top"),
            "localhost:8080/search?q=a+b"
        );
        assert_eq!(display_url("about:blank"), "about:blank");
    }
}
