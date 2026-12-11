# Tasks

## 1. Keyboard fold

- [x] 1.1 Add `foldCurrentBlock()` in `main.qml`: modal stand-down, `claimShortcutAction()`, the
  `Ctrl+Shift+S` guard scope (Settings, board, search results, text fields), `currentBlockRow()`
  validity, a note-line refusal for a leaf or no valid row, the structural-key flush (stop the
  debounce, edit when the text differs), then `toggleFold()` on that row. Add the `Ctrl+.` window
  shortcut and the delegate claim so exactly one side acts.
- [x] 1.2 Grow the `foldButton` mouse target to 24x24 DIP centred on the chevron, without moving
  the chevron or the text layout.

## 2. Slash commands

- [x] 2.1 Add `Fold/Unfold block`, `Delete block`, `Indent block`, and `Outdent block` to
  `blockCommands`, and their `runSlash` cases. Refusals (leaf fold, placeholder delete) keep the
  typed text as ordinary text and answer through `show_note`.
- [x] 2.2 Delete: guard `model.placeholder`, compute the previous/next editable neighbour before
  removing (skipping the deleted subtree), and land the caret there; `journal.remove(row)`
  deletes the subtree as the existing one core call.
- [x] 2.3 Add `indent_with_content` / `outdent_with_content` in core as one composite action each
  (content plus position), sharing the position computation with `indent` / `outdent`, and the
  matching bridge invokables and commands. Prove one undo step in a core test.

## 3. Help and specs

- [x] 3.1 Add `Ctrl+.` to the help's Editor group and the four slash commands to its Menus group.
- [x] 3.2 Update `block-arrangement` (keyboard and slash fold, the fold target, slash delete,
  slash indent/outdent) and `keyboard-shortcuts` (`Ctrl+.` entries and its current-block scope),
  and cite the new scenarios from the tests that prove them.

## 4. Livetest and docs

- [x] 4.1 Extend the livetest: `Ctrl+.` folds and unfolds with the caret on the parent, `Ctrl+.`
  on a leaf changes nothing and leaves a note, folding leaves the undo stack unchanged, `Ctrl+.`
  behind a modal does nothing, `/fold` and `/unfold`, `/delete` of a block with children restored
  by one `Ctrl+Z`, `/delete` on the placeholder and on the first block, and `/indent` / `/outdent`
  with one `Ctrl+Z` restoring text and depth together.
- [x] 4.2 Update `lognotes-core/SPEC.md` (the composed commands) and `lognotes-qt/SPEC.md` (the
  fold shortcut, the slash list, the fold target).

## 5. Verification

- [x] 5.1 Run `make lint`, `make test`, `openspec validate`, and the livetest (offscreen where the
  Wayland session cannot activate the synthetic window); report exact results.
