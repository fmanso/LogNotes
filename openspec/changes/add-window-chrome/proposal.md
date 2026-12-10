# Proposal

## Why

On Windows the window wears the operating system's title bar: the system font, the system colours, and a
system icon, sitting above a window whose entire chrome is drawn from the app's own palette. It is the last
piece of foreign chrome in the app, and the same reason the dialogs were re-drawn rather than left native.
Qt 6.10 can remove it without giving up what the bar provides: `ExpandedClientAreaHint` hides the
title bar while DWM keeps the shadow, the rounded corners, the resize borders, dragging, double-click to
maximize, and the system-menu hit testing. The app then draws only the three controls, and the content
starts ~31 DIP higher. The one affordance the app-drawn controls give up is the Snap Layouts flyout on
hover; Win+Z still opens it.

## What Changes

- **Windows only**: the window uses `ExpandedClientAreaHint | NoTitleBarBackgroundHint | CustomizeWindowHint
  | WindowSystemMenuHint`, so the client area covers the title bar. Linux keeps `Qt.Window` and its
  compositor frame.
- The existing 48 DIP top bar becomes the title bar. Three controls are drawn at its right end with the
  theme palette and rectangle glyphs, not font glyphs: minimize, maximize/restore (following the window
  state), and close.
- `Board +` and `Date` move into a `…` menu beside the controls, reusing the popup presentation the page
  header already uses. `Block +` stays in the bar, visible only on a board, because it is the only way to
  add a card there.
- A small Windows-only shim re-enables the system menu's Minimize, Maximize, and Close items, which Qt
  greys out when the window draws its own controls, and marks the native border dark while the dark theme
  is active.
- Qt moves from 6.8.3 to 6.10.3 in CI and in the Windows package. `windeployqt` needs no
  other change. 6.10.3 is the newest version aqt can install with WebEngine on both platforms: 6.11 and
  later use a per-architecture Windows layout that aqt 3.3.0 cannot read, and 6.12.1's Linux package does
  not list WebEngine.

## Capabilities

### New Capabilities

- `window-chrome`: the window's own frame on Windows — no OS title bar, the controls the app draws, and
  the top bar that holds them.

### Modified Capabilities

<!-- None. Moving Board + and Date into the bar's menu changes no requirement: journal-navigation still
     offers the date picker and whiteboard-canvas still creates a board. -->

## Impact

- `lognotes-qt/qml/main.qml`: the window flags, the top bar, the three controls, and the `…` menu.
- `lognotes-qt`: a Windows-only window shim (C++ with a Rust entry point) for the system menu and the dark
  border, wired in `build.rs` and `main.rs`; no new crate dependency.
- `.github/workflows/ci.yml` and `livetest.yml`: `QT_VERSION` 6.8.3 → 6.10.3. The Windows package script is
  unchanged.
- `lognotes-qt/SPEC.md`, `architecture.md`, and `README.md`: the window's chrome and the one platform branch
  it adds.
- `lognotes-qt/src/livetest.rs`: the `…` menu is exercised on Linux; the Windows chrome cannot be, so its
  scenario is listed in `openspec/coverage-baseline.txt` with a manual check.
