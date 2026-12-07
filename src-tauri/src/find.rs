//! Find in page, typed in the address box: the engine finds and highlights matches in
//! the active page, and the address box shows "3/12". The engine's own find bar stays
//! hidden.

use crate::{browser, toolbar};
use std::cell::RefCell;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Environment15, ICoreWebView2Find, ICoreWebView2_2, ICoreWebView2_28,
};
use webview2_com::{
    FindActiveMatchIndexChangedEventHandler, FindMatchCountChangedEventHandler,
    FindStartCompletedHandler,
};
use windows::core::{Interface, HSTRING};

struct Session {
    find: ICoreWebView2Find,
    tab: u64,
    tokens: (i64, i64),
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

/// Finds `term` in the active page, or clears the highlights when it is empty.
pub fn search(term: &str) {
    let Some((tab, view)) = browser::active_view() else {
        toolbar::set_find_label(None);
        return;
    };
    if SESSION.with(|cell| cell.borrow().as_ref().is_some_and(|s| s.tab != tab)) {
        stop();
    }
    if term.is_empty() {
        stop();
        return;
    }
    if let Err(error) = start(tab, &view.core, term) {
        stop();
        toolbar::set_find_label(None);
        toolbar::toast(&format!("Find is not available: {error}"));
    }
}

fn start(
    tab: u64,
    core: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2,
    term: &str,
) -> windows::core::Result<()> {
    unsafe {
        let find = match SESSION.with(|cell| cell.borrow().as_ref().map(|s| s.find.clone())) {
            Some(find) => find,
            None => {
                let find = core.cast::<ICoreWebView2_28>()?.Find()?;
                let mut tokens = (0, 0);
                find.add_MatchCountChanged(
                    &FindMatchCountChangedEventHandler::create(Box::new(|_, _| {
                        update();
                        Ok(())
                    })),
                    &mut tokens.0,
                )?;
                find.add_ActiveMatchIndexChanged(
                    &FindActiveMatchIndexChangedEventHandler::create(Box::new(|_, _| {
                        update();
                        Ok(())
                    })),
                    &mut tokens.1,
                )?;
                SESSION.with(|cell| {
                    *cell.borrow_mut() = Some(Session {
                        find: find.clone(),
                        tab,
                        tokens,
                    })
                });
                find
            }
        };
        let environment: ICoreWebView2Environment15 =
            core.cast::<ICoreWebView2_2>()?.Environment()?.cast()?;
        let options = environment.CreateFindOptions()?;
        options.SetFindTerm(&HSTRING::from(term))?;
        options.SetSuppressDefaultFindDialog(true)?;
        options.SetShouldHighlightAllMatches(true)?;
        find.Start(
            &options,
            &FindStartCompletedHandler::create(Box::new(|_| {
                update();
                Ok(())
            })),
        )
    }
}

/// Moves to the next match, or the previous one.
pub fn step(forward: bool) {
    let find = SESSION.with(|cell| cell.borrow().as_ref().map(|s| s.find.clone()));
    if let Some(find) = find {
        unsafe {
            let _ = if forward {
                find.FindNext()
            } else {
                find.FindPrevious()
            };
        }
    }
}

/// Ends finding and clears the highlights.
pub fn stop() {
    if let Some(session) = SESSION.with(|cell| cell.borrow_mut().take()) {
        unsafe {
            let _ = session.find.Stop();
            let _ = session.find.remove_MatchCountChanged(session.tokens.0);
            let _ = session
                .find
                .remove_ActiveMatchIndexChanged(session.tokens.1);
        }
    }
    toolbar::set_find_label(None);
}

/// Shows where the active match is among all of them.
fn update() {
    let find = SESSION.with(|cell| cell.borrow().as_ref().map(|s| s.find.clone()));
    let Some(find) = find else {
        return;
    };
    let (mut index, mut count) = (0, 0);
    unsafe {
        let _ = find.ActiveMatchIndex(&mut index);
        let _ = find.MatchCount(&mut count);
    }
    let shown = if count > 0 { index } else { 0 };
    toolbar::set_find_label(Some(format!("{shown}/{count}")));
}
