# page-lifecycle Specification

## Purpose

Lets a named page be renamed or removed while keeping the links that point at it coherent.

## MODIFIED Requirements

### Requirement: Page actions live on the page they change
A named page's header SHALL sit above its content, the same header in the outline view and on the board canvas, showing the page's name and offering its favourite star and rename and delete. Rename SHALL ask for the new name and show the result, including leftover mentions. Delete SHALL ask for confirmation and show why it was refused. A successful rename SHALL keep the page in view under its new name; a successful delete SHALL return to the journal. A refusal SHALL leave the page open. The star SHALL be named for the page and its action, the page menu SHALL have a written name, and both SHALL be reachable with Tab and activated with Enter or Space when focus is outside a block editor.

#### Scenario: Header actions
- **WHEN** a named page is in view, in either its outline or its board view
- **THEN** rename and delete are available from its header, and a journal day shows neither

#### Scenario: Star from the board header
- **WHEN** a board is open and the user activates the star in its header
- **THEN** the board page is starred and appears under Favourites, as from the outline header

#### Scenario: Header actions from the keyboard
- **WHEN** focus is outside a block editor and the user Tabs to the star or the page menu and presses Enter
- **THEN** the page is starred, or the page menu opens, exactly as a click does

#### Scenario: Successful rename
- **WHEN** a rename succeeds
- **THEN** the header shows the new name and the column stays on the page

#### Scenario: Successful delete
- **WHEN** a delete succeeds
- **THEN** the column returns to the journal

#### Scenario: Refusal keeps the notes open
- **WHEN** a rename or delete is refused
- **THEN** the page stays open and the reason is shown without the error pane
