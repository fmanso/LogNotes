# Design

## Context

The window is a single `ApplicationWindow` in `lognotes-qt/qml/main.qml`, 820 x 900, `visible` from creation
and faded in once the store answers. It sets no `flags`, so on Windows the system draws the title bar, and
nothing in QML provides dragging, resizing, minimizing, maximizing, or closing. `main.rs` creates a
`QGuiApplication` and a `QQmlApplicationEngine` and loads the window; the only platform branch today is the
data path, guarded by `cfg!(windows)`.

CI and the livetest pin Qt 6.8.3; the development machine builds against 6.12.1. `Qt.ExpandedClientAreaHint`
and `Qt.NoTitleBarBackgroundHint` exist since 6.9 and QML exposes them from 6.10 on (checked with a probe on
the local Qt). The X11 platform plugin ignores them, so on Linux they would change nothing.

## Goals / Non-Goals

**Goals:**

- No operating-system title bar on Windows, with the frame's behaviours kept: move, resize, double-click
  maximize, system menu, shadow, rounded corners.
- The three window controls drawn from the app's palette, in the existing 48 DIP top bar, without moving the
  search field below its placeholder width.
- One Qt bump to the newest release aqt can install with WebEngine on both platforms, with the Linux build
  and livetest still green.

**Non-Goals:**

- Changing the Linux frame, the default window size, or the writing column's width.
- The Snap Layouts flyout on hover. Win+Z still opens it; returning `HTMAXBUTTON` would need a window-proc
  subclass and is not worth it now.
- Persisting window geometry, or a second window.

## Decisions

### Qt 6.10.3 instead of hand-building a frameless frame on 6.8

On 6.8, `Qt.FramelessWindowHint` makes the Windows plugin create the window with `WS_POPUP` and nothing
else: no `WS_THICKFRAME`, no `WS_SYSMENU`, no min/max/close, no shadow. All of it would be rebuilt in QML
(`startSystemMove`, eight `startSystemResize` zones, three buttons, double-click), with a worse result.
6.10.3 is the newest version aqt can install with WebEngine on both platforms. 6.11 and later publish the
Windows packages in a per-architecture layout aqt 3.3.0 cannot read, and 6.12.1's Linux package does not
list WebEngine. It implements the expanded client area on Windows: the client area covers the whole window,
DWM keeps the shadow and corners, and Qt hit-tests the title zone for dragging, double-click, the system
menu, and the resize borders. `windeployqt` handles the package with no change.

### The exact flags, and why the button hints are absent

```
Qt.Window
| Qt.ExpandedClientAreaHint      // client area covers the title bar; DWM keeps shadow and corners
| Qt.NoTitleBarBackgroundHint    // Qt's title-bar overlay paints no background
| Qt.CustomizeWindowHint         // stops Qt from re-adding the default title hints
| Qt.WindowSystemMenuHint        // WS_SYSMENU, so right-click and Alt+Space have a menu
```

`CustomizeWindowHint` is load-bearing: without it Qt adds `WindowTitleHint` and the three button hints, at
which point it draws the title text and its own buttons over ours. 6.12 does that even when the client-area
hints are present, because its `fixTopLevelWindowFlags` ignores them when matching a bare `Qt::Window`.
`WindowMinimizeButtonHint`,
`WindowMaximizeButtonHint`, and `WindowCloseButtonHint` are deliberately absent: with `CustomizeWindowHint`
set, any of them makes Qt's overlay paint its own control, and there is no flag that keeps the hit test
while suppressing the paint. The cost is that Qt greys `SC_CLOSE` and does not set `WS_MINIMIZEBOX` or
`WS_MAXIMIZEBOX`; the shim below restores both.

The flags are set in QML, not after `engine.load()`:

```qml
flags: Qt.platform.os === "windows" ? (...) : Qt.Window
```

Declarative flags are applied when the native window is created. Setting them afterwards calls
`setWindowFlags_sys`, which recreates the HWND mid-fade and can flash the window at its new size.

### `topPadding: 0`, because the safe area would push the bar down

With `ExpandedClientAreaHint` the Windows plugin reports the title bar height (~31 DIP) as the window's
safe-area margin. Since Qt 6.9 an `ApplicationWindow` binds its `topPadding` to that margin, so the whole
content item starts below it and the window colour shows as an empty strip above the bar. The app's bar is
the title bar, so it overrides the padding once (`topPadding: 0`); the other three margins are zero on this
platform and stay automatic.

### The three controls are QML items, not font glyphs

