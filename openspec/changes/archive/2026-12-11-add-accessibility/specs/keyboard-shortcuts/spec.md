# keyboard-shortcuts Specification

## Purpose
Makes the window's keyboard shortcuts discoverable and safe to use outside a block editor: a themed
help dialog lists them by context, and a shortcut that acts on a block only ever acts on a block
that is actually current.

## ADDED Requirements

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

## MODIFIED Requirements

### Requirement: Help entries are grouped by context

The shortcuts help SHALL group its entries as Global, Editor, Search, and Menus. Global SHALL list
`Ctrl+K`, `Ctrl+B`, `Ctrl+Z`, `Ctrl+Shift+Z`, `Alt+Left`, and `Alt+Right`, and SHALL name the focus route:
Tab and Shift+Tab move between the window's controls when focus is outside a block, and Enter and Space
activate the focused control. Editor SHALL list Enter splitting a block,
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

#### Scenario: The focus route is documented

- **WHEN** the shortcuts help opens
- **THEN** Global names Tab and Shift+Tab as the route between controls outside a block and Enter and
  Space as the way to activate one
