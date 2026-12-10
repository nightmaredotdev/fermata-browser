#![windows_subsystem = "windows"]

mod bookmarks;
mod browser;
#[cfg(test)]
mod checks;
mod clipboard;
mod customization;
mod default_browser;
mod engine;
mod find;
mod glance;
mod keep;
mod keepass;
mod lists;
mod memory;
mod notes;
mod panel;
mod pip;
mod privacy;
mod profile;
mod site;
mod split;
mod state;
mod toolbar;
mod ublock;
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
                &HSTRING::from("Still"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

/// Windows draws popup menus (the settings menu, right-click in text boxes) dark, to
/// match Still. uxtheme's SetPreferredAppMode (ordinal 135, 2 = always dark) and
/// FlushMenuThemes (136) are undocumented but stable since Windows 10 1903, and used
/// by Explorer itself; if they are missing, menus simply stay light.
unsafe fn dark_menus() {
    let Ok(uxtheme) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else {
        return;
    };
    let (Some(set_mode), Some(flush)) = (
        GetProcAddress(uxtheme, PCSTR(135usize as *const u8)),
        GetProcAddress(uxtheme, PCSTR(136usize as *const u8)),
    ) else {
        return;
    };
    type Found = unsafe extern "system" fn() -> isize;
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemes = unsafe extern "system" fn();
    let set_mode = std::mem::transmute::<Found, SetPreferredAppMode>(set_mode);
    let flush = std::mem::transmute::<Found, FlushMenuThemes>(flush);
    set_mode(2);
    flush();
}

/// Hands a link to a Still already running (another app opened it, with Still as the
/// default browser), so it opens as a tab there. False if none answered.
fn forward_link(link: &str) -> bool {
    unsafe {
        let Ok(running) = FindWindowW(w!("StillWindow"), PCWSTR::null()) else {
            return false;
        };
        let mut process = 0;
        GetWindowThreadProcessId(running, Some(&mut process));
        // This start was the user's action, so it may let Still come to the front.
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
        dark_menus();
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|error| format!("Could not initialize COM: {error}"))?;
    }

    let config_dir = std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .ok_or("Could not find the AppData folder.")?
        .join("org.stillbrowser.app");
    let config = customization::load_or_create(&config_dir)?;
    let (session_dir, session_lock) = privacy::create_session_directory()?;
    state::init(state::Browser::new(
        session_dir,
        session_lock,
        config_dir,
        config,
    ));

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
    window::run_loop();
    // An address Still copied does not outlive it on the clipboard.
    clipboard::clear();

    // The engine has exited (or did not answer in time); its profile can go now.
    if let Some(mut browser) = state::take() {
        let lock = browser.session_lock.take();
        let dir = browser.session_dir.clone();
        profile::save(&browser.config_dir, &dir);
        drop(browser);
        privacy::remove_session(&dir, lock);
    }
    Ok(())
}
