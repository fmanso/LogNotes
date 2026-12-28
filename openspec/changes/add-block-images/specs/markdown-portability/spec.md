# Spec Delta

## ADDED Requirements

### Requirement: Images travel in an assets folder

Export SHALL write every referenced image under `assets/<hash>.<ext>`, the extension from its stored
MIME type, and SHALL rewrite each `asset:<hash>` reference to `../assets/<hash>.<ext>` in pages and
journals. Unreferenced images SHALL NOT be exported. Import SHALL read `../assets/<file>` references
(and the `./assets/` and `assets/` spellings), store the file's bytes through the same validation as a
paste, and rewrite the reference to `asset:<hash>`. A referenced file that is missing or refused SHALL
keep its original text, SHALL be counted in the import report, and SHALL NOT fail the folder.

#### Scenario: Export writes the assets folder

- **WHEN** a graph whose blocks carry two images is exported
- **THEN** `assets/` holds both files, the notes reference `../assets/<hash>.<ext>`, and Logseq 0.x
  resolves them

#### Scenario: Round trip restores the same images

- **WHEN** an exported folder is imported into an empty graph
- **THEN** the blocks reference the same hashes and draw the same images

#### Scenario: A Logseq folder with assets imports

- **WHEN** a Logseq 0.x folder references `../assets/screenshot.png` and the file exists
- **THEN** the image is stored, the reference becomes `asset:<hash>`, and the alt text survives

#### Scenario: A missing asset file is reported, not fatal

- **WHEN** a note references `../assets/gone.png` and no such file exists
- **THEN** the folder imports, the reference text is kept, and the report counts the missing image
