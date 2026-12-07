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
| Swap the page with what shares its line in a split | `Ctrl+Alt+Enter` |
| Turn that split: side by side ↔ one above the other | `Ctrl+Alt+Shift+Enter` |
| Take the page out of a split, staying on the split | `Ctrl+Alt+Backspace` |
| Pop the page out of a split and show it alone | `Ctrl+Alt+Shift+Backspace` |
| Open the settings menu | `Ctrl+,` (Ctrl + comma); `Escape` closes it |
| Leave the address bar | `Escape` (restores the page address) or `Enter` (navigates) |
| Minimize / maximize / close the window | `Win+↓` / `Win+↑` / `Alt+F4` |

Closing the last remaining tab closes Still, like closing the window; a page cannot
close it by itself. Closing Still always clears browsing data. After `Alt+Tab`, keyboard focus returns to the active page.

## Split view

Up to four tabs can share the page area: side by side, one above the other, or any
mix (a 2×2 grid, four in a row, one large page beside two small ones).

- The split shortcuts cut the active page in two, with the nearest tab in that
  direction of the strip that is not already on screen. Nothing happens if there is
  no such tab, with four pages on screen, or when the halves would be narrower than
  300 px.
- The page you last clicked or typed in is the active tab: the address box, `Enter`,
  zoom and shortcuts all apply to it.
- In the tab strip, a split's tabs sit next to each other in their order on screen,
  inside one outlined plate. The plate is filled while the split is on screen and
  only outlined while another tab is shown.
- `Ctrl+Alt+Enter` swaps the active page with what shares its line: the other page,
  or the group of pages on the other side. Press it again to swap back.
  `Ctrl+Alt+Shift+Enter` turns that same split: side by side becomes one above the
  other, and back.
- `Ctrl+Alt+Backspace` takes the active page out and keeps you on the split; the page
  beside it takes its space, and the tab stays open in the strip. Closing a tab does
  the same. `Ctrl+Alt+Shift+Backspace` (or double-clicking a split tab) pops the page
  out and shows it alone; the rest stay a split.
- Hovering a split tab shows the move cursor: it can be dragged onto the pages.
- The focused page of a split has a thin light frame around it.
- Pressing a split shortcut twice quickly stretches the page it just added along the
  whole edge, beside every page: from A|B, `Ctrl+Alt+/` twice puts the new page under
  both. Dropping a tab on the outer edge of the page area does the same.
- Dragging a line close to an edge closes the side it squeezes. Dragging a tab that
  is already on screen onto another page's edge moves it there.
- Dropping a tab in the **middle** of a page (the preview covers the whole page)
  swaps the two; a tab that was not on screen takes that page's place instead, and
  the page's tab leaves the split.
- Dragging a split tab out of its group and dropping it on the tab strip takes it
  out of the split, keeping you on the split.
- Switching to a tab outside the split shows that tab alone; switching back to any
  of its tabs shows the split again.
- A split counts as one tab towards **Tabs kept in RAM**, so every page in it stays
  live with the default of 1, and off screen they sleep together. When memory runs
  low, only tabs off screen are unloaded.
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
  take, towards the nearest edge. In the middle of a page of a split, the preview
  covers the whole page and the drop swaps the two. On the outer edge of the page
  area, the preview covers a whole strip and the tab goes beside every page. Drop a split tab back on the
  strip, outside its group, to take it out; double-click it to pop it out and show
  it alone. **Drag the line** between split pages to resize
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
| Pop a page out and show it | `Ctrl+Alt+Shift+Backspace` | Double-click its tab |
| Swap / turn / leave a split | `Ctrl+Alt+Enter` / `Ctrl+Alt+Shift+Enter` / `Ctrl+Alt+Backspace` | Drop a tab in the middle of a page / onto another page's edge / back on the strip |
| Resize / close a side | — | Drag the line / to an edge |
| Reach overflowing tabs | Active tab scrolls into view | Scroll wheel |
| Open / close the settings menu | `Ctrl+,` / `Escape` | Settings icon / click elsewhere |
| Change a setting | Arrow keys, `Enter` | Click |
| Window controls | `Win+arrows`, `Alt+F4` | Window buttons, drag the top bar |

## Tab indicators

- **Accent dot with halo:** the active tab.
- **Outlined group:** the tabs of a split; filled while the split is on screen, where
  the other pages show a gray dot.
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
  "splitAbove": "Ctrl+Alt+Shift+/",
  "leaveSplit": "Ctrl+Alt+Backspace",
  "popOutSplit": "Ctrl+Alt+Shift+Backspace",
  "swapSplit": "Ctrl+Alt+Enter",
  "turnSplit": "Ctrl+Alt+Shift+Enter"
}
```

A combo is any of `Ctrl`, `Shift`, `Alt`, `Meta` joined with `+`, followed by one
key. Keys that also work inside web pages: `A`–`Z`, `0`–`9`, `F1`–`F12`, `Tab`,
`Enter`, `Backspace`, `Escape`, `,`, `.`, `/` and `\` (written `\\` in the file). Keys are matched by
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
