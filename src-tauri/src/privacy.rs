//! The temporary profile, and everything Still sets up on each tab's view: settings,
//! the ad and cookie hooks, permission refusals and the events that feed the toolbar.

use crate::{browser, state, state::View};
use std::{
    cell::RefCell,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    rc::Rc,
};
use url::Url;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    ContainsFullScreenElementChangedEventHandler, DocumentTitleChangedEventHandler,
    DownloadStartingEventHandler, ExecuteScriptCompletedHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, SourceChangedEventHandler, StateChangedEventHandler,
    WebResourceRequestedEventHandler, WindowCloseRequestedEventHandler,
};
use windows::core::{Interface, BOOL, HSTRING, PWSTR};

const CONSENT_SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/consent.js"));
const YOUTUBE_SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/youtube.js"));
const COSMETIC_SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/cosmetic.js"));

pub fn create_session_directory() -> Result<(PathBuf, File), String> {
    let root = std::env::temp_dir().join("still-browser-sessions");
    fs::create_dir_all(&root)
        .map_err(|error| format!("Could not create the temporary session root: {error}"))?;
    remove_stale_sessions(&root);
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
    Ok((session, lock))
}

fn remove_stale_sessions(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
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
                let _ = fs::remove_dir_all(path);
            }
        }
    }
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

/// Matches a key press in a page or the address box against the configured shortcuts.
/// Returns the action name, if any.
pub fn forwarded_shortcut(key: u32) -> Option<&'static str> {
    use crate::customization::{MOD_ALT, MOD_CTRL, MOD_META, MOD_SHIFT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    };
    let held = |vk: VIRTUAL_KEY| unsafe { GetKeyState(vk.0 as i32) < 0 };
    let mods = (held(VK_CONTROL) as u8 * MOD_CTRL)
        | (held(VK_SHIFT) as u8 * MOD_SHIFT)
        | (held(VK_MENU) as u8 * MOD_ALT)
        | ((held(VK_LWIN) || held(VK_RWIN)) as u8 * MOD_META);
    state::with(|browser| {
        browser
            .shortcut_keys
            .iter()
            .find(|(_, combo)| *combo == (key, mods))
            .map(|(action, _)| *action)
    })
    .flatten()
}

/// Every request kind except documents: top-level pages are never filtered, and frame
/// documents are handled by the frame-navigation hook instead.
const FILTERED_REQUEST_CONTEXTS: std::ops::RangeInclusive<i32> = 2..=16;

/// The ad and cookie hook only receives requests while blocking is on; without a filter
/// WebView2 never calls into Still for them.
unsafe fn set_request_filters(core: &ICoreWebView2, enabled: bool) -> windows::core::Result<()> {
    let filter = HSTRING::from("*");
    for context in FILTERED_REQUEST_CONTEXTS {
        let context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT(context);
        if enabled {
            core.AddWebResourceRequestedFilter(&filter, context)?;
        } else {
            core.RemoveWebResourceRequestedFilter(&filter, context)?;
        }
    }
    Ok(())
}

fn read_text(read: impl FnOnce(&mut PWSTR) -> windows::core::Result<()>) -> Option<String> {
    let mut raw = PWSTR::null();
    read(&mut raw).ok()?;
    let text = unsafe { raw.to_string() };
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(raw.0.cast())) };
    text.ok()
}

pub fn read_uri(read: impl FnOnce(&mut PWSTR) -> windows::core::Result<()>) -> Option<Url> {
    Url::parse(&read_text(read)?).ok()
}

