//! Images in blocks: attach, search, undo, sweep, backup, and the Markdown folder.

use std::path::PathBuf;

use lognotes_core::{Error, ImportMode, Store, export_markdown, import_markdown};

fn temp(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("lognotes-images-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("a directory");
    path
}

/// A PNG header stating `width`x`height`, with a distinguishing tail so two images differ.
fn png(width: u32, height: u32, tail: u8) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&13u32.to_be_bytes());
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 2, 0, 0, 0, tail]);
    bytes
}

fn block_with(store: &mut Store, content: &str) -> (i64, i64) {
    let page = store.ensure_page("Notes").expect("a page");
    let block = store.insert_block(page, None, content).expect("a block");
    store.update_content(block, content).expect("content");
    (page, block)
}

fn content_of(store: &Store, page: i64, block: i64) -> String {
    store
        .page_blocks(page)
        .expect("blocks")
        .into_iter()
        .find(|row| row.id == block)
        .expect("the block")
        .content
}

// Covers add-block-images: block-images / Only bounded raster images are stored / The same screenshot twice
#[test]
fn attaching_inserts_the_reference_and_stores_the_bytes_once() {
    let mut store = Store::open_in_memory().expect("a store");
    let (page, block) = block_with(&mut store, "the dialog ");

    assert_eq!(store.asset_usage().expect("usage"), (0, 0));

    let first = png(800, 600, 1);
    let hash = store
        .attach_image(block, 11, &first, "error dialog")
        .expect("attach");
    assert_eq!(
        content_of(&store, page, block),
        format!("the dialog ![error dialog](asset:{hash})")
    );

    let images = store.block_images(block).expect("images");
    assert_eq!(images.len(), 1);
    assert!(images[0].stored);
    assert_eq!(images[0].mime.as_deref(), Some("image/png"));
    assert_eq!((images[0].width, images[0].height), (Some(800), Some(600)));

    // The same bytes again: one asset row, two references.
    let again = store
        .attach_image(block, 0, &png(800, 600, 1), "again")
        .expect("attach again");
    assert_eq!(again, hash);
    assert_eq!(store.block_images(block).expect("images").len(), 2);
    let asset = store.asset(&hash).expect("an asset").expect("stored");
    assert_eq!(asset.bytes, png(800, 600, 1));
    assert_eq!(
        store.asset_usage().expect("usage"),
        (1, first.len() as u64),
        "the duplicate is one asset and its BLOB bytes are counted once"
    );

    let second = png(640, 480, 9);
    store
        .attach_image(block, 0, &second, "second")
        .expect("attach second");
    assert_eq!(
        store.asset_usage().expect("usage"),
        (2, (first.len() + second.len()) as u64),
        "two distinct assets sum both their BLOBs"
    );
}

// Covers add-block-images: block-images / Only bounded raster images are stored / A renamed file is refused
// Covers add-block-images: block-images / Only bounded raster images are stored / An oversized image is refused
#[test]
fn a_refusal_changes_nothing() {
    let mut store = Store::open_in_memory().expect("a store");
    let (page, block) = block_with(&mut store, "keep me");

    assert!(matches!(
        store.attach_image(block, 0, b"plain text renamed .png", "x"),
        Err(Error::UnsupportedImage)
    ));
    assert!(matches!(
        store.attach_image(block, 0, b"<svg></svg>", "x"),
        Err(Error::UnsupportedImage)
    ));
    // Oversized but not an image: the magic is read before the size cap.
    let big = vec![0u8; lognotes_core::MAX_IMAGE_BYTES + 1];
    assert!(matches!(
        store.attach_image(block, 0, &big, "x"),
        Err(Error::UnsupportedImage)
    ));
    let mut big_png = png(10, 10, 1);
    big_png.resize(lognotes_core::MAX_IMAGE_BYTES + 1, 0);
    assert!(matches!(
        store.attach_image(block, 0, &big_png, "x"),
        Err(Error::ImageTooBig { .. })
    ));
    assert!(matches!(
        store.attach_image(block, 0, &png(10_000, 6_000, 1), "x"),
        Err(Error::ImageTooManyPixels { .. })
    ));
    assert!(matches!(
        store.attach_image(block, 99, &png(10, 10, 1), "x"),
        Err(Error::BadOffset(99))
    ));

    assert_eq!(content_of(&store, page, block), "keep me");
    assert!(store.block_images(block).expect("images").is_empty());
}

