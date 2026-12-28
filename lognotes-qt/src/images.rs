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
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use lognotes_core::Store;
use serde_json::json;

use crate::diagram::file_url;

/// Default cap on the derived materialisation cache (~200 MB).
pub const CACHE_CAP_BYTES: u64 = 200 * 1024 * 1024;

/// The materialisation cache directory beside the database: `cache/assets/`.
pub fn cache_dir(database: &Path) -> PathBuf {
    let parent = database.parent().unwrap_or(Path::new("."));
    parent.join("cache").join("assets")
}

/// Total bytes of the materialisation cache on disk, or `None` when the folder exists but cannot
/// be read. A missing cache folder is simply empty.
pub fn cache_bytes(database: &Path) -> Option<u64> {
    cache_dir_bytes(&cache_dir(database))
}

fn cache_dir_bytes(dir: &Path) -> Option<u64> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(0),
        Err(_) => return None,
    };
    let mut total = 0u64;
    for entry in entries {
        let entry = entry.ok()?;
        if entry.file_type().ok()?.is_file() {
            total = total.checked_add(entry.metadata().ok()?.len())?;
        }
    }
    Some(total)
}

/// Whether a file stem is one of the names this cache writes: a 64-character asset hash.
fn is_cache_name(stem: &str) -> bool {
    stem.len() == 64 && stem.bytes().all(|byte| byte.is_ascii_hexdigit())
}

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
pub struct ImageCache {
    dir: PathBuf,
    materialised: HashSet<String>,
    /// Hashes referenced by the visible preview or a pending snapshot payload; the size pass keeps
    /// them so an unlinked file never vanishes under a reader.
    in_use: HashSet<String>,
    /// Whether materialising wrote a new file since the last size pass.
    grew: bool,
    cap: u64,
}

impl Default for ImageCache {
    fn default() -> Self {
        Self {
            dir: PathBuf::new(),
            materialised: HashSet::new(),
            in_use: HashSet::new(),
            grew: false,
            cap: CACHE_CAP_BYTES,
        }
    }
}

impl ImageCache {
    /// Point the cache at the app data directory: `cache/assets/` beside the database.
    pub fn beside_database(&mut self, database: &Path) {
        self.dir = cache_dir(database);
    }

    /// Mark the hashes a visible preview or pending payload references. The size pass never removes
    /// these files.
    pub fn set_in_use(&mut self, hashes: impl IntoIterator<Item = String>) {
        self.in_use = hashes.into_iter().collect();
    }

