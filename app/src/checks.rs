//! Checks on Fermata's own source for protections that are easy to lose in a refactor
//! and that no behaviour test would notice.

const MAIN: &str = include_str!("main.rs");
const BROWSER: &str = include_str!("browser.rs");
const PRIVACY: &str = include_str!("privacy.rs");
const ENGINE: &str = include_str!("engine.rs");
const TOOLBAR: &str = include_str!("toolbar.rs");
const WINDOW: &str = include_str!("window.rs");
const KEEPASS: &str = include_str!("keepass.rs");
const PROFILE: &str = include_str!("profile.rs");
const SPLIT: &str = include_str!("split.rs");
const PIP: &str = include_str!("pip.rs");
const PANEL: &str = include_str!("panel.rs");
const FIND: &str = include_str!("find.rs");
const NOTES: &str = include_str!("notes.rs");
const BOOKMARKS: &str = include_str!("bookmarks.rs");
const LISTS: &str = include_str!("lists.rs");
const KEEP: &str = include_str!("keep.rs");
const DEFAULT_BROWSER: &str = include_str!("default_browser.rs");
const UBLOCK: &str = include_str!("ublock.rs");

fn all_sources() -> [(&'static str, &'static str); 18] {
    [
        ("main.rs", MAIN),
        ("browser.rs", BROWSER),
        ("privacy.rs", PRIVACY),
        ("engine.rs", ENGINE),
        ("toolbar.rs", TOOLBAR),
        ("window.rs", WINDOW),
        ("keepass.rs", KEEPASS),
        ("profile.rs", PROFILE),
        ("split.rs", SPLIT),
        ("pip.rs", PIP),
        ("panel.rs", PANEL),
        ("find.rs", FIND),
        ("notes.rs", NOTES),
        ("bookmarks.rs", BOOKMARKS),
        ("lists.rs", LISTS),
        ("keep.rs", KEEP),
        ("default_browser.rs", DEFAULT_BROWSER),
        ("ublock.rs", UBLOCK),
    ]
}

#[test]
fn pages_get_no_bridge_into_fermata() {
    // Split so this file does not match itself.
    let forbidden = [
        ["AddHostObject", "ToScript"].concat(),
        ["PostWebMessage", "AsJson"].concat(),
        ["PostWebMessage", "AsString"].concat(),
        ["add_Web", "MessageReceived"].concat(),
        ["SetVirtualHost", "NameToFolderMapping"].concat(),
    ];
    for (name, source) in all_sources() {
        for api in &forbidden {
            assert!(!source.contains(api.as_str()), "{name} must not use {api}");
        }
    }
    for setting in [
        "SetAreHostObjectsAllowed(false)",
        "SetIsWebMessageEnabled(false)",
        "SetAreDevToolsEnabled(false)",
    ] {
        assert!(PRIVACY.contains(setting), "privacy.rs is missing {setting}");
    }
}

#[test]
fn every_view_is_hardened_before_use() {
    for policy in [
        "SetIsPasswordAutosaveEnabled(false)",
        "SetIsGeneralAutofillEnabled(false)",
        "TRACKING_PREVENTION_LEVEL_STRICT",
        "&CONSENT_SCRIPT.replace(",
        "COREWEBVIEW2_PERMISSION_STATE_DENY",
        "browser::shortcut(",
    ] {
        assert!(PRIVACY.contains(policy), "privacy.rs is missing {policy}");
    }
    // Third-party cookies are refused by the engine itself (see profile.rs).
    assert!(PROFILE.contains("\"block_third_party_cookies\""));
    assert!(
        BROWSER.contains("if let Err(error) = privacy::harden("),
        "a view that could not be hardened must be closed, not shown"
    );
}

#[test]
fn age_gates_are_answered_only_when_asked() {
    // Answering declares the user an adult, so it is never the default.
    assert!(
        !crate::customization::CustomizationConfig::default()
            .privacy
            .answer_age_gates
    );
    // Every answer is behind the setting (see consent.js).
    let consent = include_str!("consent.js");
    // Set when the page loads and again when a site changes pages without loading.
    assert!(consent.contains("let ageDone = !answerAges;"));
    assert_eq!(consent.matches("ageDone = !answerAges;").count(), 2);
    assert!(!consent.contains("ageDone = false"));
}

#[test]
fn the_engine_keeps_crash_dumps_and_debugging_off() {
    assert!(ENGINE.contains("set_is_custom_crash_reporting_enabled(true)"));
    assert!(MAIN.contains("remove_var(\"WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS\")"));
    assert!(MAIN.contains("#[cfg(not(feature = \"measure\"))]"));
}

#[test]
fn closing_the_last_tab_closes_fermata_but_a_page_cannot() {
    // Only a close by the user (`remember`) reaches the window close.
    assert!(BROWSER.contains("browser.tabs.len() <= 1"));
    let compact: String = BROWSER.split_whitespace().collect();
    assert!(compact.contains("ifremember{window::close();"));
}

#[test]
fn pages_get_compacted_scripts_that_keep_their_checks() {
    // build.rs compacts the page scripts; the exe must get those copies.
    let consent = include_str!(concat!(env!("OUT_DIR"), "/consent.js"));
    let fill = include_str!(concat!(env!("OUT_DIR"), "/fill.js"));
    assert!(consent.len() < include_str!("consent.js").len() * 2 / 3);
    assert!(!consent.contains("\n  ") && !fill.contains("\n  "));
    assert!(fill.starts_with('(') && fill.contains("if(location.host!==e)return`moved`"));
}

#[test]
fn developer_tools_open_only_from_the_shortcut() {
    // On just long enough to open the window, so "Inspect" and Ctrl+Shift+I stay off.
    let compact: String = BROWSER.split_whitespace().collect();
    assert!(compact.contains(
        "SetAreDevToolsEnabled(true);let_=view.core.OpenDevToolsWindow();let_=settings.SetAreDevToolsEnabled(false);"
    ));
}

#[test]
fn logins_are_filled_only_for_the_site_asked_about() {
    let fill = include_str!("fill.js");
    // The address comes from WebView2, not the page, and the page must still be there.
    assert!(KEEPASS.contains("core.Source(raw)"));
    assert!(fill.contains("if (location.host !== host) return 'moved';"));
    // Only on the user's shortcut, never on page load.
    assert!(!KEEPASS.contains("add_NavigationCompleted"));
    assert!(!KEEPASS.contains("AddScriptToExecuteOnDocumentCreated"));
}

#[test]
fn work_happens_on_the_ui_thread() {
    // One thread: no spawned threads, no async runtime.
    for (name, source) in all_sources() {
        assert!(
            !source.contains(&["thread::", "spawn"].concat()),
            "{name} spawns a thread"
        );
        assert!(
            !source.contains(&["tok", "io"].concat()),
            "{name} uses an async runtime"
        );
    }
}
