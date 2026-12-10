# Tasks

## 1. Qt 6.10 everywhere

- [x] 1.1 Raise `QT_VERSION` to 6.10.3 in `.github/workflows/ci.yml` and `.github/workflows/livetest.yml`, and verify the Linux job passes lint, tests, `make dist`, and the scheduled livetest with it.
- [x] 1.2 Verify the Windows job installs 6.10.3 with `qtwebengine`, `qtwebchannel`, and `qtpositioning` and builds the app; if aqt cannot supply that module set, stop and report instead of silently pinning another version.
- [x] 1.3 Update README's Qt requirement from "6.8 or newer" to 6.10, and verify the documented build command still works as written.

## 2. Window flags and the three controls

- [x] 2.1 Set the window flags in `main.qml` for Windows only (`ExpandedClientAreaHint | NoTitleBarBackgroundHint | CustomizeWindowHint | WindowSystemMenuHint`), leaving `Qt.Window` elsewhere; verify the app starts on Linux with its compositor frame in the livetest screenshot.
- [x] 2.2 Add a driver hook that reports the window's flags and a livetest assertion that the expanded-client-area flag is absent on Linux, citing `window-chrome / The window draws its own frame on Windows / Linux keeps its frame`; verify `make livetest` passes.
- [x] 2.3 Add minimize, maximize/restore, and close controls at the right of the top bar: 44 x 48, rectangle glyphs, theme text and hover colours, danger on close hover, maximize switching from `visibility`; verify on Windows by hand that each control does its job and that the Linux window renders unchanged.
- [x] 2.4 Document the bar's anatomy and the reason the controls are drawn by the app in `lognotes-qt/SPEC.md`, and verify the text matches what the QML does.

## 3. The overflow menu

- [x] 3.1 Move `Board +` and `Date` into a `…` popup beside the controls, reusing the page header's popup presentation and the existing handlers; verify each item still opens its dialog.
- [x] 3.2 Keep `Block +` in the top bar with `visible: journal.view === "board"`; verify it still opens the block picker from a board.
- [x] 3.3 Add livetest steps that open the `…` menu and exercise both items, citing `window-chrome / The top bar keeps the search and the primary commands / Secondary commands in the menu` and `… / Add a card stays in the bar`; verify the run's screenshots.
- [x] 3.4 Add the Windows-only scenarios to `openspec/coverage-baseline.txt` (no title bar, drag, resize, double-click, system menu, controls in both themes, close hover, maximize/restore, search placeholder) and verify `make spec-coverage` passes.

## 4. The Windows shim

- [x] 4.1 Add `window_shim.cpp`/`.h` with `lognotes_prepare_window` and `lognotes_set_dark_frame`, compiled on every platform with `#ifdef _WIN32` bodies, and wire it into `build.rs`; verify the Linux build and clippy still pass and the Windows job compiles it.
- [ ] 4.2 Call `prepare` after the engine loads, and wire the `apply_window_theme` invokable the window's theme handler calls, both under `cfg!(windows)`; verify on Windows that Alt+Space and right-click show Minimize, Maximize, and Close enabled, and that the border is dark while the dark theme is active.
- [x] 4.3 Update `architecture.md` where it calls the data path the only OS-specific surface, naming the window chrome as the second; verify the text matches the code.

## 5. Integration

- [ ] 5.1 Run the manual Windows pass with screenshots: no title bar, drag, resize from an edge, double-click maximize, Win+Z, the three controls, the system menu, the dark border, and the search field at the default size in the board view; record each result.
- [x] 5.2 Run `make lint`, `make test`, `make livetest`, and `make spec-coverage` on Linux and verify all pass.

## Workflow follow-up

- Archive the change after the manual Windows pass is recorded.
- Re-run the livetest on the Windows machine after archive if the bar's layout changes again.
