# RAM behavior

Low memory use is Fermata's main design constraint. It cannot shrink the Windows
WebView2 engine, but it runs the engine only while a page is shown and keeps as few
page views alive as possible.

## Measured (2026-12-05)

Windows 10, Ryzen 7 3800X, WebView2 158, 1100×720 window. Private memory of Fermata
and every process it started, three runs each.

| Situation | Before (Tauri, 1.0.0-beta.2) | Now |
|---|---|---|
| Empty tab, idle | 142 MB, 7 processes | **2.1 MB, 1 process**, no CPU |
| Wikipedia article | 250 MB | 206 MB |
| YouTube 1080p fullscreen | 756 MB | 750 MB |
| `fermata.exe` | 2.46 MB + 0.94 MB installer | 0.55 MB, portable |
| Threads in Fermata's own process | 27 | 4 idle |

With software rendering on, a page uses roughly 47–173 MB less, at five to eight
times the CPU while scrolling or playing video.

## Measured again (2026-12-09)

Same machine and engine (WebView2 158), 1.0.0-beta.8 plus the changes after it,
built with the size-optimized standard library (595 KB exe). Default settings, three
runs each unless noted.

| Situation | Private | Working set |
|---|---|---|
| Empty tab, idle | 2.2–2.3 MB, 1 process | 12 MB |
| Wikipedia article, 15 s after loading | 293–295 MB | 498–504 MB |
| Wikipedia article, settled (45 s and later, one run) | 226 MB | 418 MB |
| Wikipedia article, blocking off, 15 s | 204–213 MB | 381–386 MB |
| YouTube stream playing in a background tab, Wikipedia shown | 842–850 MB | 1012–1026 MB |
| Same, hidden live pages at the low memory target | 831–858 MB | 851–860 MB |
| YouTube stream in the picture-in-picture player, Wikipedia shown (one run) | 881 MB | 950–971 MB |
| Same, the player's page hidden at the low memory target (one run) | 880 MB | 889 MB |
| Five busy sites opened as background link tabs, a quiet page shown (one run) | 797 MB | 1,377–1,379 MB |
| Same, the idle background pages frozen (one run) | 757–759 MB | 424–434 MB |

- uBlock Origin Lite wakes its own process (about 44 MB) while a page loads; it
  exits after about 30 seconds idle. Settled, blocking costs about 20 MB.
- The low memory target does not lower what a hidden page holds, but the engine moves
  its idle parts out of physical memory: about 160 MB less RAM in use in the
  background-stream case, and the page shows again at once.
- A hidden page playing video costs little CPU: the engine already stops decoding
  frames no one sees (YouTube: 6.0 s of CPU per 30 s shown, about 1 s hidden, in a
  background tab or behind the player). Its GPU process keeps about 300 MB.
- Freezing idle hidden pages barely changes CPU, which the engine already throttles
  to almost nothing (0.06 s per 30 s for the five tabs, 0.03 s frozen), but the engine
  hands a frozen page's memory back to Windows: about 950 MB less RAM in use for those
  five tabs. A frozen page shown again is current at once.
- Dropping a hidden YouTube page to 144p freed only about 18 MB and none of the GPU
  process, so Fermata does not do it.

## Idle, and what the engine does on its own (2026-12-13)

example.com open, three minutes idle, Fermata's engine flags, a fresh profile:

- Fermata itself: no measurable CPU in a minute (3.6 MB private). The engine: 16 ms
  of CPU a minute, in 6 processes (browser, GPU, network, storage, crash handler, the
  page), about 189 MB private; uBlock Origin Lite's process had exited.
