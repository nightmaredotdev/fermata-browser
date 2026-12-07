# Visual customization

Still's settings are a small menu under the settings icon, also opened with `Ctrl+,`. Users never need to edit code.
Keyboard shortcuts are documented in [SHORTCUTS.md](SHORTCUTS.md).

## Available controls

The menu keeps only settings that can break a site or a feature, so they can be
flipped when needed. Everything else is fixed.

- The theme is fixed dark: one monochrome palette for top bars, panels, address bar,
  and tabs. Sites are told Still is dark (`prefers-color-scheme`), so those with
  their own dark design use it; others look as their authors made them. To test a
  site's light design, open the developer tools (`F12`), then More tools →
  Rendering → "Emulate CSS media feature prefers-color-scheme".
- Font, density, animation, corner radius, and interface scale are fixed.
- Webpage motion is always reduced.
- One live-tab limit. Sleep timing, memory-pressure unloading, background pausing, and no page preloading are fixed.
- One optional switch for ad/tracker blocking and third-party-cookie stripping.
- Optional software rendering: pages are drawn by the CPU instead of the GPU, which
  uses less memory but more CPU while scrolling or playing video. Off by default.

## Search engine

Text typed in the address bar that is not an address goes to the search engine in
`searchUrl` inside `%APPDATA%\org.stillbrowser.app\preferences.json` (edit it while
Still is closed). `%s` marks where the query goes. The default is a local SearXNG
instance:

```json
"searchUrl": "http://localhost:8080/search?q=%s"
```

If the engine cannot be reached (SearXNG not running, for one), the search opens on
the fallback engine in `fallbackSearchUrl` instead, with a short note saying so, and
searches go there for five minutes before the configured engine is tried again. The
default fallback is DuckDuckGo's page without scripts:

```json
"fallbackSearchUrl": "https://html.duckduckgo.com/html/?q=%s"
```

To never send a query anywhere else, turn off "Fall back when a service is down" in
the settings menu: an unreachable engine then shows an error page. Any http(s)
template with `%s` works for either, e.g. DuckDuckGo Lite:
`https://lite.duckduckgo.com/lite/?q=%s`.

### Running SearXNG (WSL + Docker Engine)

The development setup lives in `~/searxng` inside WSL (Ubuntu): a
`docker-compose.yml` running the official `searxng/searxng` image, bound to
`127.0.0.1:8080` only, with all capabilities dropped and logs capped at 1 MB, and
`config/settings.yml`. WSL forwards the port, so Still on Windows reaches it at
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
Still's tab shows it. Test a single engine with its bang: `!mjk`, `!ddg`,
`!mjkimg`, `!ddi`. DuckDuckGo shows a CAPTCHA after bursts of searches; SearXNG pauses it
and the other engine keeps answering.

WSL itself does not start with Windows and stops when idle, so a Windows scheduled
task, **"Still - keep WSL running"**, starts it hidden at logon
(`conhost.exe --headless wsl.exe -d Ubuntu --exec sleep infinity`) and keeps it
alive. Manage it in Task Scheduler, or remove it with
`Unregister-ScheduledTask -TaskName "Still - keep WSL running"` in PowerShell.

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
