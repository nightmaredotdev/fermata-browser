#![windows_subsystem = "windows"]

mod blocker;
mod browser;
#[cfg(test)]
mod checks;
mod clipboard;
mod customization;
mod engine;
mod find;
mod keepass;
mod memory;
mod notes;
mod panel;
mod pip;
mod privacy;
mod profile;
mod split;
mod state;
mod toolbar;
mod window;

use windows::core::HSTRING;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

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

fn run() -> Result<(), String> {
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
    browser::run(browser::Action::NewTab);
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
