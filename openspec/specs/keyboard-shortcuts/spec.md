# keyboard-shortcuts Specification

## Purpose
Makes the window's keyboard shortcuts discoverable and safe to use outside a block editor: a themed
help dialog lists them by context, and a shortcut that acts on a block only ever acts on a block
that is actually current.

## Requirements

### Requirement: Shortcuts help opens from the keyboard

`Ctrl+/` SHALL open the shortcuts help dialog from anywhere in the window, a block editor included —
except while another modal dialog is open, and except where the embedded board canvas holds keyboard
focus and its web content takes the key (the documented board-canvas limitation governs there).
`?` SHALL also open it, but only when focus is not in a `TextEdit` or `TextInput`, so `?` still
types where text is being typed. While the help is open, neither key SHALL stack a second copy of it.

#### Scenario: Ctrl+/ opens help

- **WHEN** the user presses `Ctrl+/` with the caret in a block
- **THEN** the shortcuts help dialog opens

#### Scenario: ? opens help outside a text entry

- **WHEN** focus is outside every text entry and the user presses `?`
- **THEN** the shortcuts help dialog opens

### Requirement: Help entries are grouped by context

The shortcuts help SHALL group its entries as Global, Editor, Search, and Menus. Global SHALL list
`Ctrl+K`, `Ctrl+B`, `Ctrl+Z`, `Ctrl+Shift+Z`, `Alt+Left`, and `Alt+Right`, and SHALL name the focus route:
Tab and Shift+Tab move between the window's controls when focus is outside a block, and Enter and Space
activate the focused control. Editor SHALL list Enter splitting a block,
Shift+Enter as a newline inside the block, `Ctrl+Enter` making the current block a task or marking it done,
`Ctrl+Shift+S` to schedule, `Ctrl+Shift+R` to toggle the day mode (remote/office), `Ctrl+.` to fold or
unfold the current block, Tab and Shift+Tab to indent and outdent, Backspace in an empty block deleting
it, and Up/Down at a block edge crossing blocks. Search SHALL list `Ctrl+Enter` in the field opening all
results. Menus SHALL list `/` including its `/fold`, `/delete`, `/indent`, and `/outdent` commands, `[[`,
and `#`, with Up/Down/Enter/Esc.

#### Scenario: Entries are grouped by context

- **WHEN** the shortcuts help opens
- **THEN** Global, Editor, Search, and Menus groups appear with the shortcuts above, and the
  `Ctrl+Shift+S` entry says it schedules the current block

#### Scenario: The focus route is documented

- **WHEN** the shortcuts help opens
- **THEN** Global names Tab and Shift+Tab as the route between controls outside a block and Enter and
  Space as the way to activate one

### Requirement: Escape closes help and returns focus

Pressing Escape while the shortcuts help is open SHALL close it without performing any action the
dialog lists, and focus SHALL return to the item that held it before the dialog opened — or to the
block row that held the caret, when that item is gone.

#### Scenario: Escape returns focus

- **WHEN** the shortcuts help is open and the user presses Escape
- **THEN** the dialog closes and focus is back where it was before the dialog opened

### Requirement: The schedule shortcut needs a current block

`Ctrl+Shift+S` SHALL open the schedule picker for a valid current block row — the live editing row,
or the current row when no editor is focused — and SHALL NOT invent a target row. With no valid
current block row in view (Settings included) it SHALL open nothing and schedule nothing.

#### Scenario: Current block without an editor

- **WHEN** no editor is focused, a valid current block row exists outside Settings, and the user
  presses `Ctrl+Shift+S`
- **THEN** the schedule picker opens for that block

#### Scenario: No current block opens nothing

- **WHEN** Settings is open and the user presses `Ctrl+Shift+S`
- **THEN** no schedule picker opens

### Requirement: The fold shortcut needs a current block

`Ctrl+.` SHALL toggle the fold of a valid current block row — the live editing row, or the current
row when no editor is focused — and SHALL NOT invent a target row. It SHALL stand down behind a
modal dialog, and SHALL NOT fold in Settings, in the search results, or while a text field holds
focus. On the board, with no valid row, or on a leaf, it SHALL change no data and refuse in the
note line — except where the embedded board canvas holds keyboard focus and its web content takes
the key before QML sees it, where the press is silent and no refusal is shown (the documented
board-canvas limitation).

#### Scenario: Fold without an editor

- **WHEN** no editor is focused, a valid current block row with children exists outside Settings,
  and the user presses `Ctrl+.`
- **THEN** that block folds, and pressing it again unfolds it

#### Scenario: Leaf refuses in the note line

- **WHEN** the user presses `Ctrl+.` in a block with no children
- **THEN** no data changes and the note line says the block cannot fold

#### Scenario: No current block in Settings

- **WHEN** Settings is open and the user presses `Ctrl+.`
- **THEN** no block folds and the note line says so

#### Scenario: No fold behind a modal

- **WHEN** a modal dialog is open and the user presses `Ctrl+.`
- **THEN** nothing folds and the dialog stays open

### Requirement: Back and Forward are window shortcuts

`Alt+Left` SHALL go back and `Alt+Right` SHALL go forward at window level. Exactly one of the block
editor and the window shortcut SHALL act on a press, through the shared shortcut claim; in a `TextEdit`
the key SHALL be claimed so its own line or word movement does not run.

#### Scenario: Alt+Left works inside an editor

- **WHEN** the caret is in a block, an earlier destination exists, and the user presses `Alt+Left`
- **THEN** the previous destination returns, and only one Back happens

#### Scenario: Alt+Right works outside an editor

- **WHEN** focus is outside a block, a forward entry exists, and the user presses `Alt+Right`
- **THEN** the next destination returns

### Requirement: History shortcuts stand down behind overlays

`Alt+Left` and `Alt+Right` SHALL stand down while a modal dialog or the shortcuts help is open and while
Settings is open. Where the embedded board canvas holds keyboard focus its web content may take the key
before QML sees it, which is the documented board-canvas limitation; the board SHALL keep working.

#### Scenario: A modal or the help stands the keys down

- **WHEN** a modal dialog or the shortcuts help is open and the user presses `Alt+Left` or `Alt+Right`
- **THEN** the view does not move and the dialog stays open

#### Scenario: Settings stands the keys down

- **WHEN** Settings is open and the user presses `Alt+Left` or `Alt+Right`
- **THEN** the view does not move and Settings stays open

### Requirement: Enter and Space activate the focused control

When a shell control has focus, Enter and Space SHALL run the same action as clicking it. In a block
editor, Enter SHALL keep splitting the block and Space SHALL keep typing; neither key SHALL be taken by
the shell.

#### Scenario: Enter activates a focused shell control

- **WHEN** the favourite star has focus and the user presses Enter
- **THEN** the page is starred, exactly as a click does

#### Scenario: Space activates a focused shell control

- **WHEN** a shell control has focus and the user presses Space
- **THEN** it opens the destination it names

### Requirement: Tab keeps indenting inside a block editor

Tab and Shift+Tab inside a block editor SHALL keep indenting and outdenting the block. The window's Tab
traversal SHALL reach the shell controls only when focus is outside every block editor: after Ctrl+K puts
focus in the search field, in the sidebar, in the page header, or in a dialog. Backtab SHALL keep
outdenting.

#### Scenario: Tab in a block indents

- **WHEN** the caret is in a block editor and the user presses Tab, then Shift+Tab
- **THEN** the block indents and then outdents, and the caret stays in the editor

#### Scenario: The shell is reached from search

- **WHEN** Ctrl+K focuses the search field and the user presses Tab
- **THEN** focus moves through the shell controls in their visual order, and the star is reachable
