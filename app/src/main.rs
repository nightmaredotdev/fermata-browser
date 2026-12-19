#![windows_subsystem = "windows"]

mod bookmarks;
mod browser;
#[cfg(test)]
mod checks;
mod clipboard;
mod customization;
mod default_browser;
mod engine;
mod extensions;
mod find;
mod glance;
mod json;
mod keep;
mod keepass;
mod lists;
mod memory;
mod notes;
mod panel;
mod pip;
mod privacy;
mod profile;
mod recovery;
mod site;
mod split;
mod state;
mod toolbar;
mod ublock;
mod uia;
mod update;
mod window;

use windows::core::{w, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, MessageBoxW,
    SendMessageTimeoutW, MB_ICONERROR, MB_OK, SMTO_ABORTIFHUNG, WM_COPYDATA,
};

fn main() {
    if let Err(error) = run() {
        unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(error),
                &HSTRING::from("Fermata"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

/// Popup menus (the settings menu, right-click in text boxes) match the theme: light,
/// dark, or Windows' setting for apps. uxtheme's SetPreferredAppMode (ordinal 135;
/// 1 follows Windows, 2 is dark, 3 light), RefreshImmersiveColorPolicyState (104) and
/// FlushMenuThemes (136) are undocumented but stable since Windows 10 1903, and used by
/// Explorer itself; if they are missing, menus simply stay light.
pub fn set_menu_theme() {
    use customization::Theme;
    let mode = match state::with(|browser| browser.config.theme).unwrap_or_default() {
        Theme::Windows => 1,
        Theme::Dark => 2,
        Theme::Light => 3,
    };
    unsafe {
        let Ok(uxtheme) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        else {
            return;
        };
        let (Some(set_mode), Some(refresh), Some(flush)) = (
            GetProcAddress(uxtheme, PCSTR(135usize as *const u8)),
            GetProcAddress(uxtheme, PCSTR(104usize as *const u8)),
            GetProcAddress(uxtheme, PCSTR(136usize as *const u8)),
        ) else {
            return;
        };
        type Found = unsafe extern "system" fn() -> isize;
        type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
        type Plain = unsafe extern "system" fn();
        std::mem::transmute::<Found, SetPreferredAppMode>(set_mode)(mode);
        std::mem::transmute::<Found, Plain>(refresh)();
        std::mem::transmute::<Found, Plain>(flush)();
    }
}

/// Fermata's settings folder. Fermata was called Still: its folder is moved here on the
/// first start (bookmarks, kept sign-ins, the KeePassXC pairing, uBlock). If it cannot
/// be moved (a Still still running holds it), it is used where it is until it can.
fn settings_folder(app_data: &std::path::Path) -> std::path::PathBuf {
    let folder = app_data.join("Fermata");
    let old = app_data.join("org.stillbrowser.app");
    if !folder.exists() && old.is_dir() && std::fs::rename(&old, &folder).is_err() {
        return old;
    }
    folder
}

/// Hands a link to a Fermata already running (another app opened it, with Fermata as the
/// default browser), so it opens as a tab there. False if none answered.
fn forward_link(link: &str) -> bool {
    unsafe {
        let Ok(running) = FindWindowW(w!("FermataWindow"), PCWSTR::null()) else {
            return false;
        };
        let mut process = 0;
        GetWindowThreadProcessId(running, Some(&mut process));
        // This start was the user's action, so it may let Fermata come to the front.
        let _ = AllowSetForegroundWindow(process);
        let text: Vec<u16> = link.encode_utf16().collect();
        let data = COPYDATASTRUCT {
            dwData: window::OPEN_LINK,
            cbData: (text.len() * 2) as u32,
            lpData: text.as_ptr() as *mut _,
        };
        let mut answer = 0;
        SendMessageTimeoutW(
            running,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(std::ptr::from_ref(&data) as isize),
            SMTO_ABORTIFHUNG,
            5000,
            Some(&mut answer),
        )
        .0 != 0
            && answer == 1
    }
}

fn run() -> Result<(), String> {
    // A web address as the first argument: a link from another app.
    let link = std::env::args()
        .nth(1)
        .and_then(|arg| browser::web_link(&arg));
    if link.as_deref().is_some_and(forward_link) {
        return Ok(());
    }

    // Arguments in this variable reach WebView2's browser process and could, for
    // example, open a remote debugging port. Only measurement builds keep it.
    #[cfg(not(feature = "measure"))]
    std::env::remove_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS");

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|error| format!("Could not initialize COM: {error}"))?;
    }

    let app_data = std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .ok_or("Could not find the AppData folder.")?;
    let config_dir = settings_folder(&app_data);
    let updated_tabs = update::after_start(&config_dir);
    default_browser::rename_entries();
    let (config, set_aside) = customization::load_or_create(&config_dir)?;
    let (session_dir, session_lock, left) = privacy::create_session_directory()?;
    state::init(state::Browser::new(
        session_dir,
        session_lock,
        config_dir,
        config,
    ));

    set_menu_theme();
    let hwnd = window::create()?;
    toolbar::create(hwnd)?;
    if state::with(|browser| browser.config.privacy.hide_from_capture).unwrap_or(false) {
        window::hide_from_capture(true);
    }
    window::show();
    // uBlock Origin Lite: fetched if blocking is on but it is missing, deleted if off.
    if state::with(|browser| browser.blocking()).unwrap_or(false) {
        ublock::ensure();
    } else {
        ublock::remove();
    }
    browser::run(match link {
        Some(link) => browser::Action::OpenLink(link),
        None => browser::Action::NewTab,
    });
    match updated_tabs {
        Some(tabs) => recovery::reopen(&tabs),
        None => recovery::offer(left),
    }
    if set_aside {
        // The old file is kept as `customization::SET_ASIDE` (see CUSTOMIZATION.md).
        toolbar::toast("Settings were unreadable, so they were reset.");
    }
    window::run_loop();
    clean_up();
    update::restart_if_updated();
    Ok(())
}

/// What Fermata leaves behind is removed, once the engine has exited (or did not
/// answer in time).
fn clean_up() {
    // An address Fermata copied does not outlive it on the clipboard.
    clipboard::clear();
    if let Some(mut browser) = state::take() {
        let lock = browser.session_lock.take();
        let dir = browser.session_dir.clone();
        profile::save(&browser.config_dir, &dir);
        drop(browser);
        privacy::remove_session(&dir, lock);
    }
}

/// Windows is signing out, restarting or shutting down, and ends Fermata a few seconds
/// after this returns: Fermata closes as usual (kept sign-ins saved, the engine
/// stopped) for up to three seconds, then removes its session folder and exits, so
/// nothing is left in the Temp folder. The tabs are therefore not offered again at the
/// next start, as after a normal close.
pub fn session_ending() {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE, WM_QUIT,
    };
    browser::shutdown();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut message = MSG::default();
    'wait: while std::time::Instant::now() < deadline {
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    break 'wait;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    clean_up();
    std::process::exit(0);
}
