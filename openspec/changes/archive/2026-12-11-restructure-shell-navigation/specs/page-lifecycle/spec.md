# Spec Delta

## MODIFIED Requirements

### Requirement: Page actions live on the page they change

A named page's header SHALL sit above its content, the same header in the outline view and on the
board canvas, showing the page's name and offering its favourite star and rename and delete. Rename
SHALL ask for the new name and show the result, including leftover mentions. Delete SHALL ask for
confirmation and show why it was refused. A successful rename SHALL keep the page in view under its
new name; a successful delete SHALL return to the journal. A refusal SHALL leave the page open.

#### Scenario: Header actions

- **WHEN** a named page is in view, in either its outline or its board view
- **THEN** rename and delete are available from its header, and a journal day shows neither

#### Scenario: Star from the board header

- **WHEN** a board is open and the user activates the star in its header
- **THEN** the board page is starred and appears under Favourites, as from the outline header

#### Scenario: Successful rename

- **WHEN** a rename succeeds
- **THEN** the header shows the new name and the column stays on the page

#### Scenario: Successful delete

- **WHEN** a delete succeeds
- **THEN** the column returns to the journal

#### Scenario: Refusal keeps the notes open

- **WHEN** a rename or delete is refused
- **THEN** the page stays open and the reason is shown without the error pane

### Requirement: A board page is renamed and deleted like a named page

A board SHALL be a named page. Its header on the canvas SHALL offer rename and delete as the outline
header does. Renaming it SHALL rewrite the `[[links]]` and `#tags` that resolve to it and SHALL keep
its document. Deleting it SHALL remove the page and its document as one undoable action, and SHALL be
refused while another block links to the page.

#### Scenario: Rename a board

- **WHEN** `Auth flow` is renamed to `Login flow`
- **THEN** every explicit reference is rewritten, the canvas stays open under the new name, and one undo
  restores the old name and the references

#### Scenario: Delete a board

- **WHEN** an unlinked board is deleted
- **THEN** the page and its document disappear, and one undo restores both

#### Scenario: Delete a linked board

- **WHEN** a block still contains `[[Auth flow]]` and the user tries to delete the board
- **THEN** the deletion is refused and the message names the remaining references

#### Scenario: Cards on another board

- **WHEN** a board page is deleted while another board has a block card for one of its blocks
- **THEN** the deletion is allowed, the other board keeps its card, and the card shows `Missing block`

#### Scenario: Journal day

- **WHEN** the page in view is a journal day
- **THEN** no board action is offered for it
