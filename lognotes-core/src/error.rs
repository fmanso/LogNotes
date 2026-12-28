use thiserror::Error;

/// Everything that can go wrong in the store. Every variant can be shown to a person: the UI names the
/// page or block it concerns, and nothing panics on input the bridge can pass.
#[derive(Debug, Error)]
pub enum Error {
    #[error("no page or block with id {0}")]
    NotFound(i64),

    #[error("no ordering key exists between {prev:?} and {next:?}")]
    InvalidPosition {
        prev: Option<String>,
        next: Option<String>,
    },

    #[error("a page needs a name")]
    BadPageName,

    #[error("that page name cannot be used: {0}")]
    BadRenameName(String),

    #[error("a page named {0} already exists")]
    PageExists(String),

    #[error("no page named {0}")]
    PageNotFound(String),

    #[error("a journal day cannot be renamed")]
    CannotRenameJournal,

    #[error("a journal day cannot be deleted")]
    CannotDeleteJournal,

    #[error("the page still has {0} linked references")]
    PageHasLinks(usize),

    #[error("a journal day cannot become a board")]
    BoardOnJournal,

    #[error("a board cannot hold blocks: {0}")]
    BlockOnBoard(String),

    #[error("that page is not a board")]
    NotABoard,

    #[error("the board document is not valid Excalidraw JSON")]
    BadBoardDocument,

    #[error("offset {0} is not on a character boundary")]
    BadOffset(usize),

    #[error("database schema version {found} is newer than this build supports ({supported})")]
    SchemaTooNew { found: i64, supported: i64 },

    #[error("{0}")]
    BadDate(String),

    #[error("could not consolidate the project: {0}")]
    InvalidConsolidation(String),

    #[error("the block changed while the proposal was open")]
    BlockChanged { current: String },

    #[error("the block has {0} child blocks; move them out before replacing it")]
    HasChildren(usize),

    #[error("the proposal cannot be written: {0}")]
    BadTree(String),

    #[error("that is not a PNG, JPEG, WebP, or GIF image")]
    UnsupportedImage,

    #[error("the image is {bytes} bytes; the limit is {limit}")]
    ImageTooBig { bytes: usize, limit: usize },

    #[error("the image is {width}x{height}; the limit is {limit} pixels")]
    ImageTooManyPixels { width: u32, height: u32, limit: u64 },

    #[error(transparent)]
    Storage(#[from] rusqlite::Error),

    #[error("could not write the backup: {0}")]
    Backup(String),

    #[error("the backup check failed for {0}: {1}; nothing has changed")]
    BackupCheckFailed(String, String),
}

pub type Result<T> = std::result::Result<T, Error>;
