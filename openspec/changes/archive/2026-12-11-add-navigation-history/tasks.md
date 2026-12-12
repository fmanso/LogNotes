# Tasks

## 1. OpenSpec

- [x] 1.1 Create the `add-navigation-history` change with a proposal that chooses a new capability over
  extending `journal-navigation`, and a design covering where the stacks live, the entry shape, the cap,
  the flush path, the search decision, and the X1/X2 exclusion.
- [x] 1.2 Write the `navigation-history` delta and the `sidebar-navigation` and `keyboard-shortcuts`
  deltas, each requirement with scenarios.
- [x] 1.3 Run `openspec validate add-navigation-history --strict` and fix every finding before code.

## 2. Journal view state

- [x] 2.1 Add `view_query` to the journal properties, set from the snapshot mode, so full results know and
  expose their query.
- [x] 2.2 Add qinvokables to restore the journal's loaded days, find a row by block id, find the first
  editable row, and stop `open_block` being reached directly by a board card: publish the card's request
  as a view signal for QML and clear it after handling.

## 3. Session history in QML

- [x] 3.1 Add the two stacks and their 50-entry cap, capture a destination on leave (kind, name, query,
  block id, offset, journal loaded days, first visible row), and make Back/Forward restore with the
  forward-clear rule and the no-op edges.
- [x] 3.2 Route every destination change through the wrappers: link/page/sidebar, the search block hit,
  the full-results step, the date picker, the source jump, and the board card. Leave editing, folding,
  the theme, the sidebar toggle, Settings, and the help alone. Make the outline/board switch update the
  remembered mode without pushing.
- [x] 3.3 Flush pending editor text on leave, drain the board canvas through the closing path, and restore
  the caret by block id with the first-editable fallback after the snapshot lands. Restore the journal
  chunk and first visible row.

## 4. Shortcuts and shell

- [x] 4.1 Add window `Alt+Left`/`Alt+Right` shortcuts with the claim pattern and the modal, help, and
  Settings guards, and claim the same keys in the block editor so `TextEdit` does not move by word.
- [x] 4.2 Add Back and Forward to the sidebar's pinned section, enabled from the stacks, with their
  shortcut in a tooltip. Leave the top bar untouched.
- [x] 4.3 Add both keys to the Global group of the shortcuts help and keep the existing group order.

## 5. Proof

- [x] 5.1 Add a dedicated navigation livetest with its own store and seed pages: link round trip with the
  origin block; A-B-C Back/Back/Forward/Forward; a new navigation clearing Forward; journal and day with
  the loaded chunk restored; the outline/board switch creating no entry; unsaved text and a canvas change
  surviving Back and Forward; deleted and folded blocks falling back to the first editable block; Back at
  the origin keeping focus and text; Settings and the help standing the keys down; the sidebar buttons'
  states and click; and a search-results round trip with the query.
- [x] 5.2 Cite every new scenario in the livetest, and baseline only the 50-entry cap scenario that no
  reasonable test walks.
- [x] 5.3 Run `make lint`, `make test`, the offscreen livetest scenario, and `openspec validate` on the
  exact head, all green.

## 6. Docs and close-out

- [x] 6.1 Update `lognotes-qt/SPEC.md` (shell, shortcuts, history lifetime and cap) and any shell comment
  whose behavior changed.
- [x] 6.2 Archive the change with the main specs synced, then re-run `make lint` so spec coverage checks
  the synced scenarios.