/// Runs a script in a page without waiting for its result.
pub fn run_script(core: &ICoreWebView2, script: &str) {
    let done = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        let _ = core.ExecuteScript(&HSTRING::from(script), &done);
    }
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
    let blocking = state::with(|browser| browser.blocking()).unwrap_or(true);
    let controller = &view.controller;
    let core = &view.core;
    unsafe {
        // What a new view shows before its page paints, so it never flashes white.
        if let Ok(controller2) = controller.cast::<ICoreWebView2Controller2>() {
            let _ = controller2.SetDefaultBackgroundColor(background);
        }

        let settings = core.Settings()?;
        let settings4: ICoreWebView2Settings4 = settings.cast()?;
        settings4.SetIsPasswordAutosaveEnabled(false)?;
        settings4.SetIsGeneralAutofillEnabled(false)?;
        settings4.SetAreDevToolsEnabled(false)?;
        settings4.SetAreHostObjectsAllowed(false)?;
        settings4.SetIsWebMessageEnabled(false)?;

        let core13: ICoreWebView2_13 = core.cast()?;
        let profile6: ICoreWebView2Profile6 = core13.Profile()?.cast()?;
        profile6.SetPreferredTrackingPreventionLevel(if blocking {
            COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT
        } else {
            COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE
        })?;
        profile6.SetIsPasswordAutosaveEnabled(false)?;
        profile6.SetIsGeneralAutofillEnabled(false)?;

        add_script(core, CONSENT_SCRIPT)?;
        // YouTube's video ads come from its own servers and some sites re-insert ads, so
        // the request blocker cannot stop them; these scripts remove or hide them instead.
        if blocking {
            add_script(core, YOUTUBE_SCRIPT)?;
            add_script(core, COSMETIC_SCRIPT)?;
        }

        // Tabs only show web pages; anything else is refused.
        let mut token = 0;
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                match read_uri(|raw| args.Uri(raw)) {
                    Some(url) if browser::is_allowed_navigation(&url) => browser::page_started(tab),
                    _ => args.SetCancel(true)?,
                }
                Ok(())
            })),
            &mut token,
        )?;

        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                browser::page_finished(tab);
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

        // With blocking on, ad frames are cancelled before their document or
        // subresources load.
        core.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let Some(url) = read_uri(|raw| args.Uri(raw)) else {
                    return Ok(());
                };
                let blocking = state::with(|browser| browser.blocking()).unwrap_or(true);
                if blocking && crate::blocker::should_block_parsed(&url) {
                    args.SetCancel(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;

        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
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
                if let Some(action) = forwarded_shortcut(key) {
                    args.SetHandled(true)?;
                    browser::shortcut(action);
                }
                Ok(())
            })),
            &mut token,
        )?;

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
                if user_initiated.as_bool() && sized && web {
                    browser::open_popup(tab, url, args.clone(), args.GetDeferral()?);
                } else {
                    browser::queue_sleeping_tab(url);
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

        // Notification and location prompts are refused without asking.
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                    args.PermissionKind(&mut kind)?;
                    if kind == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS
                        || kind == COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION
                    {
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        // Downloads go to the Downloads folder without WebView2's download panel; the
        // toolbar reports each start and end.
        let core4: ICoreWebView2_4 = core.cast()?;
        core4.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                args.SetHandled(true)?;
                let path = read_text(|raw| args.ResultFilePath(raw)).unwrap_or_default();
                let name = Path::new(&path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "file".into());
                browser::download_started(tab, &name);
                let operation = args.DownloadOperation()?;
                let mut state_token = 0;
                operation.add_StateChanged(
                    &StateChangedEventHandler::create(Box::new(move |sender, _| {
                        let Some(sender) = sender else {
                            return Ok(());
                        };
                        let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                        sender.State(&mut state)?;
                        if state != COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
                            let saved = state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED;
                            browser::download_finished(tab, &name, saved);
                        }
                        Ok(())
                    })),
                    &mut state_token,
                )?;
                Ok(())
            })),
            &mut token,
        )?;

        // The top-level site is read once per navigation, not once per request.
        let top_site: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
        let source_site = top_site.clone();
        core.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(sender) = sender {
                    let url = read_uri(|raw| sender.Source(raw));
                    *source_site.borrow_mut() = url
                        .as_ref()
                        .map(crate::blocker::site_of)
                        .unwrap_or_default();
                    if let Some(url) = url {
                        browser::address_changed(tab, &url);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        let core2: ICoreWebView2_2 = core.cast()?;
        let response_environment = core2.Environment()?;
        let cookie_header = HSTRING::from("Cookie");
        let blocked_reason = HSTRING::from("Blocked by Still");
        let blocked_headers =
            HSTRING::from("Cache-Control: no-store\r\nContent-Type: text/plain\r\n");
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let request = args.Request()?;
                let Some(request_url) = read_uri(|raw| request.Uri(raw)) else {
                    return Ok(());
                };
                if crate::blocker::should_block_parsed(&request_url) {
                    let response = response_environment.CreateWebResourceResponse(
                        None,
                        204,
                        &blocked_reason,
                        &blocked_headers,
                    )?;
                    args.SetResponse(&response)?;
                } else if crate::blocker::is_third_party_to(&request_url, &top_site.borrow()) {
                    let _ = request.Headers()?.RemoveHeader(&cookie_header);
                }
                Ok(())
            })),
            &mut token,
        )?;
        if blocking {
            set_request_filters(core, true)?;
        }
    }
    Ok(())
}

/// Applies a changed blocking setting to a live tab.
pub fn apply_optional_protections(core: &ICoreWebView2, ad_tracker_blocking: bool) {
    let result = (|| -> windows::core::Result<()> {
        unsafe {
            let core13: ICoreWebView2_13 = core.cast()?;
            let profile6: ICoreWebView2Profile6 = core13.Profile()?.cast()?;
            profile6.SetPreferredTrackingPreventionLevel(if ad_tracker_blocking {
                COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT
            } else {
                COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE
            })?;
            set_request_filters(core, ad_tracker_blocking)
        }
    })();
    if let Err(error) = result {
        eprintln!("Still could not update tracking prevention: {error}");
    }
}