// Covers add-block-images: block-images / Orphaned images are swept on startup / The next launch sweeps
#[test]
fn undo_removes_the_reference_and_the_bytes_wait_for_the_sweep() {
    let dir = temp("undo");
    let path = dir.join("lognotes.db");
    let hash;
    {
        let mut store = Store::open(&path).expect("a store");
        let (page, block) = block_with(&mut store, "before");
        hash = store
            .attach_image(block, 6, &png(10, 10, 2), "shot")
            .expect("attach");
        assert!(store.undo().expect("undo"));
        assert_eq!(content_of(&store, page, block), "before");
        // Mid-session the bytes stay, so a redo (or an undo of a delete) can still draw them.
        assert!(store.asset(&hash).expect("an asset").is_some());
        assert!(store.redo().expect("redo"));
        assert_eq!(store.block_images(block).expect("images").len(), 1);
        assert!(store.undo().expect("undo again"));
    }
    // A read-only reader beside the app sweeps nothing: the orphan is still there.
    let reader = Store::open_read_only(&path).expect("read-only open");
    assert!(reader.asset(&hash).expect("an asset").is_some());
    drop(reader);
    // Reopening sweeps the orphan: no block references it and the history is empty.
    let store = Store::open(&path).expect("reopen");
    assert!(store.asset(&hash).expect("an asset").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

// Covers add-block-images: block-images / Orphaned images are swept on startup / Delete and undo in one session
#[test]
fn delete_and_undo_keeps_the_image_and_reopening_keeps_referenced_bytes() {
    let dir = temp("delete-undo");
    let path = dir.join("lognotes.db");
    let hash;
    {
        let mut store = Store::open(&path).expect("a store");
        let (_page, block) = block_with(&mut store, "");
        hash = store
            .attach_image(block, 0, &png(10, 10, 3), "shot")
            .expect("attach");
        store.delete_block(block).expect("delete");
        assert!(store.undo().expect("undo"));
        let images = store.block_images(block).expect("images");
        assert_eq!(images.len(), 1);
        assert!(images[0].stored, "the bytes survived delete + undo");
    }
    let store = Store::open(&path).expect("reopen");
    assert!(
        store.asset(&hash).expect("an asset").is_some(),
        "a referenced image is never swept"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Covers add-block-images: block-images / An image is Markdown in the block text / The hash is not searchable, the alt text is
#[test]
fn the_alt_text_is_searchable_and_the_hash_is_not() {
    let mut store = Store::open_in_memory().expect("a store");
    let (_page, block) = block_with(&mut store, "from Tuesday");
    let hash = store
        .attach_image(block, 0, &png(10, 10, 4), "error dialog")
        .expect("attach");

    let found = store.search("error dialog", 5, 20).expect("a search");
    assert_eq!(found.blocks.len(), 1);
    assert_eq!(found.blocks[0].block.id, block);

    let found = store.search(&hash, 5, 20).expect("a hash search");
    assert!(found.blocks.is_empty(), "the hash is an address, not words");
}

// Covers add-block-images: block-images / An image is Markdown in the block text / Missing image
#[test]
fn a_dangling_reference_is_editable_and_reported_missing() {
    let mut store = Store::open_in_memory().expect("a store");
    let dangling = "a".repeat(64);
    let (page, block) = block_with(
        &mut store,
        &format!("see ![lost shot](asset:{dangling}) here"),
    );

    let images = store.block_images(block).expect("images");
    assert_eq!(images.len(), 1);
    assert!(!images[0].stored);
    assert_eq!(images[0].name(), "lost shot");

    store
        .update_content(block, "see here")
        .expect("still editable");
    assert_eq!(content_of(&store, page, block), "see here");
}

#[test]
fn derived_rows_follow_every_write_path() {
    let mut store = Store::open_in_memory().expect("a store");
    let (page, block) = block_with(&mut store, "[[Old Name]] ");
    let hash = store
        .attach_image(block, 13, &png(10, 10, 5), "moving shot")
        .expect("attach");

    // Split just before the reference: the image lands in the new block, indexed there.
    let second = store.split_block(block, 13).expect("split");
    assert!(store.block_images(block).expect("images").is_empty());
    assert_eq!(store.block_images(second).expect("images").len(), 1);
    let found = store.search("moving shot", 5, 20).expect("a search");
    assert_eq!(found.blocks[0].block.id, second);

    // Renaming the linked page rewrites the first block; the image row is untouched.
    let old = store
        .page_by_name("Old Name")
        .expect("a lookup")
        .expect("the page");
    store.rename_page(old.id, "New Name").expect("rename");
    assert_eq!(content_of(&store, page, block), "[[New Name]] ");
    assert_eq!(store.block_images(second).expect("images")[0].hash, hash);
}

// Covers add-block-images: note-storage / Schema v9 stores image assets in the database / Backup carries the images
#[test]
fn the_backup_carries_the_images() {
    let dir = temp("backup");
    let copy = dir.join("backup.db");
    let mut store = Store::open_in_memory().expect("a store");
    let (_page, block) = block_with(&mut store, "");
    let hash = store
        .attach_image(block, 0, &png(10, 10, 6), "shot")
        .expect("attach");

    store.backup_into(&copy).expect("a backup");
    let restored = Store::open(&copy).expect("the backup opens");
    let asset = restored.asset(&hash).expect("an asset").expect("stored");
    assert_eq!(asset.bytes, png(10, 10, 6));
    let _ = std::fs::remove_dir_all(&dir);
}

// Covers add-block-images: markdown-portability / Export writes images in an assets folder / Export writes the assets folder
// Covers add-block-images: markdown-portability / Export writes images in an assets folder / Export with a dangling reference
#[test]
fn export_writes_assets_and_counts_the_dangling() {
    let dir = temp("export");
    let mut store = Store::open_in_memory().expect("a store");
    let (_page, block) = block_with(&mut store, "the dialog ");
    let hash = store
        .attach_image(block, 11, &png(10, 10, 7), "error dialog")
        .expect("attach");
    let dangling = "b".repeat(64);
    let other = store.insert_block(_page, Some(block), "").expect("a block");
    store
        .update_content(other, &format!("lost ![gone](asset:{dangling})"))
        .expect("content");

    let moved = export_markdown(&store, &dir).expect("export");
    assert_eq!(moved.images, 1);
    assert_eq!(moved.images_missing, 1);

    let written = std::fs::read(dir.join("assets").join(format!("{hash}.png"))).expect("the file");
    assert_eq!(written, png(10, 10, 7));
    let page_text = std::fs::read_to_string(dir.join("pages").join("Notes.md")).expect("the page");
    assert!(
        page_text.contains(&format!("![error dialog](../assets/{hash}.png)")),
        "the reference points into assets/: {page_text}"
    );
    assert!(
        page_text.contains(&format!("![gone](asset:{dangling})")),
        "a dangling reference is written unchanged: {page_text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Covers add-block-images: markdown-portability / Import reads images from an assets folder / Round trip restores the same images
#[test]
fn images_survive_the_round_trip() {
    let dir = temp("round-trip");
    let mut store = Store::open_in_memory().expect("a store");
    let (_page, block) = block_with(&mut store, "the dialog ");
    let hash = store
        .attach_image(block, 11, &png(10, 10, 8), "error dialog")
        .expect("attach");
    export_markdown(&store, &dir).expect("export");

    let mut fresh = Store::open_in_memory().expect("a fresh store");
    let moved = import_markdown(&mut fresh, &dir, ImportMode::Merge).expect("import");
    assert_eq!(moved.images, 1);
    assert_eq!(moved.images_missing, 0);

    let page = fresh
        .page_by_name("Notes")
        .expect("a lookup")
        .expect("the page");
    let blocks = fresh.page_blocks(page.id).expect("blocks");
    assert_eq!(
        blocks[0].content,
        format!("the dialog ![error dialog](asset:{hash})")
    );
    let images = fresh.block_images(blocks[0].id).expect("images");
    assert!(images[0].stored);
    assert_eq!(
        fresh.asset(&hash).expect("an asset").expect("stored").bytes,
        png(10, 10, 8)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Covers add-block-images: markdown-portability / Import reads images from an assets folder / A Logseq folder with assets imports
// Covers add-block-images: markdown-portability / Import reads images from an assets folder / A missing asset file is reported, not fatal
// Covers add-block-images: markdown-portability / Import and export report what moved / Missing images are in the counts
#[test]
fn import_reads_a_logseq_folder_and_counts_what_is_missing() {
    let dir = temp("logseq");
    std::fs::create_dir_all(dir.join("pages")).expect("pages");
    std::fs::create_dir_all(dir.join("assets")).expect("assets");
    std::fs::write(dir.join("assets").join("shot.png"), png(10, 10, 9)).expect("the image");
    std::fs::write(dir.join("assets").join("notes.txt"), b"not an image").expect("a text file");
    std::fs::write(
        dir.join("pages").join("Notes.md"),
        "- the ![dialog](../assets/shot.png) and ![gone](../assets/gone.png)\n\
         - refused ![text](../assets/notes.txt) stays\n",
    )
    .expect("the page");

    let mut store = Store::open_in_memory().expect("a store");
    let moved = import_markdown(&mut store, &dir, ImportMode::Merge).expect("import");
    assert_eq!(moved.images, 1);
    assert_eq!(moved.images_missing, 2, "missing and refused both count");

    let page = store
        .page_by_name("Notes")
        .expect("a lookup")
        .expect("the page");
    let blocks = store.page_blocks(page.id).expect("blocks");
    assert!(
        blocks[0].content.contains("![dialog](asset:"),
        "the stored image is rewritten: {}",
        blocks[0].content
    );
    assert!(
        blocks[0].content.contains("![gone](../assets/gone.png)"),
        "the missing one keeps its text: {}",
        blocks[0].content
    );
    assert!(
        blocks[1].content.contains("![text](../assets/notes.txt)"),
        "the refused one keeps its text: {}",
        blocks[1].content
    );
    let images = store.block_images(blocks[0].id).expect("images");
    assert_eq!(images.len(), 1);
    assert!(images[0].stored);
    let _ = std::fs::remove_dir_all(&dir);
}

// Covers add-block-images: markdown-portability / Import reads images from an assets folder / A missing asset file is reported, not fatal
#[test]
fn import_refuses_an_asset_name_that_walks_out_of_assets() {
    let dir = temp("traversal");
    let folder = dir.join("folder");
    std::fs::create_dir_all(folder.join("pages")).expect("pages");
    std::fs::create_dir_all(folder.join("assets")).expect("assets");
    // A real image one level above the imported folder: reachable only by walking out of assets/.
    std::fs::write(dir.join("secret.png"), png(10, 10, 11)).expect("the secret");
    std::fs::write(
        folder.join("pages").join("Notes.md"),
        "- ![x](../assets/..%2F..%2Fsecret.png) and ![y](../assets/..%5C..%5Csecret.png)\n",
    )
    .expect("the page");

    let mut store = Store::open_in_memory().expect("a store");
    let moved = import_markdown(&mut store, &folder, ImportMode::Merge).expect("import");
    assert_eq!(moved.images, 0, "nothing outside assets/ is read");
    assert_eq!(moved.images_missing, 2, "both spellings count as refused");

    let page = store
        .page_by_name("Notes")
        .expect("a lookup")
        .expect("the page");
    let blocks = store.page_blocks(page.id).expect("blocks");
    assert!(
        blocks[0].content.contains("..%2F..%2Fsecret.png"),
        "the reference text is kept: {}",
        blocks[0].content
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn attaching_nothing_records_no_undo_step() {
    let mut store = Store::open_in_memory().expect("a store");
    let page = store.ensure_page("Notes").expect("a page");
    let block = store.insert_block(page, None, "hello").expect("a block");

    let attached = store.attach_images(block, 0, &[]).expect("attach nothing");
    assert!(attached.is_empty());
    assert_eq!(content_of(&store, page, block), "hello");

    // The one undo step is the insert, not an empty attach.
    assert!(store.undo().expect("undo"));
    assert!(store.page_blocks(page).expect("blocks").is_empty());
}

// Covers add-block-images: block-images / An image is Markdown in the block text / The hash is not searchable, the alt text is
#[test]
fn a_search_snippet_highlights_the_alt_and_never_cuts_a_reference() {
    use lognotes_core::markdown::{self, Ink};

    let mut store = Store::open_in_memory().expect("a store");
    let filler = "word ".repeat(30);
    let (page, block) = block_with(&mut store, &filler);
    let hash = store
        .attach_image(block, filler.len(), &png(10, 10, 12), "error dialog")
        .expect("attach");

    let found = store.search("error dialog", 5, 20).expect("a search");
    let hit = &found.blocks[0];
    assert!(
        hit.snippet
            .contains(&format!("![error dialog](asset:{hash})")),
        "the reference is whole in the snippet: {:?}",
        hit.snippet
    );
    let matched = hit.matched.expect("a matched range");
    assert_eq!(&hit.snippet[matched.0..matched.1], "error dialog");
    let ink = Ink {
        link: "#l",
        keyword: "#k",
        string: "#s",
        comment: "#c",
        number: "#n",
        highlight: "#h",
    };
    assert!(
        markdown::to_html_marked(&hit.snippet, matched, &ink)
            .contains("[<span style=\"background-color:#h\">error dialog</span>]"),
        "the alt highlights inside its brackets"
    );

    // A match just past a reference: the window would start inside the hash, so the reference is
    // left out whole rather than shown as a raw fragment.
    let (_page, other) = block_with(&mut store, "");
    store
        .attach_image(other, 0, &png(10, 10, 13), "shot")
        .expect("attach");
    let content = content_of(&store, page, other);
    store
        .update_content(other, &format!("{content} {}needleword", "word ".repeat(4)))
        .expect("content");
    let found = store.search("needleword", 5, 20).expect("a search");
    let hit = &found.blocks[0];
    assert!(
        !hit.snippet.contains("asset:"),
        "no partial reference in the snippet: {:?}",
        hit.snippet
    );
    let matched = hit.matched.expect("a matched range");
    assert_eq!(&hit.snippet[matched.0..matched.1], "needleword");
}

// Covers add-block-images: note-storage / Schema v9 stores image assets in the database / The derived table follows the text
#[test]
fn editing_a_reference_to_another_hash_moves_the_derived_row() {
    let dir = temp("edit-hash");
    let path = dir.join("lognotes.db");
    let (old_hash, new_hash);
    {
        let mut store = Store::open(&path).expect("a store");
        let (page, block) = block_with(&mut store, "");
        old_hash = store
            .attach_image(block, 0, &png(10, 10, 14), "shot")
            .expect("attach old");
        let other = store.insert_block(page, Some(block), "").expect("a block");
        new_hash = store
            .attach_image(other, 0, &png(10, 10, 15), "other shot")
            .expect("attach new");
        // The new image's only reference goes away; its bytes wait for the sweep, mid-session.
        store.delete_block(other).expect("delete");

        let content = content_of(&store, page, block).replace(&old_hash, &new_hash);
        store
            .update_content(block, &content)
            .expect("edit the hash");
        let images = store.block_images(block).expect("images");
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].hash, new_hash);
        assert!(images[0].stored);
    }
    // On reopen the old image is the orphan and is swept; the new one is referenced and stays.
    let store = Store::open(&path).expect("reopen");
    assert!(
        store.asset(&old_hash).expect("an asset").is_none(),
        "the edited-away image is swept"
    );
    assert!(
        store.asset(&new_hash).expect("an asset").is_some(),
        "the image the reference now names is kept"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Covers add-block-images: block-images / Only bounded raster images are stored / The same screenshot twice
#[test]
fn block_images_keep_text_order_and_duplicates() {
    let mut store = Store::open_in_memory().expect("a store");
    let (page, block) = block_with(&mut store, "");
    let first = store
        .attach_image(block, 0, &png(10, 10, 16), "first")
        .expect("attach first");
    let middle = store
        .attach_image(
            block,
            content_of(&store, page, block).len(),
            &png(10, 10, 17),
            "middle",
        )
        .expect("attach middle");
    let again = store
        .attach_image(
            block,
            content_of(&store, page, block).len(),
            &png(10, 10, 16),
            "again",
        )
        .expect("attach again");
    assert_eq!(again, first, "the same bytes are the same asset");

    let images = store.block_images(block).expect("images");
    assert_eq!(
        images
            .iter()
            .map(|image| (image.alt.as_str(), image.hash.as_str(), image.stored))
            .collect::<Vec<_>>(),
        [
            ("first", first.as_str(), true),
            ("middle", middle.as_str(), true),
            ("again", first.as_str(), true),
        ],
        "one entry per reference, in text order, duplicates included"
    );
}

// Covers add-block-images: block-images / Paste, drop, and the slash command insert an image / Paste a screenshot
#[test]
fn attaching_with_live_content_writes_the_typing_and_the_image_as_one_step() {
    let mut store = Store::open_in_memory().expect("a store");
    let (page, block) = block_with(&mut store, "stored");

    // The editor holds unsaved typing and the caret sits inside it.
    let hashes = store
        .attach_images_with_content(
            block,
            "stored, then typed ",
            19,
            &[(&png(10, 10, 3), "shot")],
        )
        .expect("attach with content");
    assert_eq!(
        content_of(&store, page, block),
        format!("stored, then typed ![shot](asset:{})", hashes[0])
    );

    // One undo takes back the image and the typing it rode in on, like a slash command's rewrite.
    assert!(store.undo().expect("undo"));
    assert_eq!(content_of(&store, page, block), "stored");

    // A refusal writes neither the image nor the live text.
    assert!(
        store
            .attach_images_with_content(block, "typed but refused", 0, &[(b"not an image", "x")])
            .is_err()
    );
    assert_eq!(content_of(&store, page, block), "stored");
}

// Covers add-block-images: block-images / Paste, drop, and the slash command insert an image / Paste a screenshot
#[test]
fn inserting_a_block_with_images_is_one_undo_step() {
    let mut store = Store::open_in_memory().expect("a store");
    let page = store.ensure_page("Notes").expect("a page");

    let block = store
        .insert_block_with_images(page, "", 0, &[(&png(10, 10, 4), "first")])
        .expect("insert with image");
    assert_eq!(store.block_images(block).expect("images").len(), 1);
    assert_eq!(store.stored_asset_hashes().expect("hashes").len(), 1);

    assert!(store.undo().expect("undo"));
    assert!(
        store.page_blocks(page).expect("blocks").is_empty(),
        "one undo removes the materialised block"
    );
}

// Covers add-block-images: block-images / An image is Markdown in the block text / The hash is not searchable, the alt text is
#[test]
fn a_search_match_in_an_alt_flush_against_another_reference_highlights_exactly() {
    let mut store = Store::open_in_memory().expect("a store");
    let (_page, block) = block_with(&mut store, "plain words ");
    let content = format!(
        "plain words ![first shot](asset:{})![quixotic-tall](asset:{})",
        "a".repeat(64),
        "b".repeat(64)
    );
    store.update_content(block, &content).expect("content");

    let found = store.search("quixotic", 5, 20).expect("a search");
    let hit = &found.blocks[0];
    let matched = hit.matched.expect("a matched range");
    assert_eq!(
        &hit.snippet[matched.0..matched.1],
        "quixotic",
        "the separator between adjacent alts does not shift the match: {:?}",
        hit.snippet
    );
}
