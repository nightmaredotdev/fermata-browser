# Shortcuts and controls

The top bar has only a settings icon and three window controls (minimize,
maximize, close, as gray rings) on the right. Everything else is a shortcut or a
mouse gesture. Shortcuts work whether
focus is in the address bar or inside a web page. In a combo, `+` only joins the
keys: `Ctrl+,` means hold Ctrl and press the comma key.

## Keyboard

| Action | Default |
|---|---|
| Focus the address bar | `Ctrl+L` |
| New tab | `Ctrl+T` |
| Close the active tab | `Ctrl+W` |
| Next tab | `Ctrl+Tab` |
| Previous tab | `Ctrl+Shift+Tab` |
| Reopen the last closed tab (up to 10, kept only in memory) | `Ctrl+Shift+T` |
| Fill a login from KeePassXC (press again for the site's next login) | `Ctrl+Shift+L` |
| Open the page's developer tools in their own window | `F12` |
| Zoom the page in / out / back to 100% | `Ctrl+plus` / `Ctrl+minus` / `Ctrl+0` |
| Split: side by side with the tab to the right / to the left | `Ctrl+Alt+\` / `Ctrl+Alt+Shift+\` |
| Split: above the tab to the right / below the tab to the left | `Ctrl+Alt+/` / `Ctrl+Alt+Shift+/` |
| Open the settings menu | `Ctrl+,` (Ctrl + comma); `Escape` closes it |
| Leave the address bar | `Escape` (restores the page address) or `Enter` (navigates) |
| Minimize / maximize / close the window | `Win+↓` / `Win+↑` / `Alt+F4` |

Closing the last remaining tab closes Still, like closing the window; a page cannot
close it by itself. Closing Still always clears browsing data. After `Alt+Tab`, keyboard focus returns to the active page.

## Split view

Two tabs can share the page area, side by side or one above the other.

- The split shortcuts pair the active tab with its neighbour in the tab strip. With
  no tab on that side, they do nothing.
- The page you last clicked or typed in is the active tab: the address box, `Enter`,
  zoom and shortcuts all apply to it. The other tab gets a lighter plate in the strip.
- Switching to a tab outside the split shows that tab alone; switching back to either
  split tab shows the split again.
- Pressing a shortcut of the same direction ends the split; the other direction turns
  it. Closing either tab, or dragging the line close to an edge, also ends it.
- A split counts as one tab towards **Tabs kept in RAM**, so both pages stay live
  with the default of 1. When memory runs low, only tabs off screen are unloaded.
- A video going fullscreen fills the screen alone; leaving fullscreen shows the split
  again.

## Mouse

- **Click** a tab to switch to it; **middle-click** it to close it.
- **Double-click empty top-bar space** to open a new tab. At least 48 px after the
  last tab, before the settings icon, always stays empty for this, however many tabs
  are open.
- **Middle-click or Ctrl+click a link** (or follow one that opens a new window) to
  queue it as a sleeping tab at the end of the strip. Nothing loads until you open it.
- **Sign-in and payment popups** (a window a site opens with a set size after you
  click) open as an active tab next to the page that opened it, still connected to
  it, and close themselves when done. Both stay awake while the popup is open.
- **Fullscreen** (a video's fullscreen button) hides the top bar and fills the screen;
  `Escape` or the page's own button leaves it, as does switching tabs.
- **Ctrl+scroll** over a page zooms it. Any zoom other than 100% shows at the end of
  the address box. Each tab keeps its own zoom, even after it sleeps, until Still closes.
- **Drag a tab onto a page** to split: a see-through preview shows the half it will
  take, towards the nearest edge. **Drag the line** between split pages to resize
  them; dragging it close to an edge ends the split.
- **Scroll wheel** over the tab strip slides it sideways, only when there are more
  tabs than fit.
- **Drag** the top bar to move the window.
- **Settings icon** opens the settings menu: tabs kept in RAM, blocking, software
  rendering, encrypted DNS, forgetting sites that are not open in a tab, JavaScript,
  strict HTTPS, WebRTC through the main route only, no referrer to other sites,
  hiding from screenshots and screen sharing, and permissions refused without
  asking. A choice applies and saves at once.

## Keyboard and mouse parity

| Action | Keyboard | Mouse |
|---|---|---|
| Focus / leave the address bar | `Ctrl+L` / `Escape`, `Enter` | Click it / click the page |
| New tab | `Ctrl+T` | Double-click empty top-bar space |
| Close tab | `Ctrl+W` | Middle-click the tab |
| Switch tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` | Click the tab |
| Zoom the page | `Ctrl+plus` / `Ctrl+minus`, `Ctrl+0` | `Ctrl+scroll` |
| Split the page | `Ctrl+Alt+\`, `Ctrl+Alt+/` (`Shift` for the other side) | Drag a tab onto the page |
| Resize / end a split | Same direction again ends it, the other turns it | Drag the line; to an edge ends it |
| Reach overflowing tabs | Active tab scrolls into view | Scroll wheel |
| Open / close the settings menu | `Ctrl+,` / `Escape` | Settings icon / click elsewhere |
| Change a setting | Arrow keys, `Enter` | Click |
| Window controls | `Win+arrows`, `Alt+F4` | Window buttons, drag the top bar |

## Tab indicators

- **Accent dot with halo:** the active tab.
- **Lighter plate with a gray dot:** the other tab of a split, shown beside the
  active one.
- **Gray dot:** a live background tab (only with `maxLiveTabs` above 1).
- **Faded dot:** a sleeping tab. Its page is closed and uses no memory; clicking it
  reloads the page from its last address.
- **Hollow dot:** the tab is loading. It does not animate, so loading costs no redraws.

Titles hide once tabs get narrow; this is intentional.

## Changing shortcuts

Shortcuts have no Settings control. Edit the `shortcuts` section of
`%APPDATA%\org.stillbrowser.app\preferences.json` while Still is closed:

```json
"shortcuts": {
  "focusAddress": "Ctrl+L",
  "newTab": "Ctrl+T",
  "closeTab": "Ctrl+W",
  "nextTab": "Ctrl+Tab",
  "previousTab": "Ctrl+Shift+Tab",
  "reopenTab": "Ctrl+Shift+T",
  "customize": "Ctrl+,",
  "fillLogin": "Ctrl+Shift+L",
  "devTools": "F12",
  "splitRight": "Ctrl+Alt+\\",
  "splitLeft": "Ctrl+Alt+Shift+\\",
  "splitBelow": "Ctrl+Alt+/",
  "splitAbove": "Ctrl+Alt+Shift+/"
}
```

A combo is any of `Ctrl`, `Shift`, `Alt`, `Meta` joined with `+`, followed by one
key. Keys that also work inside web pages: `A`–`Z`, `0`–`9`, `F1`–`F12`, `Tab`,
`Escape`, `,`, `.`, `/` and `\` (written `\\` in the file). Keys are matched by
position on a US layout. A `Ctrl+Alt` combo is ignored while AltGr is held, so
layouts that type characters with AltGr keep them.
Use at least `Ctrl` or `Alt` so the combo does not interfere with typing.

If a shortcut stops working, delete
`preferences.json`. Still recreates it with the defaults on the next launch.

## How it works

Each web page runs in its own WebView2 instance, which receives key presses before
Still does. Every page view registers a WebView2 accelerator-key hook, and the
address box checks its own key presses the same way (`forwarded_shortcut` in
`src-tauri/src/privacy.rs`). When a combo matches a configured shortcut, the key
press is kept from the page and Still runs the action. All other keys reach the page
unchanged.
