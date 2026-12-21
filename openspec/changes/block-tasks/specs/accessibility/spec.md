# Spec Delta

## MODIFIED Requirements

### Requirement: Custom controls announce a name and a role

Every custom interactive control SHALL expose an accessible name and role. A control drawn as a glyph SHALL
carry a written name rather than the glyph. A control whose meaning changes SHALL carry the name for its
current state and action. A disabled control SHALL be reported disabled, and a stateful control SHALL report
its state.

#### Scenario: Block controls

- **WHEN** a block with children is shown, folded or unfolded, and a block is a task
- **THEN** the fold control is a Button named `Fold block` or `Unfold block`, and the task's box on a block
  row or an agenda row is a CheckBox named `Task: <block text>` whose checked state is done; a plain block
  offers no control in its gutter

#### Scenario: Page and shell controls

- **WHEN** a named page is in view
- **THEN** the star is a Button named `Star <page>` or `Unstar <page>`, the page menu and, on a board,
  Block + are Buttons, the sidebar toggle reads `Show sidebar` or `Hide sidebar`, and the Windows controls
  read `Minimize`, `Maximize`, `Restore` and `Close`

#### Scenario: Collections, fields and dialogs

- **WHEN** the sidebar, the search field, the date picker, the dump sheet and Settings are on screen
- **THEN** each Favourites and Recent row names its page, the search field names what it searches, each date
  cell is named with the formatted date the Picked label uses, each dump row names its block and its
  selection icon reports whether it is checked, and each Settings action button carries its text

#### Scenario: A disabled history control is not an action

- **WHEN** the forward stack is empty
- **THEN** Forward is reported disabled, and Back, which has an entry, is reported enabled and actionable

#### Scenario: Glyphs carry written names

- **WHEN** the window shows the sidebar toggle, the theme toggle, the page menu and the window controls
- **THEN** each announces a written name, not its glyph

#### Scenario: A board row says it is a board

- **WHEN** a board and a plain page are shown in the sidebar
- **THEN** the board row's accessible name ends with ", board" and the page row's does not, while the `▦`
  mark is decoration and is ignored by assistive technology

#### Scenario: Date cells report the picked day

- **WHEN** the date picker opens with a day picked
- **THEN** that cell reports itself selected, and today's cell is described as today

### Requirement: Every custom target is at least 24 DIP

Every custom clickable control and every interactive row SHALL have a hit target at least 24 DIP wide and
24 DIP high. Growing a target SHALL NOT move the drawn glyph or the text, and SHALL NOT take the press that
belongs to a neighbour.

#### Scenario: The task box

- **WHEN** a task's box is on screen near the start of its text
- **THEN** its target is at least 24 DIP in both directions, and a press on the text still starts editing

#### Scenario: The marker box

- **WHEN** a block's marker box is on screen near the start of its text
- **THEN** its target is at least 24 DIP in both directions, and a press on the text still starts editing

#### Scenario: The dump selection icon

- **WHEN** the dump sheet shows a row
- **THEN** its selection icon has a target of at least 24 DIP in both directions

#### Scenario: The other targets

- **WHEN** the pointer meets the fold control, the star, the header buttons, a sidebar row, a settings row or
  a date cell
- **THEN** each target is at least 24 DIP in both directions
