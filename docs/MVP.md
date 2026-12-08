# Version 1.0 release boundary

The first complete Windows release proves four things: Still can look original,
browse normally, forget its session, and let users safely alter its personality
through a visual studio that remains unloaded during normal browsing.

## Included

- Windows desktop shell in Rust on Win32 and WebView2, with no framework.
- Native toolbar with readable controls and compact tabs; native window frame without a title bar.
- Address/search field using the chosen engine (DuckDuckGo by default, optionally a self-hosted SearXNG first); an empty tab runs no web engine.
- Tab creation, activation, and closing.
- Count-, time-, and OS-memory-pressure-based tab unloading.
- Theme with one fixed base palette and sleep behavior.
- Lazy visual controls with live preview, reset, native validation, and immediate
  application after saving.
- Temporary profile cleanup, strict tracking prevention, uBlock Origin Lite,
  third-party cookie blocking, sign-in popups as connected tabs, downloads
  to the Downloads folder with no kept history, and disabled
  autofill/password saving/extensions.
- No history UI, accounts, sync, AI, feeds, recommendations, telemetry, password
  manager or extension platform.

## Deliberately excluded

- Persistent downloads history, sessions, form data, or crash restoration. (Bookmarks
  and chosen sites' sign-ins are kept, see PRIVACY.md.)
- A large EasyList-style ruleset loaded into every session.
- Linux/macOS packages in the Windows 1.0 release.
- Arbitrary page CSS or executable customization.

## Acceptance checks

1. Search text goes to the configured engine, HTTP/HTTPS URLs open directly, and unsafe schemes
   are rejected.
2. More than the allowed live-tab count unloads the least recent inactive tab.
3. High OS memory pressure can unload an inactive page.
4. A normal app close closes every view, waits for WebView2 to exit and removes the temporary profile.
5. Visual preferences cannot change clear-on-close, history, password, or telemetry
   rules; the two optional blocking protections can be changed.
6. Content views cannot use native messaging, extensions, saved autofill/passwords,
   separate popup windows, or developer tools.
7. Rust tests (including the source boundary checks), clippy, formatting, and a Windows release compile pass.
