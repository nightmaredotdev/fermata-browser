# Visual customization

Fermata's settings are a small menu under the settings icon, also opened with `Ctrl+,`. Users never need to edit code.
Keyboard shortcuts are documented in [SHORTCUTS.md](SHORTCUTS.md).

## Available controls

The menu keeps only settings that can break a site or a feature, so they can be
flipped when needed. Everything else is fixed.

- The theme is fixed dark: one monochrome palette for top bars, panels, address bar,
  and tabs. Sites are told Fermata is dark (`prefers-color-scheme`), so those with
  their own dark design use it; others look as their authors made them. To test a
  site's light design, open the developer tools (`F12`), then More tools →
  Rendering → "Emulate CSS media feature prefers-color-scheme".
- Font, density, animation, corner radius, and interface scale are fixed.
- Webpage motion is always reduced.
- One live-tab limit. Sleep timing, memory-pressure unloading, background pausing, and no page preloading are fixed.
- One switch for blocking ads, trackers and third-party cookies (on by default). Ads
  are blocked by uBlock Origin Lite, downloaded once (see PRIVACY.md); about 30 MB
  of memory once idle.
- Optional software rendering: pages are drawn by the CPU instead of the GPU, which
  uses less memory but more CPU while scrolling or playing video. Off by default.

## Search engine

Text typed in the address bar that is not an address goes to the search engine. The
menu's **Search engine** offers DuckDuckGo (the default), Brave Search, Startpage,
Mullvad Leta and Mojeek. Any other engine can be set as `searchUrl` in
`%APPDATA%\Fermata\preferences.json` while Fermata is closed; `%s` marks
where the query goes (DuckDuckGo Lite, for one:
`https://lite.duckduckgo.com/lite/?q=%s`).

**Self-hosted first**, at the bottom of the same submenu, sends searches to a
self-hosted engine such as SearXNG (below) first. Its address is
`selfHostedSearchUrl`, `http://localhost:8080/search?q=%s` by default. A search
engine on this PC or the home network set as `searchUrl` by an older version moves
there by itself, with the switch on.

If the first engine cannot be reached (SearXNG not running, for one), the search
opens on the fallback instead, with a short note saying so, and searches go there
for five minutes before the first engine is tried again. Behind a self-hosted
engine, the fallback is the engine checked in the menu. Otherwise it is
DuckDuckGo's page without scripts, or Startpage when the engine is DuckDuckGo
itself, since both would be down together.

To never send a query anywhere else, turn off "Fall back when a service is down" in
the settings menu: an unreachable engine then shows an error page.

### Running SearXNG

[SearXNG](https://docs.searxng.org/) is a self-hosted engine that asks other search
engines for you, so none of them sees your searches tied to you. Run the official
`searxng/searxng` image (Docker, or WSL with Docker on Windows) and publish it on
`127.0.0.1:8080` only, so it is reachable from this PC and nothing else. Fermata then
finds it at the default `selfHostedSearchUrl`.

In its `settings.yml`, for privacy:

- Load only a few engines you trust. Each search reaches every enabled engine, and
  the upstream default includes Google.
- Turn autocomplete off: otherwise every keystroke on the results page goes to an
  engine.
- Turn the image proxy on and favicon lookups off.

Typed home-network addresses (private IPs such as `192.168.1.50:8080`, `localhost`,
and `.local` names) open over `http://`; everything else opens over `https://`.

## Storage and safety

The settings menu exists only while it is open. Preferences are validated by Rust and stored as a small internal `preferences.json` file.

Core rules—clear data on close, no history, no password saving, and no telemetry—cannot be disabled by any visual control or modified preferences file.