Each control is 44 x 48, flush to the window's right edge, with a full-height hover. The glyphs are drawn
with rectangles: a 10 x 1 bar for minimize, a 10 x 10 outline for maximize (two offset outlines for
restore), and two 1 x 11 rotated bars for close. Font glyphs are avoided for the reason the settings button
says "Settings": a glyph can resolve through the colour emoji font and arrive in someone else's colour.
Close uses `theme.danger` on hover with `theme.page` glyphs, the same pairing as the `danger` button
variant. The middle control switches between maximize and restore from `root.visibility`.

The native hit-test zone is the top ~31 DIP of the bar, so the bar's lower 17 DIP does not drag. Users grab
the bar around its centre, which is inside the zone, so no `DragHandler` is added; one would have to fight
the buttons for presses.

### The overflow menu reuses the page header's popup

`Board +` and `Date` move into a `…` button beside the controls, opening the same `Popup` + `QuietButton`
pattern as `pageMenu` (`main.qml:2684`), with the theme's panel and border. The items call the existing
handlers (`newBoardDialog.open()`, `datePopup.openFor(-1, "open")`). `Block +` stays in the row and keeps
`visible: journal.view === "board"`, because it is the only path to add a card to the canvas.

At 820 DIP with the platform's font, the board view has ~196 DIP for the search field with all eight
buttons. Removing `Board +` and `Date` frees ~137, the `…` costs ~40, and the controls cost 132 while the
old 14 DIP right margin goes away: the search lands around 190 DIP, above the ~150 its placeholder needs.

### One Windows-only shim for the system menu and the dark border

A new `window_shim.cpp` exposes two calls; both are compiled on every platform with `#ifdef _WIN32` bodies
and no-ops elsewhere, and Rust calls them under `cfg!(windows)`:

- `lognotes_prepare_window(const QQmlApplicationEngine&)`: takes the root window's handle, sets
  `WS_MINIMIZEBOX | WS_MAXIMIZEBOX`, resets the system menu Qt built before those style bits existed, and
  enables `SC_MINIMIZE`, `SC_MAXIMIZE`, and `SC_CLOSE`. Without it, Alt+Space and right-click show a menu
  whose every entry is grey.
- `lognotes_set_dark_frame(bool)`: `DwmSetWindowAttribute(DWMWA_USE_IMMERSIVE_DARK_MODE)`. The app's theme
  lives in QML, so Qt's palette-based dark border cannot follow it. The window's `onDarkThemeChanged` calls
  a `Journal` invokable, which is the one place every theme change passes through: the stored theme
  arriving after launch and the user's toggle.

The window handle comes from the engine's root object (`QQuickWindow::winId()`), which the shim takes as a
parameter; `main.rs` passes the engine once after load. This keeps the platform branch to one file plus the
`cfg!(windows)` call sites, in the same spirit as the data path in `main.rs`.

Alternative considered: a `QObject` of its own exposed to QML for the theme call. It is more moving parts
than a `cfg`-guarded line in an invokable, and the window's theme handler is already the single place the
app theme changes.

## Risks / Trade-offs

- **Qt 6.10 renders Qt Quick Controls differently from 6.8** → the livetest screenshots are the check; budget
  a pass over the bar, dialogs, menus, and scrollbars, and fix any drift before calling it done.
- **The Windows job must install 6.10.3** → the workflow pins the last version aqt can install with WebEngine
  on both platforms. A bump past 6.10 needs a newer aqt, or the Qt installer, because 6.11 and later use a
  per-architecture Windows layout that aqt 3.3.0 cannot read.
- **Qt's overlay hit-test synthesises presses into QML** → a bar item that ignores presses becomes a caption
  drag. Every interactive item in the bar accepts its presses; the empty areas are meant to drag.
- **The system menu depends on the shim** → if it fails, the menu is greyed but the window still closes via
  the control and Alt+F4; the failure is cosmetic, not a lockout.
- **Windows accessibility tools see no `WS_CAPTION`** → the window still has a title for the taskbar and
  Alt+Tab (`SetWindowText` is unaffected); screen-reader verification is manual and listed with the Windows
  check.
- **The livetest cannot see any of this** → the Linux run proves the flags stayed default and the `…` menu
  works; the Windows scenarios are listed in `coverage-baseline.txt` and checked by hand with screenshots.
- **The whiteboard change is still open and edits the same top bar and livetest board scenario** → land
  this after `replace-whiteboard-with-excalidraw` archives, or rebase the bar edits onto it.

## Migration Plan

No data changes. The change ships with the next build; reverting it is reverting the commit, and Qt can stay
at 6.10.3 because the app uses nothing older-only.