- No traffic of the engine's own: the only connections were the encrypted DNS
  resolvers and the page. The plain DNS lookups were for the resolvers' own
  addresses and for Windows' proxy auto-detection (`wpad`), which follows Windows'
  "Automatically detect settings" (since then off unless the "Let the network pick a
  proxy" switch is on; see PRIVACY.md). The IPv6 "connections" in its log are a routing
  check that sends nothing.
- So no engine feature was found to switch off: there was no spare process and no
  background download to save.

## Defaults

- One live content tab (`maxLiveTabs: 1`); a split (up to four pages) counts as one,
  and a picture-in-picture page does not count.
- Unload a tab 60 seconds after you leave it. Until then it waits, hidden and frozen
  (below), so a quick look at another tab loses nothing: typed text, scroll position
  and the page's state are as you left them. At most three tabs over the live-tab
  limit wait at once; past that, the one left longest ago unloads at once. A waiting
  Wikipedia page cost about 110 MB until it unloaded (one run).
- Never unload a tab whose page holds text you typed (a field you typed into that
  still holds text other than the page's own, search boxes aside): it waits, frozen,
  until you go back to it. A script in a separate world, which pages cannot see,
  notes the fields typed into; Fermata asks it once, when the tab is hidden. Such tabs
  are not unloaded under memory pressure either.
- A tab that slept opens again where it was scrolled: the position is read when the
  tab is left, and restored once the page has loaded again, retried for up to three
  seconds while the page fills in, unless you scroll, click or press a key first.
  Its video or audio goes on from where it was, paused if it was: the page is asked
  as the tab goes to sleep (its view closes once it answers, or after two seconds),
  and the player is set back there once it exists, for up to 20 seconds, unless you
  click or press a key first. Not near either end, nor for a live stream.
- Unload an inactive tab when Windows reports at least 85% memory load or 1 GB or
  less available memory.
- Pause background media before hiding a page that stays live (CSS animations
  already end at once, see webpage motion in CUSTOMIZATION.md),
  and set it to the engine's low memory target until it is shown again.
- Freeze (suspend) a hidden live page ten seconds after it was hidden or finished
  loading, unless it is playing or paused from the tab strip, went quiet less than a
  minute ago, is loading, or is in the picture-in-picture window or the link preview.
  Its scripts and timers stop until it is shown.
- While the window is minimized and nothing plays, the engine and Fermata run in
  Windows' efficiency mode (EcoQoS): slower, more efficient cores and clock speeds.
  Windows applies it on Windows 11 and on laptops; on a Windows 10 desktop it does
  nothing.
- Minimized with nothing playing, the pages on screen are also hidden from the engine
  and asked to use as little memory as they can, like background tabs: it stops
  drawing them and the GPU process lets go of their frames. Measured with eight tabs
  (one live): 348 MB open, 113 MB after five minutes minimized (280 MB before this
  change, flat over two hours). Restoring draws them again at once.
- The engine's disk cache is capped at 64 MB. The profile is deleted on close, so a
  larger cache would only help within one long session.
  The exceptions stay
  awake: a page playing sound (unmuted) keeps playing, until a minute after it stops,
  and an isolated tab, whose in-memory cookie jar sleeping would empty, costs its
  page's RAM until closed.
- The WebView2 engine stops three seconds after the last view closes, so an empty
  tab or a window full of sleeping tabs costs about 2 MB.
- Timers exist only while there is work: the sleep timer while a live background
  tab exists, the engine stop timer for three seconds.
- The toolbar redraws only when something changes; it never polls.
- With blocking on, ad frames are cancelled before they load, and the request hook
  is attached only while blocking is on and never sees top-level pages.
- Page scripts are compacted at build time (no comments or spaces, short local
  names): about 15 KB in total instead of 30 KB, so each page reads and keeps half as
  much. The readable sources stay in `app/src/`.
- The cookie-banner script watches new elements only for the first ten seconds of a
  page load (about 4 ms of work in total on x.com), so banners are refused before they
  are drawn. It then checks four more times (at load and after 1, 3 and 8 seconds) and
  stops. On sites that change pages without loading (Twitch channels),
  each new page gets the same ten seconds. A known consent dialog still unanswered
  then (YouTube's can come late on a slow start) is looked at four more times, up to
  a minute in; no other page gets these checks.
- No page preloading.
- No framework, async runtime, extension host, history database, account service,
  sync worker, telemetry client, recommendation feed or AI runtime.
- GPU rendering by default; software rendering is a setting.

## Reproducing the measurement

1. Build a measurement build:
   `cargo build --release --features measure --manifest-path app/Cargo.toml`.
2. Launch `app/target/release/fermata.exe` and open the page to measure
   (or leave the empty tab).
3. Wait at least eight seconds.
4. Run `powershell -ExecutionPolicy Bypass -File scripts\measure.ps1`. It sums Fermata
   and every process it started.

Private committed memory is the most useful process-total figure. Summing each
process's working set can count shared engine pages more than once. Web pages vary
greatly, and media-heavy or complex sites use more memory while active.

Compare the same page, engine version, settle time, and measurement type when
evaluating changes. A raw comparison against a browser with restored tabs,
extensions, or background services is not meaningful.
