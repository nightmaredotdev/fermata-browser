//! The WebView2 engine (browser, GPU, network and renderer processes) runs only while
//! a tab has a view. It starts when a view is first needed and stops a few seconds
//! after the last view closes. A new start waits until the previous browser process
//! has exited, since both would use the same profile folder.

use crate::{state, window};
use std::cell::RefCell;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2Environment, ICoreWebView2Environment5,
    ICoreWebView2EnvironmentOptions,
};
use webview2_com::{
    BrowserProcessExitedEventHandler, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2EnvironmentCompletedHandler,
};
use windows::core::{Interface, HSTRING, PCWSTR};

/// Edge's own page UI and SmartScreen lookups off, as wry has them, and no contact with
/// Microsoft's experiment service or component updater on each start. Components such
/// as the tracking prevention lists ship with WebView2 and update with it.
const BASE_ARGUMENTS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
     --disable-variations-seed-fetch --disk-cache-size=67108864";
/// The component updater off. It is also what registers the Widevine module WebView2
/// ships, so with "Play DRM-protected media" on it stays on instead, pointed at an
/// address on this PC where nothing listens, so it never reaches an update server.
const NO_COMPONENTS: &str = " --disable-component-update";
const LOCAL_COMPONENTS: &str = " --component-updater=url-source=http://127.0.0.1:9/";
/// How long the engine outlives the last view, so quick tab switches do not restart it.
const STOP_AFTER_MS: u32 = 3000;

pub type EnvironmentCallback = Box<dyn FnOnce(Result<ICoreWebView2Environment, String>)>;

enum Phase {
    Off,
    Starting,
    Ready(ICoreWebView2Environment),
    /// No views are left; the environment is only held until its browser process exits.
    Stopping {
        _held: ICoreWebView2Environment,
    },
}

struct Engine {
    phase: Phase,
    waiting: Vec<EnvironmentCallback>,
    /// Called once the engine is fully stopped, when Fermata is closing.
    on_stopped: Option<Box<dyn FnOnce()>>,
}

thread_local! {
    static ENGINE: RefCell<Engine> = const {
        RefCell::new(Engine { phase: Phase::Off, waiting: Vec::new(), on_stopped: None })
    };
}

/// The running environment, if the engine is up.
pub fn running() -> Option<ICoreWebView2Environment> {
    ENGINE.with(|engine| match &engine.borrow().phase {
        Phase::Ready(environment) => Some(environment.clone()),
        _ => None,
    })
}

/// The engine's processes (browser, GPU, network, renderers...), while it runs.
pub fn process_ids() -> Vec<u32> {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment8;
    let environment = ENGINE.with(|engine| match &engine.borrow().phase {
        Phase::Ready(environment) => Some(environment.clone()),
        _ => None,
    });
    let Some(Ok(environment)) =
        environment.map(|environment| environment.cast::<ICoreWebView2Environment8>())
    else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    unsafe {
        let Ok(list) = environment.GetProcessInfos() else {
            return ids;
        };
        let mut count = 0;
        let _ = list.Count(&mut count);
        for index in 0..count {
            let mut id = 0;
            if let Ok(info) = list.GetValueAtIndex(index) {
                if info.ProcessId(&mut id).is_ok() && id > 0 {
                    ids.push(id as u32);
                }
            }
        }
    }
    ids
}

/// Calls `callback` with the running environment, starting the engine if needed.
pub fn environment(callback: EnvironmentCallback) {
    window::kill_timer(window::ENGINE_TIMER);
    let (ready, needs_start) = ENGINE.with(|engine| {
        let mut engine = engine.borrow_mut();
        match &engine.phase {
            Phase::Ready(environment) => (Some(environment.clone()), false),
            Phase::Off => {
                engine.phase = Phase::Starting;
                (None, true)
            }
            Phase::Starting | Phase::Stopping { .. } => (None, false),
        }
    });
    match ready {
        Some(environment) => callback(Ok(environment)),
        None => {
            ENGINE.with(|engine| engine.borrow_mut().waiting.push(callback));
            if needs_start {
                start();
            }
        }
    }
}

pub fn is_running() -> bool {
    ENGINE.with(|engine| !matches!(engine.borrow().phase, Phase::Off))
}

/// Stops the engine once no view has been needed for a few seconds.
pub fn release_soon() {
    if ENGINE.with(|engine| matches!(engine.borrow().phase, Phase::Ready(_))) {
        window::set_timer(window::ENGINE_TIMER, STOP_AFTER_MS);
    }
}

pub fn stop_timer() {
    window::kill_timer(window::ENGINE_TIMER);
    if !crate::browser::has_views() {
        stop_now();
    }
}

/// Lets the browser process exit; every view must be closed already.
pub fn stop_now() {
    window::kill_timer(window::ENGINE_TIMER);
    ENGINE.with(|engine| {
        let mut engine = engine.borrow_mut();
        // A starting engine is stopped once it is up (see `started`).
        if let Phase::Ready(environment) = &engine.phase {
            engine.phase = Phase::Stopping {
                _held: environment.clone(),
            };
        }
    });
}

