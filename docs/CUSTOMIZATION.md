# Visual customization

Fermata's settings are a small menu under the settings icon, also opened with `Ctrl+,`. Users never need to edit code.
Keyboard shortcuts are documented in [SHORTCUTS.md](SHORTCUTS.md).

## Available controls

The menu keeps only settings that can break a site or a feature, so they can be
flipped when needed. Everything else is fixed.

- The theme (settings menu → Theme, `"theme"` in preferences.json) follows Windows by
  default (`"windows"`): light or dark as set for apps (Settings → Personalization →
  Colors), changing the moment Windows' setting does. It can be fixed to `"light"` or
  `"dark"` instead. Windows' high-contrast colours, when on, are used whatever it says.
  The menus and the sites follow it too: sites are told the same light or dark
  (`prefers-color-scheme`), so those with both designs match; others look as their
  authors made them. Some sites keep their own theme setting instead (Jira, for
  example, stays light unless its own theme is set to match the browser).
- Screen readers (Narrator, NVDA, JAWS) can read and use the tabs, the settings and
  window buttons and the address box, and hear toasts and the marked row of a list. A
  link preview and the picture-in-picture window are named after their page, and
  opening either is announced.
  This costs nothing while no screen reader is running.
- Font, density, animation, corner radius, and interface scale are fixed.
- Webpage motion is always reduced: CSS animations and transitions jump straight to
  their end, and scrolling to a link is instant instead of smooth. Videos, GIFs and
  canvas drawing are not affected.
- One live-tab limit. Sleep timing, memory-pressure unloading, background pausing, and no page preloading are fixed.
- Three switches, all on by default: blocking ads (uBlock Origin Lite, downloaded once,
  see PRIVACY.md; about 30 MB of memory once idle), blocking trackers and third-party
  cookies (the engine's own), and refusing and hiding cookie banners. A site the ad
  blocking breaks can have it turned off from the menu.
- The network is not asked for a proxy (WPAD) unless "Let the network pick a proxy" is
  on; a proxy or setup script set by hand in Windows is still used (see PRIVACY.md).
- Extensions of your own, from a folder (see SHORTCUTS.md).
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
`selfHostedSearchUrl`, `http://localhost:8080/search?q=%s` by default (where
SearXNG's Docker setup puts it). SearXNG on another port is found by itself: open it
once (say `localhost:9123`), and Fermata recognises it by the `generator` tag in its
pages and saves that address, shown in the menu item. This happens only while the
address is still the default, or while the saved one cannot be reached (SearXNG
moved), so a SearXNG found later never replaces it. The switch is left as it is; if
it is on, a toast says the address changed. Other self-hosted engines are set in the
file. A search
engine on this PC or the home network set as `searchUrl` by an older version moves
there by itself, with the switch on.

If the first engine cannot be reached (SearXNG not running, for one), the search
opens on the fallback instead, with a short note saying so (the failed search
leaves no step for Back to land on), and searches go there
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

Typed home-network addresses (private IPs such as `192.168.1.50:8080` or
`[fd00::5]:3000`, `localhost`, `[::1]`, link-local addresses and `.local` names) open
over `http://`; everything else opens over `https://`.

## Storage and safety

The settings menu exists only while it is open. Preferences are checked when read and
stored as a small `preferences.json` file, saved beside it first and then moved over
it, so a crash while saving leaves the previous settings whole. If the file cannot be
used (cut off, or edited into something that is not valid), Fermata still starts: it
keeps the file as `preferences.json.bad`, starts with the default settings and says so.

Fermata has no history, password store or telemetry, so there is nothing for a setting
or an edited preferences file to switch on; the session is always cleared on close.
