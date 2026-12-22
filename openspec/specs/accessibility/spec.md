# accessibility Specification

## Purpose
Lets a person who does not use a mouse find and operate every custom control, and lets a reader choose the
size of the note text. The shell speaks its names and roles to an assistive technology, the keyboard reaches
the same actions as the pointer, and a focused control says so visually in either theme.

## Requirements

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

### Requirement: The shell controls are in the Tab chain

The star, the page menu, Block + on a board, the top-bar sidebar toggle, and the pinned sidebar controls
SHALL join the Tab chain in their visual order and activate with Enter and Space through the same action as
a click, flushing pending editor text when the action navigates.

#### Scenario: Star from the keyboard

- **WHEN** focus is outside a block editor, the user presses Tab until the star has focus and presses Enter
- **THEN** the page is starred and appears under Favourites, and Space with the star focused unstars it

#### Scenario: Page menu from the keyboard

- **WHEN** the page menu button has focus and the user presses Enter
- **THEN** the menu opens, and Escape closes it without renaming or deleting, with focus back on its button

#### Scenario: Block + from the keyboard

- **WHEN** a board is open and its Block + button has focus, and the user presses Enter
- **THEN** the block picker opens

#### Scenario: Tab still indents in a block

- **WHEN** focus is in a block editor and the user presses Tab or Shift+Tab
- **THEN** the block indents or outdents and focus does not leave the editor; the shell is reached from
  outside a block editor

### Requirement: The focused control has a visible ring

A control with keyboard focus SHALL paint a ring in the theme's accent colour, different from hover, in the
light and the dark theme.

#### Scenario: A visible focus ring

- **WHEN** a shell control has focus in the light theme or the dark theme
- **THEN** its ring is drawn in that theme's accent colour

### Requirement: Note text scales

Settings SHALL offer a note text size beside the font family: a visible value with a smaller and a larger
control, in whole pixels from 12 to 24, defaulting to 16. It SHALL persist like the font family, be read at
startup, and apply at once to the editor, rendered notes, agenda, references and block results without a
restart; the font dialog's sample SHALL follow it. Chrome and headings SHALL NOT scale.

#### Scenario: Raise and lower the size

- **WHEN** the user raises the note size in Settings and then lowers it
- **THEN** the editor and the rendered block show the larger size without a restart and return to the
  previous size

#### Scenario: The range ends

- **WHEN** the note size is 12 or 24
- **THEN** the control that would leave the range is disabled at that end

#### Scenario: The size is remembered

- **WHEN** the size is changed and the app is opened again
- **THEN** the notes are drawn at the stored size

#### Scenario: A larger size keeps the notes readable

- **WHEN** the note size is 24 on a page with deep children
- **THEN** the editor and rendered text wrap at the larger size and the column still scrolls

#### Scenario: The font sample follows the size

- **WHEN** the font dialog opens with the note size set
- **THEN** its sample is drawn at that size

### Requirement: Every custom target is at least 24 DIP

Every custom clickable control and every interactive row SHALL have a hit target at least 24 DIP wide and
24 DIP high. Growing a target SHALL NOT move the drawn glyph or the text, and SHALL NOT take the press that
belongs to a neighbour.

#### Scenario: The task box

- **WHEN** a task's box is on screen near the start of its text
- **THEN** its target is at least 24 DIP in both directions, and a press on the text still starts editing

#### Scenario: The dump selection icon

- **WHEN** the dump sheet shows a row
- **THEN** its selection icon has a target of at least 24 DIP in both directions

#### Scenario: The other targets

- **WHEN** the pointer meets the fold control, the star, the header buttons, a sidebar row, a settings row or
  a date cell
- **THEN** each target is at least 24 DIP in both directions