/// Stops the engine for good and calls `done` once its processes have exited.
pub fn shutdown(done: Box<dyn FnOnce()>) {
    ENGINE.with(|engine| {
        let mut engine = engine.borrow_mut();
        engine.waiting.clear();
        engine.on_stopped = Some(done);
    });
    stop_now();
    if !is_running() {
        finish_shutdown();
    }
}

fn finish_shutdown() {
    if let Some(done) = ENGINE.with(|engine| engine.borrow_mut().on_stopped.take()) {
        done();
    }
}

/// Windows' proxy settings without "Automatically detect settings" (WPAD), which lets
/// any machine on the network, a café's Wi-Fi included, offer itself as the proxy: a
/// setup script or a proxy set by hand is kept, else none is used. Read when the engine
/// starts.
fn proxy_arguments() -> String {
    use windows::core::w;
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
    let text = |name| {
        crate::default_browser::registry_text(key, name)
            .map(|value| value.replace('"', ""))
            .filter(|value| !value.trim().is_empty())
    };
    if let Some(script) = text(w!("AutoConfigURL")) {
        return format!(" --proxy-pac-url=\"{script}\"");
    }
    let by_hand = crate::window::registry_number(key, w!("ProxyEnable")) == Some(1);
    match by_hand.then(|| text(w!("ProxyServer"))).flatten() {
        Some(server) => {
            let mut arguments = format!(" --proxy-server=\"{server}\"");
            if let Some(bypass) = text(w!("ProxyOverride")) {
                arguments.push_str(&format!(" --proxy-bypass-list=\"{bypass}\""));
            }
            arguments
        }
        None => " --no-proxy-server".into(),
    }
}

fn start() {
    let (folder, software, drm, auto_proxy) = state::with(|browser| {
        crate::profile::prepare(&browser.config, &browser.config_dir, &browser.session_dir);
        (
            browser.session_dir.clone(),
            browser.config.performance.software_rendering,
            browser.config.webpage.drm,
            browser.config.privacy.proxy_auto_detect,
        )
    })
    .unwrap_or_default();
    let mut arguments = BASE_ARGUMENTS.to_owned();
    arguments.push_str(if drm { LOCAL_COMPONENTS } else { NO_COMPONENTS });
    if software {
        arguments.push_str(" --disable-gpu");
    }
    if !auto_proxy {
        arguments.push_str(&proxy_arguments());
    }
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe {
        options.set_additional_browser_arguments(arguments);
        // Crash dumps stay on this PC instead of being uploaded to Microsoft.
        options.set_is_custom_crash_reporting_enabled(true);
        // Sites are asked for US English (Accept-Language, navigator.language), the
        // most common setting, whatever language Windows uses.
        options.set_language("en-US".to_owned());
        // Only for uBlock Origin Lite, when it is on (see `ublock`), and the user's own
        // extensions (see `extensions`).
        options.set_are_browser_extensions_enabled(
            crate::ublock::ready() || crate::extensions::any_on(),
        );
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(|result, environment| {
            started(result.and_then(|()| {
                environment.ok_or_else(|| {
                    windows::core::Error::from(windows::Win32::Foundation::E_POINTER)
                })
            }));
            Ok(())
        }));
    let folder = HSTRING::from(folder.as_os_str());
    let result = unsafe {
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &options, &handler)
    };
    if let Err(error) = result {
        started(Err(error));
    }
}

fn started(result: windows::core::Result<ICoreWebView2Environment>) {
    let result = result.map_err(|error| {
        format!("Could not start WebView2 ({error}). Is the WebView2 Runtime installed?")
    });
    if let Ok(environment) = &result {
        let _ = watch_exit(environment);
    }
    let (waiting, stop) = ENGINE.with(|engine| {
        let mut engine = engine.borrow_mut();
        let stop = engine.on_stopped.is_some();
        engine.phase = match &result {
            Ok(environment) if stop => Phase::Stopping {
                _held: environment.clone(),
            },
            Ok(environment) => Phase::Ready(environment.clone()),
            Err(_) => Phase::Off,
        };
        (std::mem::take(&mut engine.waiting), stop)
    });
    if stop && result.is_err() {
        finish_shutdown();
    }
    for callback in waiting {
        callback(result.clone());
    }
    if result.is_ok() && !stop && !crate::browser::has_views() {
        release_soon();
    }
}

fn watch_exit(environment: &ICoreWebView2Environment) -> windows::core::Result<()> {
    let environment5: ICoreWebView2Environment5 = environment.cast()?;
    let mut token = 0;
    unsafe {
        environment5.add_BrowserProcessExited(
            &BrowserProcessExitedEventHandler::create(Box::new(|_, _| {
                exited();
                Ok(())
            })),
            &mut token,
        )
    }
}

/// The browser process exited: after a stop, or because it crashed.
fn exited() {
    let (crashed, restart) = ENGINE.with(|engine| {
        let mut engine = engine.borrow_mut();
        let crashed = matches!(engine.phase, Phase::Ready(_));
        engine.phase = Phase::Off;
        (
            crashed,
            !engine.waiting.is_empty() && engine.on_stopped.is_none(),
        )
    });
    if crashed {
        crate::browser::engine_lost();
    }
    if restart {
        ENGINE.with(|engine| engine.borrow_mut().phase = Phase::Starting);
        start();
    }
    finish_shutdown();
}
