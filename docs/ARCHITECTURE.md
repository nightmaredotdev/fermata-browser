# Architecture

Fermata is a small Rust program around the Windows WebView2 engine, not a new HTML
renderer. It talks to Win32 and WebView2 directly, with no application framework.

```text
fermata.exe   one process, one UI thread, one message loop
├─ window.rs        main window: native frame without a title bar, fullscreen
├─ toolbar.rs       native toolbar (GDI) and the address box (Windows edit control)
├─ browser.rs       tab model and actions
├─ engine.rs        starts and stops WebView2 on demand
├─ privacy.rs       per-view hardening, page events, temporary profile
├─ clipboard.rs     copies kept out of clipboard history (with copy.js)
├─ ublock.rs        uBlock Origin Lite, downloaded and checked
├─ extensions.rs    the user's own extensions, from a folder
├─ update.rs        updating from GitHub, only when asked
├─ recovery.rs      the open tabs' list, for reopening them after a crash
├─ uia.rs           the toolbar for screen readers (UI Automation)
├─ json.rs          JSON of its own: protocol replies, saved files, KeePassXC
├─ …                tabs' panels, split view, picture-in-picture, KeePassXC
└─ customization.rs preferences.json
        │ COM calls and callbacks, all on the UI thread
        ▼
msedgewebview2.exe  browser, GPU, network, storage, crashpad, renderers;
                    runs only while a tab shows a page
```

## Threads

Fermata has one thread, plus a short-lived one when Windows' clipboard history has to be
read (its API only works off the window's thread). Toolbar clicks and shortcuts queue an action through the
message loop, so an action never runs inside another handler. WebView2 reports
finished views and page events through callbacks on the same thread. Timers (tab
sleeping, engine stop, toast messages) are window timers, not threads. There is no
async runtime.

## The engine runs only while needed

An empty tab is not a web page: the window paints its background and nothing else
runs. The WebView2 engine starts when a tab needs a view (a typed address, a
reopened or woken tab) and stops three seconds after the last view closes. Typing in
the address bar of an empty tab starts the engine and a hidden view at the first
keystroke, so the page usually opens without waiting for the engine; leaving the
address bar without opening anything drops them again.

A new engine waits until the previous browser process has exited
(`BrowserProcessExited`), because both would use the same profile folder. If the
browser process crashes, every view is gone; the active page opens again in a new
engine.

## Trust boundaries

Fermata's interface is native (`toolbar.rs`): a standard edit control for the address,
and the tab strip, settings icon and window controls drawn with GDI. It is not web
content, so pages have nothing of Fermata's to reach: no IPC endpoint, no host objects,
no web messaging, no custom URL scheme and no script injected by a framework. A view
that cannot be hardened is closed instead of shown.

Websites get content views with developer tools, host objects, web messaging,
autofill and password saving disabled. Tabs navigate only to HTTP, HTTPS and the
blank page WebView2 starts popups with. New windows become tabs (sign-in popups stay
connected to their opener), and downloads go to the Downloads folder.

Release builds remove `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` from their environment
at startup, since it could open a remote debugging port. Builds with the `measure`
feature keep it for benchmarks. Crash dumps stay on the PC instead of being uploaded
to Microsoft.

Rust owns tab state. Closing or sleeping a view keeps only its URL and title in
memory, which disappears with the process.

## Session lifecycle

1. Startup removes abandoned `session-*` folders not locked by a running Fermata.
2. Fermata creates one fresh temporary profile folder and locks it. Each engine start
   uses that folder, so sign-ins survive the engine stopping during a session.
3. Closing the window closes every view and stops the engine. Once its processes
   have exited (at most five seconds), the folder is deleted.

A crash can prevent step 3. Step 1 is the recovery path, and abandoned data is never
reused.

## Window

The main window keeps Windows' own resizable frame, so edges, the shadow, snapping
and maximizing are native; only the title bar is removed (`WM_NCCALCSIZE`), and the
top edge resizes through hit-testing. Dragging empty toolbar space moves the window.
Page fullscreen covers the monitor and hides the toolbar.

## Toolbar drawing

GDI has no anti-aliasing, so each rounded shape and circle is drawn once at four
times its size and averaged down into a small cached bitmap. Repaints copy the
cached pieces; the cache is rebuilt when the display scale changes.

## Customization

Settings is a native popup menu that exists only while it is open. Rust validates
every change, bounds numeric values, and rejects privacy weakening before writing
the small `preferences.json` file. Software rendering applies from the next engine
start; changing it while a page is open restarts the engine and reopens the page.

## Tab sleeping and memory pressure

Inactive views are hidden and paused immediately, and frozen ten seconds later. Rust
closes views one minute after their tab was left, the least recently left views more
than three above `maxLiveTabs` at once, and an inactive view when Windows reports
high memory pressure. A view whose page holds typed text (`typed.js`, asked through
the engine's protocol when the view is hidden) is never closed while hidden; until
it answers, it counts as holding some; the same answer carries the page's scroll
position. Reactivation creates a fresh view at the recorded URL and scrolls it back
once loaded (in the same isolated world); other page state is not restored. The default `maxLiveTabs: 1` keeps only
the selected page resident. The tabs of a split (up to four) count as one: while any
is active all stay live, and off screen they sleep together. A tab in the
picture-in-picture window (`pip.rs`) stays live, does not count, and its view is
moved between the two windows with `SetParentWindow`, so the page never reloads.

## Building

`cargo build --release --config ../.cargo/small.toml`, run in `app`, produces
the whole app: one portable `fermata.exe`, in
`app/target/x86_64-pc-windows-msvc/release`. It uses the nightly pinned in
`rust-toolchain.toml` to compile the standard library with Fermata, optimized for size,
and to make a panic end Fermata at once (no message formatting or backtrace code). The
exe is about a quarter smaller than a plain `cargo build --release`, which still works
and puts the exe in `app/target/release`. `build.rs` embeds the icon (`fermata.rc`) and a
manifest for Common Controls 6, which the address box's placeholder text needs. The
icon is drawn in `app/icons/icon.svg`; `scripts/generate_icon.ps1` rebuilds
`icon.ico` from it, with Microsoft Edge drawing each size, and
`scripts/compress_icon.py` then makes its images about a quarter smaller without
changing a pixel.
Fermata is Windows-only.

## Releases

A release is a GitHub pre-release holding `Fermata-<version>-Windows-x64-portable.zip`
(`Fermata.exe` and `THIRD-PARTY-NOTICES.txt`), with the notes and both SHA-256
checksums on the release page.

`THIRD-PARTY-NOTICES.txt` holds the licenses of everything inside the exe: Fermata's
own, Microsoft's WebView2 loader (statically linked) and each Rust crate compiled in.
`python scripts/third_party_notices.py` writes it from `cargo tree`; CI fails if a
dependency changed without it being written again.

Fermata is not signed yet, so Windows shows **Unknown publisher**. Signing needs a
trusted code-signing certificate (or a cloud signing service); the key never goes in
the repository. Sign the exe before zipping it, with a timestamp so the signature
outlives the certificate:

```powershell
signtool sign /fd SHA256 /tr <timestamp-url> /td SHA256 /a Fermata.exe
signtool verify /pa /v Fermata.exe
```

SmartScreen may still warn about a new signed app until it builds a reputation.
Never tell users to turn SmartScreen off.
