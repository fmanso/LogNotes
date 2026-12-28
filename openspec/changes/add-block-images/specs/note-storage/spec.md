# note-storage Specification — Delta

## ADDED Requirements

### Requirement: Schema v9 stores image assets in the database

Schema v9 SHALL add an `asset` table keyed by the SHA-256 of the image bytes, holding the MIME type,
pixel width and height, and the bytes, plus a derived `block_asset` table refreshed
on every content write. It SHALL also add a derived `block.search_text` projection —
image references replaced by their alt text — and point the full-text index at it, so a hash is never
searchable. Image bytes SHALL live only in the database: a backup copy SHALL carry them.

#### Scenario: A version 8 database upgrades

- **WHEN** a version 8 database is opened
- **THEN** it reaches version 9 with its pages, blocks, links, boards, and settings intact, and the asset
  tables exist and are empty

#### Scenario: Backup carries the images

- **WHEN** a graph with images is backed up and the backup is restored
- **THEN** every block draws its images from the restored file alone

#### Scenario: The derived table follows the text

- **WHEN** a block's reference is edited to name a different stored image
- **THEN** `block_asset` names the new image for that block and no longer names the old one
