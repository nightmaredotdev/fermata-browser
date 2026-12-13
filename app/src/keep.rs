//! Sites kept signed in. Fermata's profile is thrown away when it closes, which signs
//! out of every site; for the sites listed in `keepSignedIn` (chosen from the menu),
//! the lasting cookies (the ones a "remember me" sign-in sets) are kept in
//! `signed-in.bin`, encrypted for the Windows user (DPAPI), and put back the first time
//! the engine starts. So is the local storage of the kept sites' pages, where some
//! sites (Discord) keep their sign-in instead of a cookie: it is put back by a script
//! that runs before the site's own, once per run (see `add_storage`). Cookies that end
//! with the session, and other site storage, are not kept, as in any browser closed
//! and opened again.
//!
//! The file is written after a page of a kept site finishes loading, before one is
//! frozen in the background, on leaving Fermata for another app (at most once a
//! minute, see `save_soon`), and when Fermata closes with a page open, reading every
//! kept page open and awake. Isolated tabs never read or write it. Those sites' cookies
//! are also left alone while Fermata runs, when sites not open in a tab are forgotten.

use crate::json::{json, Map, Value};
use crate::{privacy, site, state};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use url::Url;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2CookieList, ICoreWebView2_2, ICoreWebView2_3,
    COREWEBVIEW2_COOKIE_SAME_SITE_KIND,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, GetCookiesCompletedHandler,
};
use windows::core::{Interface, HSTRING};

const FILE: &str = "signed-in.bin";

/// How often at most the sign-ins are saved on leaving Fermata for another app.
const SAVE_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// Fermata's window lost the focus to another app: the kept sign-ins are saved, at
/// most once a minute. Sites renew their cookies without loading a page (Google every
/// few minutes), so a run that ends without closing normally loses little.
pub fn save_soon() {
    thread_local! {
        static LAST: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    }
    if kept_sites().is_empty() || LAST.get().is_some_and(|last| last.elapsed() < SAVE_EVERY) {
        return;
    }
    LAST.set(Some(std::time::Instant::now()));
    crate::browser::run(crate::browser::Action::SaveSignIns);
}

/// What runs once saving is over.
type Then = Rc<RefCell<Option<Box<dyn FnOnce()>>>>;

thread_local! {
    /// The saved cookies were put back (once per run: the profile keeps them after).
    static RESTORED: Cell<bool> = const { Cell::new(false) };
    /// Saved local storage not put back yet this run, by origin, with the views holding
    /// the script that puts it back and that script's id there.
    static WAITING: RefCell<Vec<Waiting>> = const { RefCell::new(Vec::new()) };
}

struct Waiting {
    origin: String,
    script: String,
    views: Vec<(ICoreWebView2, Rc<RefCell<Option<String>>>)>,
}

/// The most local storage kept for one origin, in characters, and for one item.
const STORAGE_MAX: usize = 1 << 20;
const ITEM_MAX: usize = 1 << 17;

/// What `signed-in.bin` holds: the kept cookies, and the kept local storage by origin.
/// (An older file is the list of cookies alone.)
fn read() -> (Vec<Value>, Map) {
    let saved = fs::read(path())
        .ok()
        .and_then(|sealed| crate::keepass::dpapi(&sealed, false))
        .and_then(|json| crate::json::parse(&json));
    match saved {
        Some(Value::Array(cookies)) => (cookies, Map::new()),
        Some(mut file) => (
            match file["cookies"].take() {
                Value::Array(cookies) => cookies,
                _ => Vec::new(),
            },
            match file["storage"].take() {
                Value::Object(storage) => storage,
                _ => Map::new(),
            },
        ),
        _ => (Vec::new(), Map::new()),
    }
}

fn origin_site(origin: &str) -> String {
    Url::parse(origin)
        .map(|url| site::site_of(&url))
        .unwrap_or_default()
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
    let (cookies, storage) = read();
    WAITING.with(|waiting| {
        *waiting.borrow_mut() = storage
            .into_iter()
            .filter(|(origin, _)| sites.contains(&origin_site(origin)))
            .map(|(origin, items)| Waiting {
                // Written before the site's own scripts run, on its pages only.
                script: format!(
                    "if(location.origin==={})try{{for(const[k,v]of {})localStorage.setItem(k,v)}}catch(e){{}}",
                    Value::from(origin.as_str()).to_string(),
                    items.to_string()
                ),
                origin,
                views: Vec::new(),
            })
            .collect();
    });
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
    // Fermata has no console to report a failure on (and the code to print one would
    // cost kilobytes); what failed is simply left out.
    let _ = result;
}

/// Gives a new view of the main profile the scripts that put saved local storage back,
/// while some is waiting (see `restore`).
pub fn add_storage(core: &ICoreWebView2, tab: u64) {
    if !main_profile(tab) {
        return;
    }
    WAITING.with(|waiting| {
        for entry in waiting.borrow_mut().iter_mut() {
            let id = Rc::new(RefCell::new(None));
            let slot = id.clone();
            let done = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                move |result, made| {
                    if result.is_ok() {
                        *slot.borrow_mut() = Some(made);
                    }
                    Ok(())
                },
            ));
            let added = unsafe {
                core.AddScriptToExecuteOnDocumentCreated(
                    &HSTRING::from(entry.script.as_str()),
                    &done,
                )
            };
            if added.is_ok() {
                entry.views.push((core.clone(), id));
            }
        }
    });
}

