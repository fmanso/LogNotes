//! Serving a block's images to the view.
//!
//! The bytes live in the database; the view loads files. Like a drawn diagram, an image is
//! materialised into a content-hashed cache file and handed over as a `file://` URL — with one
//! deliberate difference: the cache sits under the app data directory (`cache/assets/` beside the
//! database), not the OS temp dir, because work screenshots are not derived data to scatter.
//! The cache is still derived: deleting it costs a re-materialisation, and the startup prune
//! removes files whose asset the store swept.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use lognotes_core::Store;
use serde_json::json;

use crate::diagram::file_url;

/// One picture under a block, as the row carries it.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// The asset hash the reference names; with `stored` it tells the renderer and the
    /// click mapping which references omit from the block line.
    pub hash: String,
    /// The name wherever a name is needed: the alt text, or "Image" when there is none.
    pub alt: String,
    /// A `file://` URL for the materialised bytes, empty when the image is not stored.
    pub source: String,
    /// Pixel size from the stored header, so the view can reserve the aspect box before loading.
    pub width: u32,
    pub height: u32,
    /// Whether the picture can draw: bytes in the store AND materialised to `source`.
    /// False draws the missing-image note and keeps the alt in the text line, so a failed
    /// materialise (full disk, read-only data dir) never swallows the word.
    pub stored: bool,
}

/// The materialised cache, remembered by hash so a snapshot after an edit elsewhere in the
/// column rewrites nothing.
#[derive(Default)]
pub struct ImageCache {
    dir: PathBuf,
    materialised: HashSet<String>,
}

impl ImageCache {
    /// Point the cache at the app data directory: `cache/assets/` beside the database.
    pub fn beside_database(&mut self, database: &Path) {
        let parent = database.parent().unwrap_or(Path::new("."));
        self.dir = parent.join("cache").join("assets");
    }

    /// The pictures a block carries, in the order its text names them, materialising what the
    /// cache does not hold yet. A reference to no stored image comes back `stored: false`.
    pub fn for_block(&mut self, store: &Store, block_id: i64) -> Vec<Picture> {
        let Ok(images) = store.block_images(block_id) else {
            return Vec::new();
        };
        images
            .into_iter()
            .map(|image| {
                let source = if image.stored {
                    self.materialise(store, &image.hash, image.mime.as_deref())
                } else {
                    String::new()
                };
                let drawn = image.stored && !source.is_empty();
                Picture {
                    hash: image.hash.clone(),
                    alt: image.name().to_string(),
                    source,
                    width: image.width.unwrap_or(0),
                    height: image.height.unwrap_or(0),
                    stored: drawn,
                }
            })
            .collect()
    }

    fn materialise(&mut self, store: &Store, hash: &str, mime: Option<&str>) -> String {
        if self.dir.as_os_str().is_empty() {
            return String::new();
        }
        let extension = lognotes_core::asset_extension(mime.unwrap_or(""));
        let path = self.dir.join(format!("{hash}.{extension}"));
        if !self.materialised.contains(hash) {
            if !path.exists() {
                let written = store
                    .asset(hash)
                    .ok()
                    .flatten()
                    .and_then(|asset| {
                        fs::create_dir_all(&self.dir).ok()?;
                        fs::write(&path, &asset.bytes).ok()
                    })
                    .is_some();
                if !written {
                    return String::new();
                }
            }
            self.materialised.insert(hash.to_string());
        }
        file_url(&path)
    }

    /// Delete cache files whose asset is gone — the startup half of the orphan sweep. The store
    /// sweeps its rows when it opens; this runs beside that, before the first snapshot, and
    /// never mid-session, so undoing a delete still finds the picture.
    pub fn prune(&mut self, store: &Store) {
        if self.dir.as_os_str().is_empty() {
            return;
        }
        let Ok(hashes) = store.stored_asset_hashes() else {
            return;
        };
        let keep: HashSet<&str> = hashes.iter().map(String::as_str).collect();
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            // Only files this cache wrote: a hash for a name. Anything else is left alone.
            if stem.len() == 64
                && stem.bytes().all(|byte| byte.is_ascii_hexdigit())
                && !keep.contains(stem)
            {
                let _ = fs::remove_file(&path);
                self.materialised.remove(stem);
            }
        }
    }
}

