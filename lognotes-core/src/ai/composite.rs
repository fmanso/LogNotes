//! The shared composite undo primitive: one transaction and one undo group covering page creation,
//! inserts, deletes, content updates, and marker/schedule changes. It covers note content only;
//! inbox, dedup and run-log state live outside app undo.

use crate::model::{Marker, NewBlock};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageRef {
    Existing(i64),
    Named(String),
    Journal(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum CompositeOp {
    CreatePage {
        name: String,
    },
    EnsureJournalPage {
        date: String,
    },
    Insert {
        page: PageRef,
        parent_id: Option<i64>,
        after: Option<i64>,
        content: String,
        marker: Option<Marker>,
        scheduled_date: Option<String>,
    },
    /// Insert a whole tree rooted at `roots[0]` in the same composite transaction. The root is placed
    /// like `Insert`; each node's children are appended under it in order. `outcome.inserted` lists the
    /// new block ids in pre-order.
    InsertTree {
        page: PageRef,
        parent_id: Option<i64>,
        after: Option<i64>,
        roots: Vec<NewBlock>,
    },
    DeleteBlock {
        block_id: i64,
    },
    SetContent {
        block_id: i64,
        content: String,
    },
    SetMarker {
        block_id: i64,
        marker: Option<Marker>,
    },
    SetScheduled {
        block_id: i64,
        date: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompositeOutcome {
    /// Created/ensured pages: `(name-or-date, page id)` in operation order.
    pub pages: Vec<(String, i64)>,
    /// Inserted block ids in operation order.
    pub inserted: Vec<i64>,
}

impl CompositeOutcome {
    pub fn page_id(&self, name: &str) -> Option<i64> {
        self.pages
            .iter()
            .rev()
            .find(|(page, _)| page == name)
            .map(|(_, id)| *id)
    }
}
