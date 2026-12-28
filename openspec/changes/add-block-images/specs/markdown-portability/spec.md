# markdown-portability Specification — Delta

## ADDED Requirements

### Requirement: Export writes images in an assets folder

Export SHALL write every referenced image under `assets/<hash>.<ext>`, the extension from its stored
MIME type, and SHALL rewrite each `asset:<hash>` reference to `../assets/<hash>.<ext>` in pages and
journals. Unreferenced images SHALL NOT be exported. A reference whose hash names no stored image SHALL
be written unchanged and counted in the export report.

#### Scenario: Export writes the assets folder

- **WHEN** a graph whose blocks carry two images is exported
- **THEN** `assets/` holds both files, the notes reference `../assets/<hash>.<ext>`, and Logseq 0.x
  resolves them

#### Scenario: Export with a dangling reference

- **WHEN** a block references a hash that is not stored and the graph is exported
- **THEN** the reference is written unchanged, no file is invented for it, and the report counts it

### Requirement: Import reads images from an assets folder

Import SHALL read `../assets/<file>` references (and the `./assets/` and `assets/` spellings), store
the file's bytes through the same validation as a paste, and rewrite the reference to `asset:<hash>`. A
referenced file that is missing or refused SHALL keep its original text, SHALL be counted in the import
report, and SHALL NOT fail the folder.

#### Scenario: Round trip restores the same images

- **WHEN** an exported folder is imported into an empty graph
- **THEN** the blocks reference the same hashes and draw the same images

#### Scenario: A Logseq folder with assets imports

- **WHEN** a Logseq 0.x folder references `../assets/screenshot.png` and the file exists
- **THEN** the image is stored, the reference becomes `asset:<hash>`, and the alt text survives

#### Scenario: A missing asset file is reported, not fatal

- **WHEN** a note references `../assets/gone.png` and no such file exists
- **THEN** the folder imports, the reference text is kept, and the report counts the missing image

## MODIFIED Requirements

### Requirement: Import and export report what moved

The app SHALL report how many pages, days, blocks, and images an import or export moved, and how many
referenced images were missing or refused. An error SHALL name the file or folder that caused it.

#### Scenario: Success note

- **WHEN** an import or export succeeds
- **THEN** the settings page shows the counts, images included

#### Scenario: Failure note

- **WHEN** an import or export fails
- **THEN** the note names the failing file or folder and the app's notes stay open

#### Scenario: Missing images are in the counts

- **WHEN** an import moves three images and one referenced file is missing
- **THEN** the success note reports three images moved and one missing
