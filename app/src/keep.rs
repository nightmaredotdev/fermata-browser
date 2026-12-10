//! Sites kept signed in. Fermata's profile is thrown away when it closes, which signs
//! out of every site; for the sites listed in `keepSignedIn` (chosen from the menu),
//! the lasting cookies (the ones a "remember me" sign-in sets) are kept in
//! `signed-in.bin`, encrypted for the Windows user (DPAPI), and put back the first time
//! the engine starts. Cookies that end with the session, and other site storage, are
//! not kept, as in any browser closed and opened again.
//!
//! The file is written after a page of a kept site finishes loading, and when Fermata
//! closes with a page open. Isolated tabs never read or write it. Those sites' cookies
//! are also left alone while Fermata runs, when sites not open in a tab are forgotten.

use crate::{privacy, site, state};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use url::Url;
use webview2_com::GetCookiesCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2CookieList, ICoreWebView2_2, COREWEBVIEW2_COOKIE_SAME_SITE_KIND,
};
use windows::core::{Interface, HSTRING};

const FILE: &str = "signed-in.bin";

/// What runs once saving is over.
type Then = Rc<RefCell<Option<Box<dyn FnOnce()>>>>;

thread_local! {
    /// The saved cookies were put back (once per run: the profile keeps them after).
    static RESTORED: Cell<bool> = const { Cell::new(false) };
}

fn path() -> PathBuf {
    state::with(|browser| browser.config_dir.join(FILE)).unwrap_or_default()
}

fn kept_sites() -> Vec<String> {
    state::with(|browser| browser.config.privacy.keep_signed_in.clone()).unwrap_or_default()
}

/// The site a cookie belongs to, from its domain (`.accounts.example.com`).
fn site_of_domain(domain: &str) -> String {
    Url::parse(&format!("https://{}/", domain.trim_start_matches('.')))
        .map(|url| site::site_of(&url))
        .unwrap_or_default()
}

pub fn is_kept(site: &str) -> bool {
    !site.is_empty()
        && state::with(|browser| {
            browser
                .config
                .privacy
                .keep_signed_in
                .iter()
                .any(|kept| kept == site)
        })
        .unwrap_or(false)
}

/// Whether the view of tab `id` uses the main profile (not an isolated tab's).
fn main_profile(id: u64) -> bool {
    state::with(|browser| browser.tab(id).is_some_and(|tab| tab.jar.is_none())).unwrap_or(false)
}

/// Puts the saved cookies back, before the first page of this run loads.
pub fn restore(core: &ICoreWebView2, tab: u64) {
    if RESTORED.get() || !main_profile(tab) {
        return;
    }
    RESTORED.set(true);
    let sites = kept_sites();
    if sites.is_empty() {
        return;
    }
    let Some(cookies) = fs::read(path())
        .ok()
        .and_then(|sealed| crate::keepass::dpapi(&sealed, false))
        .and_then(|json| serde_json::from_slice::<Vec<Value>>(&json).ok())
    else {
        return;
    };
    let now = unix_now();
    let result = (|| -> windows::core::Result<()> {
        let manager = unsafe { core.cast::<ICoreWebView2_2>()?.CookieManager()? };
        for cookie in &cookies {
            let text = |index: usize| cookie[index].as_str().unwrap_or_default();
            let expires = cookie[4].as_f64().unwrap_or(0.0);
            if expires < now || !sites.contains(&site_of_domain(text(2))) {
                continue;
            }
            unsafe {
                let made = manager.CreateCookie(
                    &HSTRING::from(text(0)),
                    &HSTRING::from(text(1)),
                    &HSTRING::from(text(2)),
                    &HSTRING::from(text(3)),
                )?;
                made.SetExpires(expires)?;
                made.SetIsHttpOnly(cookie[5].as_bool().unwrap_or(false))?;
                made.SetIsSecure(cookie[6].as_bool().unwrap_or(false))?;
                made.SetSameSite(COREWEBVIEW2_COOKIE_SAME_SITE_KIND(
                    cookie[7].as_i64().unwrap_or(0) as i32,
                ))?;
                let _ = manager.AddOrUpdateCookie(&made);
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        eprintln!("Fermata could not restore kept sign-ins: {error}");
    }
}

/// Saves the kept sites' lasting cookies through the view of tab `id`, then runs
/// `then` (also when there is nothing to save or saving fails).
pub fn save(core: &ICoreWebView2, tab: u64, then: impl FnOnce() + 'static) {
    if !main_profile(tab) {
        return then();
    }
    // Shared, so `then` runs whether the reply comes or the call fails at once.
    let then: Then = Rc::new(RefCell::new(Some(Box::new(then))));
    let finish = |then: &Then| {
        let then = then.borrow_mut().take();
        if let Some(then) = then {
            then();
        }
    };
    let pending = then.clone();
    let result = unsafe {
        core.cast::<ICoreWebView2_2>()
            .and_then(|core| core.CookieManager())
            .and_then(|manager| {
                manager.GetCookies(
                    &HSTRING::new(),
                    &GetCookiesCompletedHandler::create(Box::new(move |result, list| {
                        if let (Ok(()), Some(list)) = (result, list) {
                            write(&list);
                        }
                        finish(&pending);
                        Ok(())
                    })),
                )
            })
    };
    if let Err(error) = result {
        eprintln!("Fermata could not save kept sign-ins: {error}");
        finish(&then);
    }
}

fn write(list: &ICoreWebView2CookieList) {
    let sites = kept_sites();
    let mut cookies = Vec::new();
    let result = (|| -> windows::core::Result<()> {
        let mut count = 0;
        unsafe { list.Count(&mut count)? };
        for index in 0..count {
            let cookie = unsafe { list.GetValueAtIndex(index)? };
            let text = |read: &dyn Fn(&mut windows::core::PWSTR) -> windows::core::Result<()>| {
                privacy::read_text(|raw| read(raw)).unwrap_or_default()
            };
            let domain = text(&|raw| unsafe { cookie.Domain(raw) });
            let mut session = Default::default();
            unsafe { cookie.IsSession(&mut session)? };
            if session.as_bool() || !sites.contains(&site_of_domain(&domain)) {
                continue;
            }
            let (mut expires, mut http_only, mut secure) =
                (0.0, Default::default(), Default::default());
            let mut same_site = COREWEBVIEW2_COOKIE_SAME_SITE_KIND(0);
            unsafe {
                cookie.Expires(&mut expires)?;
                cookie.IsHttpOnly(&mut http_only)?;
                cookie.IsSecure(&mut secure)?;
                cookie.SameSite(&mut same_site)?;
            }
            cookies.push(json!([
                text(&|raw| unsafe { cookie.Name(raw) }),
                text(&|raw| unsafe { cookie.Value(raw) }),
                domain,
                text(&|raw| unsafe { cookie.Path(raw) }),
                expires,
                http_only.as_bool(),
                secure.as_bool(),
                same_site.0,
            ]));
        }
        Ok(())
    })();
    if result.is_err() {
        return;
    }
    let path = path();
    if cookies.is_empty() {
        let _ = fs::remove_file(path);
        return;
    }
    let Some(sealed) = crate::keepass::dpapi(Value::Array(cookies).to_string().as_bytes(), true)
    else {
        return;
    };
    let temporary = path.with_extension("tmp");
    if fs::write(&temporary, sealed).is_ok() {
        let _ = fs::rename(&temporary, &path);
    }
}

fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}