/// The pictures as the row role carries them: one JSON array the delegate parses, the way the
/// sidebar and the board cards already travel.
pub fn pictures_json(pictures: &[Picture]) -> String {
    let items: Vec<_> = pictures
        .iter()
        .map(|picture| {
            json!({
                "hash": picture.hash,
                "alt": picture.alt,
                "source": picture.source,
                "width": picture.width,
                "height": picture.height,
                "stored": picture.stored,
            })
        })
        .collect();
    serde_json::Value::Array(items).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(tail: u8) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&800u32.to_be_bytes());
        bytes.extend_from_slice(&600u32.to_be_bytes());
        bytes.extend_from_slice(&[8, 2, 0, 0, 0, tail]);
        bytes
    }

    fn temp(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("lognotes-images-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a directory");
        path
    }

    #[test]
    fn a_stored_image_materialises_beside_the_database_and_a_missing_one_does_not() {
        let dir = temp("materialise");
        let database = dir.join("lognotes.db");
        let mut store = Store::open_in_memory().expect("a store");
        let page = store.ensure_page("Notes").expect("a page");
        let block = store
            .insert_block(page, None, "the dialog ")
            .expect("a block");
        let hash = store
            .attach_image(block, 11, &png(1), "error dialog")
            .expect("attach");
        store
            .update_content(
                block,
                &format!(
                    "the dialog ![error dialog](asset:{hash}) and ![gone](asset:{})",
                    "0".repeat(64)
                ),
            )
            .expect("content");

        let mut cache = ImageCache::default();
        cache.beside_database(&database);
        let pictures = cache.for_block(&store, block);
        assert_eq!(pictures.len(), 2);
        assert!(pictures[0].stored);
        assert_eq!((pictures[0].width, pictures[0].height), (800, 600));
        assert!(
            pictures[0]
                .source
                .ends_with(&format!("cache/assets/{hash}.png")),
            "the cache lives under the app data directory: {}",
            pictures[0].source
        );
        assert!(
            dir.join("cache")
                .join("assets")
                .join(format!("{hash}.png"))
                .exists(),
            "the bytes were materialised"
        );
        assert!(!pictures[1].stored, "a dangling reference is missing");
        assert!(pictures[1].source.is_empty());
        assert_eq!(pictures[1].alt, "gone");

        let again = cache.for_block(&store, block);
        assert_eq!(again, pictures, "the same block serves the same files");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_materialise_reads_as_not_drawn_so_the_alt_stays_in_the_line() {
        let dir = temp("materialise-fails");
        // A file where the cache directory must be: create_dir_all and the write both fail.
        fs::write(dir.join("cache"), b"not a directory").expect("a blocking file");
        let mut store = Store::open_in_memory().expect("a store");
        let page = store.ensure_page("Notes").expect("a page");
        let block = store
            .insert_block(page, None, "the dialog ")
            .expect("a block");
        store
            .attach_image(block, 11, &png(7), "error dialog")
            .expect("attach");

        let mut cache = ImageCache::default();
        cache.beside_database(&dir.join("lognotes.db"));
        let pictures = cache.for_block(&store, block);
        assert_eq!(pictures.len(), 1);
        assert!(pictures[0].source.is_empty(), "nothing materialised");
        assert!(
            !pictures[0].stored,
            "not drawn: the line keeps [error dialog] instead of losing the word"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    // Covers add-block-images: block-images / Orphaned images are swept on startup / The next launch sweeps
    #[test]
    fn the_prune_removes_cache_files_whose_asset_is_gone_and_keeps_the_rest() {
        let dir = temp("prune");
        let database = dir.join("lognotes.db");
        let mut store = Store::open_in_memory().expect("a store");
        let page = store.ensure_page("Notes").expect("a page");
        let block = store.insert_block(page, None, "").expect("a block");
        let kept = store
            .attach_image(block, 0, &png(2), "kept")
            .expect("attach");

        let mut cache = ImageCache::default();
        cache.beside_database(&database);
        let _ = cache.for_block(&store, block);
        let assets = dir.join("cache").join("assets");
        let swept = assets.join(format!("{}.png", "a".repeat(64)));
        fs::write(&swept, b"orphan").expect("an orphan cache file");
        let foreign = assets.join("not-ours.txt");
        fs::write(&foreign, b"leave me").expect("a foreign file");

        cache.prune(&store);
        assert!(!swept.exists(), "the swept asset's cache file is gone");
        assert!(
            assets.join(format!("{kept}.png")).exists(),
            "a referenced image still draws"
        );
        assert!(
            foreign.exists(),
            "files the cache did not write are left alone"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
