# Still 1.0.0 Beta 3

Beta 3 rebuilds Still directly on Windows and WebView2, without the Tauri framework.
It looks and works the same, but uses far less memory when no page is open.

## What changed

- **An empty tab costs about 2 MB.** The web engine now runs only while a tab shows a
  page and stops a few seconds after the last one closes. Before, an idle Still used
  about 142 MB in 7 processes; now it is one process with no CPU use. Typing in the
  address bar starts the engine early so pages still open quickly.
- **Pages use a little less memory:** a Wikipedia article about 206 MB instead of
  250 MB.
- **New setting: Software rendering.** Pages are drawn by the CPU instead of the GPU,
  which saves roughly 50–170 MB per page at the cost of more CPU while scrolling or
  playing video. Off by default.
- **Smaller download:** `Still.exe` is 0.54 MB (was 2.46 MB) and is still portable.
- **Window:** native Windows frame without a title bar, so resizing from every edge,
  snapping and the window shadow are handled by Windows.
- **Toolbar:** smoother rounded shapes, tabs shrink to fit before the strip scrolls,
  and the settings icon is now three dots.
- **Privacy:** WebView2 crash reports stay on the PC instead of going to Microsoft,
  and the exe ignores outside settings that could open a debugging port. Cookie
  banners are checked four times per page instead of after every page change.
- **Fixes:** the address bar no longer keeps a stale address after a page navigates
  by itself, and with one live tab, opening a page in a second tab no longer leaves
  two pages loaded.

Removed: the HTML home page (an empty tab is now just empty) and the installer.

## Windows notice

Still is not digitally signed yet, so Windows SmartScreen may show **Unknown
publisher**. Download only from the official GitHub release and compare the SHA-256
checksums before running it. A warning naming a specific detected threat is
different; do not bypass it, and report the detection through GitHub Issues.

## Send bugs

Found a bug? Open a GitHub Issue or send me a friend request on Discord at **srt_alban**.

## Checksums

- `Still-1.0.0-beta.3-Windows-x64-portable.zip` — SHA-256: `226CF66002E4A1537F7C03D5C28DF369F49C9BA7A4EBC093A2AE9332DC8EF3B7`
- `Still.exe` — SHA-256: `EE263749D63FBBCB185E12E74E81AC33393DBA97E7866CB4F9B8DF88A3B5F8F7`
