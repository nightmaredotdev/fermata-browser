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

### Running SearXNG (WSL + Docker Engine)

The development setup lives in `~/searxng` inside WSL (Ubuntu): a
`docker-compose.yml` running the official `searxng/searxng` image, bound to
`127.0.0.1:8080` only, with all capabilities dropped and logs capped at 1 MB, and
`config/settings.yml`. WSL forwards the port, so Fermata on Windows reaches it at
`localhost:8080`. Docker starts with WSL (systemd) and the container restarts with
Docker.

`settings.yml` loads only four engines, so each search reaches at most two
companies and nothing else is kept in memory:

- Web: Mojeek (its own independent index) and DuckDuckGo.
- Images: Mojeek and DuckDuckGo. Only the web and images tabs exist.
- Not used: Google (the upstream default sends every query to Google Custom
  Search), Bing, Brave (cloaks its result links, so they come out broken), Qwant
  (blocks the connection), Startpage (proof-of-work captcha), Yep (API gone) and
  Swisscows (times out).

Also: autocomplete off (the default sends every keystroke typed on the results
page to DuckDuckGo), no favicon lookups, image proxy on, rate limiter off (no
Valkey/Redis container), a small outgoing connection pool, only the calculator,
unit converter and tracker-URL remover plugins, and the query in the page title so
Fermata's tab shows it. Test a single engine with its bang: `!mjk`, `!ddg`,
`!mjkimg`, `!ddi`. DuckDuckGo shows a CAPTCHA after bursts of searches; SearXNG pauses it
and the other engine keeps answering.

WSL itself does not start with Windows and stops when idle, so a Windows scheduled
task, **"Fermata - keep WSL running"**, starts it hidden at logon
(`conhost.exe --headless wsl.exe -d Ubuntu --exec sleep infinity`) and keeps it
alive. Manage it in Task Scheduler, or remove it with
`Unregister-ScheduledTask -TaskName "Fermata - keep WSL running"` in PowerShell.

```sh
cd ~/searxng
docker compose up -d                          # start
docker compose logs -f                        # follow logs
docker compose pull && docker compose up -d   # update
```

Typed home-network addresses (private IPs such as `192.168.1.50:8080`, `localhost`,
and `.local` names) open over `http://`; everything else opens over `https://`.

## Storage and safety

The settings menu exists only while it is open. Preferences are validated by Rust and stored as a small internal `preferences.json` file.

Core rules—clear data on close, no history, no password saving, and no telemetry—cannot be disabled by any visual control or modified preferences file.
