# Spec Delta

## MODIFIED Requirements

### Requirement: A board page is renamed and deleted like a named page

A board SHALL be a named page. Its header on the canvas SHALL offer rename and delete as a page's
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

#### Scenario: Cards are not page links

- **WHEN** a board is deleted while another board's document holds a card to a block on a plain page
- **THEN** the deletion is allowed, the other board keeps its card, and the card still reads its block

#### Scenario: Journal day

- **WHEN** the page in view is a journal day
- **THEN** no board action is offered for it
