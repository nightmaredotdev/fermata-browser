//! The user's own extensions: Chromium extensions put in `%APPDATA%\Fermata\extensions`,
//! each an unpacked folder holding its `manifest.json`. They are listed under Pages >
//! Extensions in the settings menu, on until turned off there (turned-off names are kept
//! in `extensionsOff`). Changes apply with the engine starting again.
//!
//! The engine has no toolbar for them, so an extension's popup or options page opens as
//! a tab, from the same menu. Their settings live in the session profile, which is
//! deleted on close, so they start fresh every run, as uBlock Origin Lite does. Isolated
//! tabs are InPrivate, where the engine runs no extensions.

use crate::state;
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2BrowserExtension, ICoreWebView2Profile7,
};
use webview2_com::{
    BrowserExtensionRemoveCompletedHandler, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler,
};
use windows::core::HSTRING;

thread_local! {
    /// Extensions loaded in this run: folder name and extension id.
    static LOADED: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

pub fn folder() -> PathBuf {
    state::config_path("extensions")
}

/// The extensions in the folder, by folder name, sorted.
pub fn found() -> Vec<String> {
    let mut found: Vec<String> = fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join("manifest.json").is_file())
        .filter_map(|path| Some(path.file_name()?.to_str()?.to_owned()))
        .collect();
    found.sort();
    found
}

/// Whether `name` was turned off.
pub fn is_off(name: &str) -> bool {
    state::with(|browser| {
        browser
            .config
            .webpage
            .extensions_off
            .iter()
            .any(|off| off == name)
    })
    .unwrap_or(false)
}

/// Whether any unpacked extension is on (the engine then allows extensions).
pub fn any_on() -> bool {
    found().iter().any(|name| !is_off(name))
}

/// Loads the extensions that are on into the main profile (at its first page after the
/// engine starts). Those added earlier in this run and turned off since are removed: the
/// session profile keeps what was added until Fermata closes. `done` runs once each has
/// loaded or failed, so the first page already has them.
pub fn load(profile: &ICoreWebView2Profile7, done: Box<dyn FnOnce()>) {
    let wanted: Vec<String> = found().into_iter().filter(|name| !is_off(name)).collect();
    let stale: Vec<String> = LOADED.with(|loaded| {
        let mut loaded = loaded.borrow_mut();
        let stale = loaded
            .iter()
            .filter(|(name, _)| !wanted.contains(name))
            .map(|(_, id)| id.clone())
            .collect();
        loaded.retain(|(name, _)| wanted.contains(name));
        stale
    });
    if !stale.is_empty() {
        let handler =
            ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |_, list| {
                let Some(list) = list else {
                    return Ok(());
                };
                let mut count = 0;
                unsafe { list.Count(&mut count)? };
                for index in 0..count {
                    let extension = unsafe { list.GetValueAtIndex(index)? };
                    if id_of(&extension).is_some_and(|id| stale.contains(&id)) {
                        let done =
                            BrowserExtensionRemoveCompletedHandler::create(Box::new(|_| Ok(())));
                        let _ = unsafe { extension.Remove(&done) };
                    }
                }
                Ok(())
            }));
        let _ = unsafe { profile.GetBrowserExtensions(&handler) };
    }
    // How many are still loading, and what runs after the last.
    let left: Left = std::rc::Rc::new(RefCell::new((wanted.len(), Some(done))));
    let one_done = |left: &Left| {
        let done = {
            let mut left = left.borrow_mut();
            left.0 = left.0.saturating_sub(1);
            if left.0 == 0 {
                left.1.take()
            } else {
                None
            }
        };
        if let Some(done) = done {
            done();
        }
    };
    if wanted.is_empty() {
        return one_done(&left);
    }
    for name in wanted {
        let path = HSTRING::from(folder().join(&name).as_os_str());
        let waiting = left.clone();
        let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(
            move |result, extension| {
                if let Some(id) = result.ok().and(extension).as_ref().and_then(id_of) {
                    LOADED.with(|loaded| {
                        let mut loaded = loaded.borrow_mut();
                        loaded.retain(|(other, _)| *other != name);
                        loaded.push((name.clone(), id));
                    });
                }
                one_done(&waiting);
                Ok(())
            },
        ));
        if unsafe { profile.AddBrowserExtension(&path, &handler) }.is_err() {
            one_done(&left);
        }
    }
}

/// Extensions still loading, and what runs after the last (see `load`).
type Left = std::rc::Rc<RefCell<(usize, Option<Box<dyn FnOnce()>>)>>;

fn id_of(extension: &ICoreWebView2BrowserExtension) -> Option<String> {
    unsafe {
        let mut id = windows::core::PWSTR::null();
        extension.Id(&mut id).ok()?;
        let text = id.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(id.0 as *const _));
        text
    }
}

/// The page an extension shows instead of a toolbar popup: its options page, else its
/// popup. Only for a loaded extension.
pub fn page(name: &str) -> Option<String> {
    let id = LOADED.with(|loaded| {
        loaded
            .borrow()
            .iter()
            .find(|(loaded, _)| loaded == name)
            .map(|(_, id)| id.clone())
    })?;
    let manifest = crate::json::parse(fs::read(folder().join(name).join("manifest.json")).ok()?)?;
    let page = [
        &manifest["options_ui"]["page"],
        &manifest["options_page"],
        &manifest["action"]["default_popup"],
        &manifest["browser_action"]["default_popup"],
    ]
    .into_iter()
    .find_map(|value| value.as_str())?;
    Some(format!(
        "chrome-extension://{id}/{}",
        page.trim_start_matches('/')
    ))
}

/// Opens the folder in Explorer, made if it is not there yet.
pub fn open_folder() {
    let folder = folder();
    let _ = fs::create_dir_all(&folder);
    let folder = HSTRING::from(folder.as_os_str());
    crate::window::shell_open(
        windows::core::PCWSTR(folder.as_ptr()),
        windows::core::PCWSTR::null(),
    );
}

/// Whether an address is a page of one of the user's loaded extensions, which tabs may
/// open.
pub fn is_own_page(url: &url::Url) -> bool {
    url.scheme() == "chrome-extension"
        && url.host_str().is_some_and(|host| {
            LOADED.with(|loaded| loaded.borrow().iter().any(|(_, id)| id == host))
        })
}
