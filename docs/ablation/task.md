Title: Replace one block with a tree from a dump

`lognotes-core` has the request and result types already: `ReplaceBlock { block_id, base_content, roots }`,
`Replaced { block_id, first_id, inserted }`, and `NewBlock { text, marker, scheduled_date, children }`.
`Store::replace_block_with_tree` is a stub that returns an error.

Implement it so that:
- The source block is replaced by the root blocks, in order, where the source stood among its siblings.
- Each root's children nest under it, and so on.
- The whole replacement is one undo step. Undo restores the source block exactly where it was; redo
  reapplies the replacement.
- The write is refused before changing anything when the source text no longer equals `base_content`
  (`Error::BlockChanged` carrying the current text), when the source has children (`Error::HasChildren`
  carrying the count), or when the tree is invalid (`Error::BadTree`): no roots, blank text, a scheduled
  date that is not a strict `YYYY-MM-DD`, deeper than `MAX_DEPTH`, or more than `MAX_NODES` blocks.
- The new blocks get their links extracted and text indexed like any other block write.
- `Replaced` reports the source id, the first new root id, and the number of blocks written.