    /// Finish assembling a snapshot: remember the hashes its rows reference and, if materialising
    /// wrote a new file, re-apply the size cap immediately. The previous view's hashes stay
    /// protected for this pass too, so a file the window is still drawing is never unlinked before
    /// the new rows replace it; if that leaves the cache over the cap, the next snapshot retries
    /// with only the new view's references kept.
    pub fn finish_snapshot(&mut self, store: &Store, hashes: impl IntoIterator<Item = String>) {
        let next: HashSet<String> = hashes.into_iter().collect();
        if self.grew {
            let keep: HashSet<String> = self.in_use.union(&next).cloned().collect();
            let fits = self.prune_with_cap(store, self.cap, &keep);
            self.grew = !fits;
        }
        self.set_in_use(next);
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
                self.grew = true;
            }
            self.materialised.insert(hash.to_string());
        }
        file_url(&path)
    }

    /// Delete cache files whose asset is gone, then apply the size cap oldest-modified first.
    ///
    /// The orphan sweep is the startup half: the store sweeps its rows when it opens, this runs
    /// beside that before the first snapshot and never mid-session, so undoing a delete still finds
    /// the picture. The size pass removes only files whose asset is still stored and that no visible
    /// preview or pending payload references, so every removed file regenerates on demand. Removal
    /// is best effort; a file the OS refuses to delete is left for the next pass.
    pub fn prune(&mut self, store: &Store) {
        let keep = self.in_use.clone();
        let fits = self.prune_with_cap(store, self.cap, &keep);
        self.grew = !fits;
    }

    /// Sweep orphaned cache files and apply the size cap. Returns whether the cache now fits
    /// (also true when the folder or store could not be read and nothing can be done).
    fn prune_with_cap(&mut self, store: &Store, cap: u64, keep: &HashSet<String>) -> bool {
        if self.dir.as_os_str().is_empty() {
            return true;
        }
        let Ok(hashes) = store.stored_asset_hashes() else {
            return true;
        };
        let stored: HashSet<&str> = hashes.iter().map(String::as_str).collect();
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return true;
        };
        let mut total = 0u64;
        let mut candidates: Vec<(std::time::SystemTime, PathBuf, String, u64)> = Vec::new();
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_file() {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let len = meta.len();
            let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                total = total.saturating_add(len);
                continue;
            };
            // Only files this cache wrote: a hash for a name. Anything else is left alone but still
            // occupies the folder the cap measures.
            if !is_cache_name(stem) {
                total = total.saturating_add(len);
                continue;
            }
            if !stored.contains(stem) {
                // The asset is gone from the store: sweep it regardless of references or the cap.
                if fs::remove_file(&path).is_ok() || !path.exists() {
                    self.materialised.remove(stem);
                } else {
                    total = total.saturating_add(len);
                }
                continue;
            }
            total = total.saturating_add(len);
            if keep.contains(stem) {
                continue;
            }
            let hash = stem.to_string();
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            candidates.push((modified, path, hash, len));
        }
        candidates.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
        for (_, path, hash, len) in candidates {
            if total <= cap {
                break;
            }
            if fs::remove_file(&path).is_ok() || !path.exists() {
                total = total.saturating_sub(len);
                self.materialised.remove(&hash);
            }
        }
        total <= cap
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
    // Scenario: note-storage / The materialisation cache is bounded / A file whose asset is gone is swept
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

    fn set_modified(path: &Path, seconds: u64) {
        let file = fs::File::options()
            .write(true)
            .open(path)
            .expect("open the cache file");
        file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(seconds))
            .expect("set the cache file's mtime");
    }

    fn seed_images(dir: &Path, count: u8) -> (Store, ImageCache, Vec<(String, PathBuf)>) {
        let database = dir.join("lognotes.db");
        let mut store = Store::open_in_memory().expect("a store");
        let page = store.ensure_page("Notes").expect("a page");
        let mut cache = ImageCache::default();
        cache.beside_database(&database);
        let mut files = Vec::new();
        for tail in 1..=count {
            let block = store.insert_block(page, None, "").expect("a block");
            let hash = store
                .attach_image(block, 0, &png(tail), "shot")
                .expect("attach");
            let pictures = cache.for_block(&store, block);
            assert_eq!(pictures.len(), 1);
            let path = dir.join("cache").join("assets").join(format!("{hash}.png"));
            assert!(path.exists(), "materialised");
            files.push((hash, path));
        }
        (store, cache, files)
    }

    // Scenario: note-storage / The materialisation cache is bounded / Cache above the cap is pruned oldest first
    #[test]
    fn the_size_prune_removes_oldest_cache_files_until_under_the_cap() {
        let dir = temp("cap-oldest");
        let (store, mut cache, files) = seed_images(&dir, 3);
        for (index, (_, path)) in files.iter().enumerate() {
            set_modified(path, 100 + index as u64);
        }
        let each = fs::metadata(&files[0].1).expect("metadata").len();

        cache.cap = each * 2;
        cache.prune(&store);

        assert!(!files[0].1.exists(), "the oldest file went first");
        assert!(files[1].1.exists());
        assert!(files[2].1.exists());
        assert_eq!(
            cache_bytes(&dir.join("lognotes.db")),
            Some(each * 2),
            "the remaining cache fits under the cap"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / The materialisation cache is bounded / Cache under the cap is left alone
    #[test]
    fn the_size_prune_leaves_a_cache_at_or_under_the_cap_alone() {
        let dir = temp("cap-under");
        let (store, mut cache, files) = seed_images(&dir, 3);
        let each = fs::metadata(&files[0].1).expect("metadata").len();

        cache.cap = each * 3;
        cache.prune(&store);

        assert!(files.iter().all(|(_, path)| path.exists()));
        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / The materialisation cache is bounded / A file in use is never pruned
    #[test]
    fn an_in_use_cache_file_is_never_pruned_by_the_cap() {
        let dir = temp("cap-in-use");
        let (store, mut cache, files) = seed_images(&dir, 3);
        for (index, (_, path)) in files.iter().enumerate() {
            set_modified(path, 100 + index as u64);
        }
        let each = fs::metadata(&files[0].1).expect("metadata").len();

        cache.cap = each * 2;
        cache.set_in_use([files[0].0.clone()]);
        cache.prune(&store);

        assert!(
            files[0].1.exists(),
            "the oldest file stays while a preview or pending payload references it"
        );
        assert!(
            !files[1].1.exists(),
            "the next oldest file is removed instead"
        );
        assert!(files[2].1.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / The materialisation cache is bounded / Cache above the cap is pruned oldest first
    #[test]
    fn the_cap_is_reapplied_after_materialising_a_new_file() {
        let dir = temp("cap-materialise");
        let (mut store, mut cache, mut files) = seed_images(&dir, 2);
        for (index, (_, path)) in files.iter().enumerate() {
            set_modified(path, 100 + index as u64);
        }
        let each = fs::metadata(&files[0].1).expect("metadata").len();
        cache.cap = each * 2;

        let page = store.ensure_page("More").expect("a page");
        let block = store.insert_block(page, None, "").expect("a block");
        let hash = store
            .attach_image(block, 0, &png(9), "new")
            .expect("attach");
        let pictures = cache.for_block(&store, block);
        assert_eq!(pictures.len(), 1);
        let path = dir.join("cache").join("assets").join(format!("{hash}.png"));
        set_modified(&path, 102);
        let visible = vec![hash.clone()];
        files.push((hash, path));

        cache.finish_snapshot(&store, visible);

        assert!(
            !files[0].1.exists(),
            "materialising a new file took the cache past the cap and re-applied it"
        );
        assert!(files[1].1.exists());
        assert!(files[2].1.exists(), "the new file and next oldest stay");
        assert_eq!(cache_bytes(&dir.join("lognotes.db")), Some(each * 2));
        let _ = fs::remove_dir_all(&dir);
    }
}
