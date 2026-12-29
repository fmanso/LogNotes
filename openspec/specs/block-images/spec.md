# block-images Specification

## Purpose

A block carries images as Markdown in its text, with the bytes stored in the database, so a screenshot
pasted into a note stays in the one local file: drawn under the block, searchable by its alt text, and
carried by backups and the Markdown export.

## Requirements

### Requirement: An image is Markdown in the block text
A block SHALL carry an image as `![alt text](asset:<sha256>)` in its text, recognised outside code
fences and inline code, in order. It SHALL NOT create a page link. The alt text SHALL be searchable;
the hash SHALL NOT. A reference to no stored image SHALL render as its alt text with a quiet
missing-image note and stay editable. An `http(s)` image SHALL render as its alt text, never fetched.
Inserted alt text SHALL replace `[`, `]`, and newlines with spaces; empty alt SHALL read "Image".

#### Scenario: Two images in one block

- **WHEN** a block's text carries two `asset:` references with words between them
- **THEN** the block draws both images under its text, in order, and the words render as Markdown

#### Scenario: Reference inside code

- **WHEN** an `asset:` reference appears inside a fenced code block or inline code
- **THEN** it is code text, no image is drawn, and no asset is referenced

#### Scenario: Missing image

- **WHEN** a block references a hash that is not stored
- **THEN** the alt text shows with a missing-image note, and the block edits and saves normally

#### Scenario: Remote image stays text

- **WHEN** a block carries `![diagram](https://example.com/x.png)`
- **THEN** the alt text shows, nothing is fetched, and the text is unchanged

#### Scenario: The hash is not searchable, the alt text is

- **WHEN** the user searches for a word from an image's alt text, and then for the image's hash
- **THEN** the block is found by the alt word and not by the hash

#### Scenario: Empty alt text

- **WHEN** a block carries `![](asset:<hash>)` typed by hand
- **THEN** the image draws and its accessible name is "Image"

### Requirement: Paste, drop, and the slash command insert an image
Pasting an image-only clipboard, dropping image files on a block, and the `/Image` slash command with
a file picker SHALL each insert the reference as one undo step: paste and slash at the caret, a drop
appended to the target block's text. A clipboard with image and plain text SHALL paste the text, as
before. Alt text SHALL default to the file name for drop and picker, a dated "Pasted image" for paste.

#### Scenario: Paste a screenshot

- **WHEN** the user copies a screenshot and presses `Ctrl+V` in a block editor
- **THEN** the reference is inserted at the caret, the image draws under the block, and one undo removes
  the reference

#### Scenario: Paste text is unchanged

- **WHEN** the clipboard holds plain text and the user presses `Ctrl+V`
- **THEN** the text pastes as before and no image is stored

#### Scenario: Image and text on the clipboard paste the text

- **WHEN** the user copies an image from a browser, so the clipboard carries an image and plain text,
  and presses `Ctrl+V` in a block editor
- **THEN** the text pastes as before and no image is stored; the image route is for an image-only
  clipboard, as a screenshot tool leaves

#### Scenario: Drop a file on a block at rest

- **WHEN** the user drops a PNG file onto a block that is not being edited
- **THEN** the image is stored, its reference is appended to the end of that block's text with the file
  name as alt text, the image draws under the block, and one undo removes the reference

#### Scenario: Drop several files, one of them not an image

- **WHEN** the user drops two PNG files and a text file onto a block
- **THEN** both images are appended in drop order as one undo step, the text file is refused with a
  quiet message naming it, and nothing else changes

#### Scenario: Drop where no block is

- **WHEN** the user drops an image file on a day heading or on empty space in the column
- **THEN** nothing is stored, no block is created, and the notes are unchanged

#### Scenario: Slash command

- **WHEN** the user types `/Image` and picks a JPEG file
- **THEN** the slash token is replaced by the reference in the same undo step

### Requirement: Only bounded raster images are stored
The core SHALL accept PNG, JPEG, WebP, and GIF by magic bytes, never by extension, and SHALL refuse
anything else, any image over 20 MiB, and any image over 50 megapixels, with a named error and no change
to the block or the store. SVG SHALL be refused. Storing bytes already present SHALL reuse the existing
asset.

#### Scenario: A renamed file is refused

- **WHEN** a text file renamed to `.png` is dropped on a block
- **THEN** it is refused with a quiet message and the block is unchanged

#### Scenario: An oversized image is refused

- **WHEN** a 25 MiB PNG is pasted or dropped
- **THEN** it is refused, nothing is stored, and the block is unchanged

#### Scenario: The same screenshot twice

- **WHEN** the same image is pasted into two blocks
- **THEN** one asset row exists and both blocks draw it

### Requirement: Images draw under the block, words elsewhere
A block row SHALL draw its images under its text, in order, capped at column width and 420 DIP
tall, reserving its aspect box. The reference SHALL NOT appear in the text line at
rest — the drawn image represents it — and click-to-caret SHALL account for the hidden reference.
Images SHALL stay visible while editing. Agenda, reference, and search rows and board cards SHALL show
the alt text in brackets. Each image SHALL be one accessible element with the Graphic accessible role
(Qt QML has no Image role), named by its alt.

#### Scenario: A wide screenshot

- **WHEN** a block carries a 2560×1440 screenshot
- **THEN** it draws at the column width with its aspect kept, no taller than 420 DIP, and the column does
  not jump as it loads

#### Scenario: Editing beside the image

- **WHEN** the user clicks into a block that carries an image
- **THEN** the raw Markdown including the reference is editable and the image stays drawn below

#### Scenario: A scheduled task with a screenshot

- **WHEN** an open scheduled task carries an image and appears in today's agenda
- **THEN** the agenda row shows the alt text in brackets and no picture

#### Scenario: The text line hides the reference

- **WHEN** a block at rest reads `the error dialog ![dialog](asset:<hash>) from Tuesday`
- **THEN** its text line reads "the error dialog from Tuesday" with the image drawn below, and clicking
  "Tuesday" puts the caret on that word in the raw text

#### Scenario: A block that is only an image

- **WHEN** a block's text is a single image reference
- **THEN** its text line is empty, the image draws below, and clicking the row still opens the editor on
  the reference

#### Scenario: A board card carrying an image

- **WHEN** a block with an image is placed as a card on a board
- **THEN** the card shows the alt text in brackets where the reference sits and no picture

### Requirement: Orphaned images are swept on startup
An asset no block references SHALL be deleted on startup, before the first snapshot, together with its
cache file. No asset SHALL be deleted during a session, so undoing any delete restores the block with its
images intact.

#### Scenario: Delete and undo in one session

- **WHEN** the user deletes a block carrying an image and undoes the delete
- **THEN** the block returns with its image drawn

#### Scenario: The next launch sweeps

- **WHEN** a block carrying the only reference to an image is deleted and the app restarts
- **THEN** the asset row and its cache file are gone and every referenced image still draws
