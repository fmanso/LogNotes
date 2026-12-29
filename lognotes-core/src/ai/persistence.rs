//! Shared AI persistence rows. The SQL lives on `Store`; these are the shapes features exchange.

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::registry::{BadgeSource, feature_by_id};

pub const PENDING_RUN_DEFAULT_DAYS: i64 = 7;
pub const PROPOSAL_DEFAULT_DAYS: i64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    Success,
    Failure,
    Empty,
    Refused,
    Expired,
    Purged,
}

impl RunOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            RunOutcome::Success => "success",
            RunOutcome::Failure => "failure",
            RunOutcome::Empty => "empty",
            RunOutcome::Refused => "refused",
            RunOutcome::Expired => "expired",
            RunOutcome::Purged => "purged",
        }
    }

    pub fn parse(raw: &str) -> Option<RunOutcome> {
        match raw {
            "success" => Some(RunOutcome::Success),
            "failure" => Some(RunOutcome::Failure),
            "empty" => Some(RunOutcome::Empty),
            "refused" => Some(RunOutcome::Refused),
            "expired" => Some(RunOutcome::Expired),
            "purged" => Some(RunOutcome::Purged),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRunLog<'a> {
    pub feature: &'a str,
    pub period: &'a str,
    pub schedule_period: Option<&'a str>,
    pub subject_id: Option<i64>,
    pub started_at: Option<&'a str>,
    pub outcome: RunOutcome,
    pub billed: bool,
    pub sentence: &'a str,
    pub dropped: usize,
    pub capped_output: usize,
    pub truncated_input_blocks: usize,
    pub truncated_input_days: usize,
    pub source_hash: Option<&'a str>,
    pub output_hash: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunLogRow {
    pub id: i64,
    pub feature: String,
    pub period: String,
    pub schedule_period: Option<String>,
    pub subject_id: Option<i64>,
    pub started_at: String,
    pub outcome: RunOutcome,
    pub billed: bool,
    pub complete: Option<bool>,
    pub sentence: String,
    pub dropped: usize,
    pub capped_output: usize,
    pub truncated_input_blocks: usize,
    pub truncated_input_days: usize,
    pub source_hash: Option<String>,
    pub output_hash: Option<String>,
    pub accepted_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPendingRun<'a> {
    pub run_id: i64,
    pub feature: &'a str,
    pub period: &'a str,
    pub subject_id: Option<i64>,
    pub payload: &'a str,
    pub created_at: Option<&'a str>,
    pub expires_at: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRunRow {
    pub id: i64,
    pub run_id: i64,
    pub feature: String,
    pub period: String,
    pub subject_id: Option<i64>,
    pub payload: String,
    pub created_at: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProposal<'a> {
    pub feature: &'a str,
    pub payload: &'a str,
    pub fingerprint: &'a str,
    pub created_at: Option<&'a str>,
    pub expires_at: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalRow {
    pub id: i64,
    pub feature: String,
    pub payload: String,
    pub fingerprint: String,
    pub created_at: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DedupState {
    Accepted,
    Rejected,
    JudgedLeave,
}

impl DedupState {
    pub fn as_str(self) -> &'static str {
        match self {
            DedupState::Accepted => "accepted",
            DedupState::Rejected => "rejected",
            DedupState::JudgedLeave => "judged_leave",
        }
    }

    pub fn parse(raw: &str) -> Option<DedupState> {
        match raw {
            "accepted" => Some(DedupState::Accepted),
            "rejected" => Some(DedupState::Rejected),
            "judged_leave" => Some(DedupState::JudgedLeave),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DedupRecord {
    pub feature: String,
    pub state: DedupState,
    pub fingerprint: String,
    pub source_hash: String,
    pub title_hash: String,
    pub target_page_id: Option<i64>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DedupInput<'a> {
    pub feature: &'a str,
    pub state: DedupState,
    pub fingerprint: &'a str,
    pub source_hash: &'a str,
    pub title_hash: &'a str,
    pub target_page_id: Option<i64>,
}

/// SHA-256 hex over a canonical string. Persistence stores these hashes, never the text itself.
pub fn hash_text(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub fn payload_json(payload: &Value) -> String {
    serde_json::to_string(payload).unwrap_or_else(|_| "null".to_string())
}

/// Which source a feature's badge count comes from. Unknown ids have no badge.
pub fn badge_source(feature_id: &str) -> BadgeSource {
    feature_by_id(feature_id)
        .map(|feature| feature.badge_source)
        .unwrap_or(BadgeSource::None)
}
