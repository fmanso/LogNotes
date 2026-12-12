# link-authoring Specification

## Purpose

Writes `[[page]]` links and `#tag` tags with completion over the pages that already exist, so making a link stops being a spelling test.

## Requirements

### Requirement: Typing `[[` opens page completion
When the caret follows an unclosed `[[` outside code, the app SHALL offer the page names whose name matches the text after the brackets, with exact and prefix matches first.

#### Scenario: Start a link
- **WHEN** the user types `[[` in a block
- **THEN** a list of matching pages appears beside the caret

#### Scenario: Filter as you type
- **WHEN** the user continues with `[[my pro`
- **THEN** the list narrows to names containing that text, prefix matches first

#### Scenario: Written days are offered
- **WHEN** a journal day has been written
- **THEN** its date is part of the names the completion searches

#### Scenario: No match offers a create row
- **WHEN** the user types `[[Brand New Page` and no page matches
- **THEN** a selectable row reads `Create page “Brand New Page”`, Enter inserts `[[Brand New Page]]`, and a
  matching name suppresses the row

#### Scenario: Inside code
- **WHEN** `[[` is typed inside inline code or a fenced block
- **THEN** no completion appears

### Requirement: Typing `#` opens tag completion
When the caret follows an unterminated `#tag` token outside code, the app SHALL offer the names matching the text after the `#` that can be written as one `#tag` token — a single token with no whitespace, `#`, or brackets — with exact and prefix matches first. A page whose name cannot be written that way SHALL NOT be offered under `#`. A written journal day SHALL be offered when its date can be written as a tag, as it can.

#### Scenario: Start a tag
- **WHEN** the user types `#` in a block
- **THEN** a list of matching single-token pages appears beside the caret

#### Scenario: Filter as you type
- **WHEN** the user continues with `#Zep` after `#Ze`
- **THEN** the list narrows to names containing that text, prefix matches first

#### Scenario: Only single-token names
- **WHEN** a page name contains spaces and the user types `#` with a matching query
- **THEN** that page is not in the tag list

#### Scenario: Written day as a tag
- **WHEN** a journal day has been written and the user types `#` with its date
- **THEN** the date is part of the names the tag completion searches

#### Scenario: Inside code
- **WHEN** `#` is typed inside inline code or a fenced block
- **THEN** no completion appears

### Requirement: Committing inserts a complete link
Enter or a click SHALL replace the typed `[[` and query with `[[Name]]`, place the caret after the closing brackets, and leave the stored text to the normal debounced save. With no matching page, a non-empty query SHALL still close as `[[query]]`, which creates the page on save. Esc SHALL leave the typed text unchanged.

#### Scenario: Choose a page
- **WHEN** the user picks `My Project` from the list
- **THEN** the block contains `[[My Project]]` with the caret after it

#### Scenario: A new name
- **WHEN** the query matches no page and the user presses Enter
- **THEN** the block contains `[[query]]` and saving creates that page

#### Scenario: Esc
- **WHEN** the user presses Esc
- **THEN** the menu closes and the text stays exactly as typed

#### Scenario: Empty query
- **WHEN** the list is open with an empty query and Enter is pressed
- **THEN** the menu closes without inserting brackets or text

### Requirement: Committing a tag inserts `#Name`
Enter or a click SHALL replace the typed `#` and query with `#Name` — no closing brackets — place the caret right after it, and leave the stored text to the normal debounced save. With no matching page, a non-empty query SHALL still close as `#query`, which creates the page on save. Esc SHALL leave the typed text unchanged, and an empty query SHALL close inserting nothing.

#### Scenario: Choose a tag
- **WHEN** the user picks a page from the tag list
- **THEN** the block contains `#Name` with the caret after it and no brackets

#### Scenario: A new tag
- **WHEN** the query matches no page and the user presses Enter
- **THEN** the block contains `#query` and saving creates that page

#### Scenario: Esc
- **WHEN** the user presses Esc with the tag menu open
- **THEN** the menu closes and the text stays exactly as typed

#### Scenario: Empty query
- **WHEN** the tag list is open with an empty query and Enter is pressed
- **THEN** the menu closes without inserting anything

### Requirement: Completion is keyboard and mouse driven
Up and Down SHALL move the highlighted page, Enter SHALL commit it, Esc SHALL dismiss the menu, and a click SHALL commit the clicked page. The menu SHALL NOT take focus from the editor, so typing keeps working. This applies to both the `[[` and the `#` menu.

#### Scenario: Keyboard
- **WHEN** the menu is open and the user presses Down then Enter
- **THEN** the second page is inserted

#### Scenario: Mouse
- **WHEN** the user clicks a page in the menu
- **THEN** that page is inserted and the caret returns to the block

### Requirement: Completion ranking and limit live in core
The candidate names SHALL be selected by a named query in core, not by a filter in QML; the view SHALL only paint what it returns. Order: exact case-insensitive, prefix, substring; inside a level, most recently opened first (the sidebar Recent visit counter, never-opened last, ties by name). An empty query leads with recency. The query returns at most eight names plus the total; leftovers get a non-selectable `+N more` row, with Up/Down/Enter on the names shown.

#### Scenario: Levels before recency
- **WHEN** the query has an exact, a prefix, and a substring match, and the substring match was opened most recently
- **THEN** the exact match still leads and the substring match trails, with recency ordering only inside the prefix level

#### Scenario: Recency inside a level
- **WHEN** two prefix matches compete and the alphabetically later one was opened more recently
- **THEN** the more recently opened name comes first

#### Scenario: More than the limit
- **WHEN** more names match than the limit returns
- **THEN** the menu shows the first eight, a `+N more` row counts the rest, and Up/Down/Enter still pick among the eight shown

#### Scenario: An empty query leads with recency
- **WHEN** the completion opens with no query
- **THEN** the most recently opened names come first, then the never-opened ones by name

### Requirement: A link to a board opens its canvas
A `[[link]]` that names a board SHALL open the board's canvas and SHALL NOT add a block to it. A board page
holds no blocks.

#### Scenario: A link to a board
- **WHEN** the user follows a `[[link]]` that names a board
- **THEN** the board's canvas opens and the board has no blocks

### Requirement: Completion follows the current graph
The names offered SHALL come from the same snapshot as the blocks, so a page created, renamed, or deleted since the last edit is reflected without reopening the app.

#### Scenario: New page appears
- **WHEN** a page is created by typing a link and a later block starts `[[`
- **THEN** the new page is in the completion list
