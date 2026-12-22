# Spec Delta

## MODIFIED Requirements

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
