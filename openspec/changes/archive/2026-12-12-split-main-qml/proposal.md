# Proposal

## Why

At `fdae8d0` the whole window is one file: `lognotes-qt/qml/main.qml` is 5,987 lines. It holds the
window state, every shortcut, the shell, the column and its block delegate, the board's WebEngine view,
the search preview, the date picker, Settings, and fourteen dialogs. The line count is the symptom; the
cost is that a reader cannot tell which state belongs to the window and which belongs to a control, and
that a change to any one surface has to be made inside a 6,000-line file.

This is the last slice of the UX chain. Slice 5 (accessibility and note size) is already merged as
`fdae8d0`; it is what took the file from 4,720 to 5,987 lines.

## What Changes

- `main.qml` becomes the shell composition: the `ApplicationWindow`, the one `Theme` instance, the window
  state, the model wiring, the shortcuts, and the column's `ListView`.
- Each visual responsibility moves to its own uppercase QML component: the theme and custom controls, the
  slash and link menus, the page menu, the search preview, the dialogs and Settings page, the top bar,
  the sidebar, the page header, the remote strip, the board view, and the block row delegate.
- Every new file is registered in `lognotes-qt/build.rs` with `QmlModule::qml_files`, which also writes the
  uppercase files into the module's `qmldir`; no hand-written qrc, no CMake copy.
- `lognotes-qt/SPEC.md` gains the QML file map and the ownership rule: the root owns cross-cutting state
  and the delegate exposes its editor through an alias.

There is no behavior delta. No spec under `openspec/specs/` names `main.qml` or the QML file layout, so
this change has no capability deltas and `openspec archive --skip-specs` is the honest archive. The
behavior contract stays exactly as it is; the proof is the unchanged live-test scenario count and the
unchanged object names, accessible names, focus choreography, shortcut guards, text, and sizes.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. This is a behavior-preserving structural refactor; inventing a capability for file layout would
put an implementation detail in the behavior contract.

## Impact

- `lognotes-qt/qml/main.qml`: 5,987 lines before, the shell composition after.
- `lognotes-qt/qml/`: new per-responsibility component files (the map is in `design.md`).
- `lognotes-qt/build.rs`: one `qml_files` list; the module URI and `main.qml` entry point do not change.
- `lognotes-qt/SPEC.md`: the file map and the root/delegate ownership rule.
- `README.md`: only if the build tree becomes visibly different for someone building; the files stay in
  `lognotes-qt/qml/`, so no change is expected.
- No Rust source changes. `journal.rs` is out of scope; `driver.rs` only if registration forced renames,
  which it does not.
