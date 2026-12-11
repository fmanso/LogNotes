# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

### Requirement: Help entries are grouped by context

The shortcuts help SHALL group its entries as Global, Editor, Search, and Menus. Global SHALL list
`Ctrl+K`, `Ctrl+B`, `Ctrl+Z`, `Ctrl+Shift+Z`, `Alt+Left`, and `Alt+Right`. Editor SHALL list Enter splitting a block,
Shift+Enter as a newline inside the block, `Ctrl+Enter` for the marker, `Ctrl+Shift+S` to schedule,
`Ctrl+Shift+R` to toggle remote, `Ctrl+.` to fold or unfold the current block, Tab and Shift+Tab
to indent and outdent, Backspace in an empty block deleting it, and Up/Down at a block edge
crossing blocks. Search SHALL list `Ctrl+Enter` in the field opening all results. Menus SHALL list
`/` including its `/fold`, `/delete`, `/indent`, and `/outdent` commands, `[[`, and `#`, with
Up/Down/Enter/Esc.

#### Scenario: Entries are grouped by context

- **WHEN** the shortcuts help opens
- **THEN** Global, Editor, Search, and Menus groups appear with the shortcuts above, and the
  `Ctrl+Shift+S` entry says it schedules the current block
