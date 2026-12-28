# Spec Delta

## ADDED Requirements

### Requirement: An image is Markdown in the block text

A block SHALL carry an image as `![alt text](asset:<sha256>)` in its text, recognised by the scanner
outside code fences and inline code, in order of appearance. The reference SHALL NOT create a page link.
The alt text SHALL be searchable; the hash SHALL NOT. A reference whose hash names no stored image SHALL
render as its alt text with a quiet missing-image note, and SHALL remain editable text. An `http(s)`
image reference SHALL render as its alt text and SHALL NOT be fetched.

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

### Requirement: Paste, drop, and the slash command insert an image

Pasting with an image on the clipboard and no plain-text flavour, dropping an image file on a block, and
the `/Image` slash command with a file picker SHALL each insert the image reference at the caret as one
undo step. Pasting text SHALL behave exactly as before. The alt text SHALL default to the file name
without extension for drop and picker, and to a dated "Pasted image" for paste. One undo SHALL remove the
inserted reference and restore the previous text.

#### Scenario: Paste a screenshot

- **WHEN** the user copies a screenshot and presses `Ctrl+V` in a block editor
- **THEN** the reference is inserted at the caret, the image draws under the block, and one undo removes
  the reference

#### Scenario: Paste text is unchanged

- **WHEN** the clipboard holds plain text and the user presses `Ctrl+V`
- **THEN** the text pastes as before and no image is stored

#### Scenario: Drop a file

- **WHEN** the user drops a PNG file onto a block
- **THEN** the image is stored, its reference is inserted with the file name as alt text, and the image
  draws under the block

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

A block row SHALL draw its images under its text, in order, scaled to the column width and capped at
420 DIP tall, reserving each image's aspect box before it loads. Images SHALL stay visible while the
block is edited. Agenda, reference, and search rows SHALL show the alt text in brackets instead of the
picture. Each drawn image SHALL be one accessible element with role Image named by its alt text, outside
the Tab chain.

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