/// A page of `origin` loaded: its saved local storage is back, so the script that put
/// it back leaves every view, and a later sign-out stays signed out.
fn storage_back(origin: &str) {
    let done = WAITING.with(|waiting| {
        let mut waiting = waiting.borrow_mut();
        let index = waiting.iter().position(|entry| entry.origin == origin)?;
        Some(waiting.remove(index))
    });
    for (core, id) in done.map(|entry| entry.views).unwrap_or_default() {
        if let Some(id) = id.borrow().as_ref() {
            unsafe {
                let _ = core.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id.as_str()));
            }
        }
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
    // This page and the other kept pages open, but not those suspended: they cannot
    // answer, and were saved as they froze (see `browser::freeze_timer`).
    let pages: Vec<_> = std::iter::once(core.clone())
        .chain(
            state::with(|browser| {
                browser
                    .tabs
                    .iter()
                    .filter(|other| other.id != tab && other.jar.is_none())
                    .filter_map(|other| Some(other.live_view()?.core))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default(),
        )
        .filter(awake)
        .filter_map(|page| Some((kept_origin(&page)?, page)))
        .collect();
    let result = unsafe {
        core.cast::<ICoreWebView2_2>()
            .and_then(|core| core.CookieManager())
            .and_then(|manager| {
                manager.GetCookies(
                    &HSTRING::new(),
                    &GetCookiesCompletedHandler::create(Box::new(move |result, list| {
                        let Some(list) = list.filter(|_| result.is_ok()) else {
                            finish(&pending);
                            return Ok(());
                        };
                        let cookies = cookies_of(&list);
                        let pending = pending.clone();
                        read_pages(
                            pages,
                            Vec::new(),
                            Box::new(move |read| {
                                write(cookies, read);
                                let then = pending.borrow_mut().take();
                                if let Some(then) = then {
                                    then();
                                }
                            }),
                        );
                        Ok(())
                    })),
                )
            })
    };
    if result.is_err() {
        finish(&then);
    }
}

/// Local storage read from pages: their origins and items.
type Pages = Vec<(String, Value)>;

/// Reads the local storage of `pages` (with their origins) one by one, then gives
/// `done` what was read. Through the developer protocol, so the pages are not marked.
fn read_pages(
    mut pages: Vec<(String, ICoreWebView2)>,
    mut read: Pages,
    done: Box<dyn FnOnce(Pages)>,
) {
    let Some((origin, page)) = pages.pop() else {
        return done(read);
    };
    storage_back(&origin);
    let id = json!({ "storageId": { "securityOrigin": origin, "isLocalStorage": true } });
    privacy::devtools(
        &page,
        "DOMStorage.getDOMStorageItems",
        id,
        move |_, reply| {
            // No reply leaves what was saved for the origin before.
            if let Some(reply) = reply {
                read.push((origin, kept_items(&reply["entries"])));
            }
            read_pages(pages, read, done);
        },
    );
}

fn awake(page: &ICoreWebView2) -> bool {
    let mut suspended = Default::default();
    page.cast::<ICoreWebView2_3>()
        .and_then(|page| unsafe { page.IsSuspended(&mut suspended) })
        .is_ok_and(|()| !suspended.as_bool())
}

/// The origin of the page in `core`, if its site is kept.
pub fn kept_origin(core: &ICoreWebView2) -> Option<String> {
    let url = privacy::source(core)?;
    (matches!(url.scheme(), "http" | "https") && is_kept(&site::site_of(&url)))
        .then(|| url.origin().ascii_serialization())
}

/// Local storage items to keep: all but very large ones, up to `STORAGE_MAX` in all.
fn kept_items(entries: &Value) -> Value {
    let mut total = 0;
    let mut kept = Vec::new();
    for entry in entries.as_array().into_iter().flatten() {
        let (Some(key), Some(value)) = (entry[0].as_str(), entry[1].as_str()) else {
            continue;
        };
        let size = key.len() + value.len();
        if size > ITEM_MAX || total + size > STORAGE_MAX {
            continue;
        }
        total += size;
        kept.push(json!([key, value]));
    }
    Value::Array(kept)
}

/// The kept sites' lasting cookies in the engine's list.
fn cookies_of(list: &ICoreWebView2CookieList) -> Option<Vec<Value>> {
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
    result.ok().map(|()| cookies)
}

/// Writes the file: these cookies, and the saved local storage with the `pages` read
/// (origins and items) replacing what was there for those origins. Nothing of a site no
/// longer kept stays.
fn write(cookies: Option<Vec<Value>>, pages: Pages) {
    let Some(cookies) = cookies else {
        return;
    };
    let sites = kept_sites();
    let (_, mut storage) = read();
    for (origin, items) in pages {
        storage.retain(|(known, _)| *known != origin);
        storage.push((origin, items));
    }
    storage.retain(|(origin, items)| {
        sites.contains(&origin_site(origin))
            && items.as_array().is_some_and(|items| !items.is_empty())
    });
    let path = path();
    if cookies.is_empty() && storage.is_empty() {
        let _ = fs::remove_file(path);
        return;
    }
    let file = json!({ "cookies": cookies, "storage": Value::Object(storage) });
    let Some(sealed) = crate::keepass::dpapi(file.to_string().as_bytes(), true) else {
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
