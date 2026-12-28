//! Keeping a copy of the database, and keeping thirty days of them.
//!
//! A backup that has to be remembered is one that does not exist, so the worker writes one as the store
//! opens — at most once a day, before any typing — and prunes by kind and by age. The copy itself is
//! `Store::backup_into`, which uses SQLite's own consistent copy rather than reading the file underneath a
//! live connection.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{Datelike, Duration, NaiveDate};
use lognotes_core::{Error, Result, Store};

/// How many daily copies to keep individually, and how many manual copies to keep.
pub const DAILY_KEEP: usize = 7;
pub const MANUAL_KEEP: usize = 7;
/// How many preceding ISO weeks keep a weekly representative among older daily copies.
pub const WEEKLY_KEEP: usize = 3;
/// How many safety copies of each kind to keep.
pub const SAFETY_KEEP: usize = 3;
/// Ceiling on the total bytes of every regular file in the backups folder (~4 GB).
pub const BACKUP_CEILING_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Marker file in the backups folder: its presence freezes pruning, and its text names the copy
/// whose check failed. A later daily copy that passes its check removes it.
pub const CHECK_FAILURE_MARKER: &str = ".backup-check-failed";
/// Names of copies that failed `quick_check`, kept so a failed copy stays labelled after the freeze lifts.
pub const FAILED_COPIES_FILE: &str = ".backup-failed-copies";

/// The persistent record of a failed daily check. Stored in the backups folder so the prune freeze
/// survives restarts without a schema change or an in-memory flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckFailure {
    pub copy: String,
}

impl CheckFailure {
    pub fn read(dir: &Path) -> Option<Self> {
        let text = fs::read_to_string(dir.join(CHECK_FAILURE_MARKER)).ok()?;
        let copy = text.lines().map(str::trim).find(|line| !line.is_empty())?;
        (!copy.is_empty()).then(|| Self {
            copy: copy.to_string(),
        })
    }

    pub fn write(dir: &Path, copy: &str) -> io::Result<()> {
        fs::write(dir.join(CHECK_FAILURE_MARKER), format!("{copy}\n"))
    }

    pub fn clear(dir: &Path) {
        let _ = fs::remove_file(dir.join(CHECK_FAILURE_MARKER));
    }
}

/// Names of copies that failed `quick_check`, in the order they failed.
pub fn failed_copies(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join(FAILED_COPIES_FILE))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn record_failed_copy(dir: &Path, name: &str) {
    let mut names = failed_copies(dir);
    if !names.iter().any(|existing| existing == name) {
        names.push(name.to_string());
        let _ = fs::write(
            dir.join(FAILED_COPIES_FILE),
            format!("{}\n", names.join("\n")),
        );
    }
}

fn prune_failed_copies(dir: &Path) {
    let names: Vec<String> = failed_copies(dir)
        .into_iter()
        .filter(|name| dir.join(name).exists())
        .collect();
    if names.is_empty() {
        let _ = fs::remove_file(dir.join(FAILED_COPIES_FILE));
    } else {
        let _ = fs::write(
            dir.join(FAILED_COPIES_FILE),
            format!("{}\n", names.join("\n")),
        );
    }
}

/// What a file in the backups folder is for. Retention is per kind so a burst of manual copies cannot
/// evict the daily history or the pre-migration safety net.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyKind {
    Daily,
    Weekly,
    Manual,
    PreMigration,
    PreRestore,
}

impl CopyKind {
    pub fn label(self) -> &'static str {
        match self {
            CopyKind::Daily => "daily",
            CopyKind::Weekly => "weekly",
            CopyKind::Manual => "manual",
            CopyKind::PreMigration => "pre-migration",
            CopyKind::PreRestore => "pre-restore",
        }
    }
}

/// One file in the backups folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    pub path: PathBuf,
    pub kind: CopyKind,
    pub failed_check: bool,
}

/// The directory the copies live in: beside the database, so backing up is a copy of one folder.
pub fn directory(database: &Path) -> PathBuf {
    database.parent().unwrap_or(Path::new(".")).join("backups")
}

/// Run `quick_check` on a backup file, without migrating or sweeping it.
pub fn check_file(path: &Path) -> Result<()> {
    Store::quick_check_file(path)
}

/// The day's copy and how it came to be trusted on this open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayBackup {
    pub path: PathBuf,
    /// True only when this call wrote the copy and `quick_check` passed on it.
    pub written_and_verified: bool,
}

/// Write today's copy if it is not there yet, verify it with `quick_check`, then prune the older
/// copies. A failed check keeps the copy listed, writes the persistent failure marker and leaves
/// older copies alone; a passing check clears the marker so pruning resumes.
///
/// Reports whether this call wrote a fresh copy that passed its check. An existing copy, a failed
/// write, or a failed check is not freshly verified. Returns `None` when the filesystem would not
/// cooperate — a failed backup is not a reason to refuse to open the notes.
pub fn daily(store: &Store, database: &Path, today: &str) -> Option<DayBackup> {
    let dir = directory(database);
    fs::create_dir_all(&dir).ok()?;

    let path = dir.join(format!("lognotes-{today}.db"));
    let mut written_and_verified = false;
    if !path.exists() {
        store.backup_into(&path).ok()?;
        if !verify_copy(&dir, &path) {
            return Some(DayBackup {
                path,
                written_and_verified: false,
            });
        }
        written_and_verified = true;
    }
    prune(&dir);
    Some(DayBackup {
        path,
        written_and_verified,
    })
}

/// Write the day's copy and, only when this open wrote a copy that passed `quick_check` and no
/// failure freeze stands, vacuum the live database before the first snapshot. A failed or unverified
/// backup leaves the file untouched; a vacuum failure is logged and does not stop the notes opening.
pub fn daily_and_vacuum(store: &mut Store, database: &Path, today: &str) -> Option<PathBuf> {
    let day = daily(store, database, today)?;
    let dir = directory(database);
    if day.written_and_verified && CheckFailure::read(&dir).is_none() {
        match store.vacuum_if_needed() {
            Ok(true) => crate::diagnostics::info(&format!("vacuumed {}", database.display())),
            Ok(false) => {}
            Err(error) => {
                crate::diagnostics::warn(&format!("could not vacuum the database: {error}"))
            }
        }
    }
    Some(day.path)
}

/// Check a freshly written copy, persisting the failure marker when it is damaged. Returns whether
/// the copy passed; only a passing freshly written copy clears the freeze.
fn verify_copy(dir: &Path, path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    match check_file(path) {
        Ok(()) => {
            CheckFailure::clear(dir);
            true
        }
        Err(error) => {
            crate::diagnostics::error(&format!(
                "daily backup {} failed quick_check: {error}",
                path.display()
            ));
            if let Err(error) = CheckFailure::write(dir, name) {
                crate::diagnostics::warn(&format!("could not write backup check marker: {error}"));
            }
            record_failed_copy(dir, name);
            false
        }
    }
}

/// Write a copy now, named with the time so it does not collide with the day's automatic copy.
pub fn now(store: &Store, database: &Path) -> Option<PathBuf> {
    let dir = directory(database);
    fs::create_dir_all(&dir).ok()?;

    let stamp = chrono::Local::now().format("%Y-%m-%dT%H%M%S").to_string();
    let path = dir.join(format!("lognotes-{stamp}.db"));
    store.backup_into(&path).ok()?;
    if !verify_copy(&dir, &path) {
        return Some(path);
    }
    prune(&dir);
    Some(path)
}

/// The copies there are, oldest first, each with what it is for and whether its check failed.
pub fn copies(dir: &Path) -> Vec<Copy> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let failed = failed_copies(dir);
    let marked = CheckFailure::read(dir).map(|failure| failure.copy);
    let mut found: Vec<Copy> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?;
            let kind = kind_of(name)?;
            let failed_check =
                failed.iter().any(|failed| failed == name) || marked.as_deref() == Some(name);
            Some(Copy {
                path,
                kind,
                failed_check,
            })
        })
        .collect();
    classify(&mut found);
    found
}

fn kind_of(name: &str) -> Option<CopyKind> {
    if !name.ends_with(".db") {
        return None;
    }
    if name.starts_with("pre-migration-") {
        return Some(CopyKind::PreMigration);
    }
    if name.starts_with("pre-restore-") {
        return Some(CopyKind::PreRestore);
    }
    if let Some(rest) = name.strip_prefix("lognotes-") {
        // `lognotes-2026-11-02.db` is a day; the manual copy adds `T202538`.
        return Some(if rest.contains('T') {
            CopyKind::Manual
        } else {
            CopyKind::Daily
        });
    }
    None
}

fn date_of(path: &Path) -> Option<NaiveDate> {
    let name = path.file_name()?.to_str()?;
    let date = name.strip_prefix("lognotes-")?.strip_suffix(".db")?;
    NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
}

/// The one classification used by the backup list and by pruning: the newest [`DAILY_KEEP`] daily
/// copies stay `Daily`, and of the older ones the newest copy of each of the preceding [`WEEKLY_KEEP`]
/// ISO weeks becomes `Weekly`. Manual and safety kinds come from their names alone.
fn classify(found: &mut [Copy]) {
    // The names are ISO dates and times, so sorting by name is sorting by age.
    found.sort_by(|left, right| left.path.cmp(&right.path));
    let dailies: Vec<usize> = found
        .iter()
        .enumerate()
        .filter(|(_, copy)| copy.kind == CopyKind::Daily)
        .map(|(index, _)| index)
        .collect();
    let Some(&newest) = dailies.last() else {
        return;
    };
    let Some(newest_date) = date_of(&found[newest].path) else {
        return;
    };
    let weeks: Vec<_> = (1..=(WEEKLY_KEEP as i64))
        .map(|back| (newest_date - Duration::weeks(back)).iso_week())
        .collect();
    let older = &dailies[..dailies.len().saturating_sub(DAILY_KEEP)];
    // ISO week buckets, not every seventh file: a missed day never leaves a hole.
    for week in weeks {
        if let Some(&index) = older
            .iter()
            .rev()
            .find(|&&index| date_of(&found[index].path).is_some_and(|date| date.iso_week() == week))
        {
            found[index].kind = CopyKind::Weekly;
        }
    }
}

/// Total bytes of every regular file in the backups folder, leftover temporary files included.
pub fn folder_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| entry.metadata().ok())
        .map(|meta| meta.len())
        .sum()
}

/// How many backup copies Settings lists and the bytes all regular files in the folder occupy,
/// using the same `folder_bytes` measure as the retention ceiling. `None` when the folder exists
/// but cannot be read, so Settings can say unavailable instead of showing zero.
pub fn usage(dir: &Path) -> Option<(u64, u64)> {
    match fs::read_dir(dir) {
        Ok(_) => Some((copies(dir).len() as u64, folder_bytes(dir))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some((0, 0)),
        Err(_) => None,
    }
}

/// Apply the age tiers and then the folder byte ceiling. Returns the copies that could not be removed,
/// which have already been reported to the diagnostics log; best effort so one stuck file cannot interrupt
/// a launch or freeze the other removals.
pub fn prune(dir: &Path) -> Vec<PathBuf> {
    prune_with(dir, BACKUP_CEILING_BYTES, &remove_file)
}

fn remove_file(path: &Path) -> io::Result<()> {
    fs::remove_file(path)
}

fn prune_with(dir: &Path, ceiling: u64, remove: &dyn Fn(&Path) -> io::Result<()>) -> Vec<PathBuf> {
    let mut failed = Vec::new();
    // A failed check freezes both the count tiers and the byte ceiling until a new daily copy passes.
    if CheckFailure::read(dir).is_some() {
        return failed;
    }
    let found = copies(dir);

    let mut doomed: Vec<&Copy> = Vec::new();
    let dailies: Vec<&Copy> = found
        .iter()
        .filter(|copy| copy.kind == CopyKind::Daily)
        .collect();
    let excess = dailies.len().saturating_sub(DAILY_KEEP);
    doomed.extend(dailies[..excess].iter().copied());

    for (kind, limit) in [
        (CopyKind::Weekly, WEEKLY_KEEP),
        (CopyKind::Manual, MANUAL_KEEP),
        (CopyKind::PreMigration, SAFETY_KEEP),
        (CopyKind::PreRestore, SAFETY_KEEP),
    ] {
        let of_kind: Vec<&Copy> = found.iter().filter(|copy| copy.kind == kind).collect();
        let excess = of_kind.len().saturating_sub(limit);
        doomed.extend(of_kind[..excess].iter().copied());
    }

    let attempted: Vec<&Path> = doomed.iter().map(|copy| copy.path.as_path()).collect();
    for copy in doomed {
        remove_copy(&copy.path, remove, &mut failed);
    }

    let mut total = folder_bytes(dir);
    let newest_daily = found.iter().rposition(|copy| copy.kind == CopyKind::Daily);
    for (index, copy) in found.iter().enumerate() {
        if total <= ceiling {
            break;
        }
        if !matches!(copy.kind, CopyKind::Daily | CopyKind::Weekly)
            || Some(index) == newest_daily
            || attempted.contains(&copy.path.as_path())
        {
            continue;
        }
        if remove_copy(&copy.path, remove, &mut failed) {
            total = folder_bytes(dir);
        }
    }
    prune_failed_copies(dir);
    failed
}

fn remove_copy(
    path: &Path,
    remove: &dyn Fn(&Path) -> io::Result<()>,
    failed: &mut Vec<PathBuf>,
) -> bool {
    match remove(path) {
        Ok(()) => true,
        Err(error) => {
            crate::diagnostics::warn(&format!(
                "could not remove backup {}: {error}",
                path.display()
            ));
            failed.push(path.to_path_buf());
            false
        }
    }
}

/// A restore that has been validated but not yet applied.
///
/// The live connection still owns the database when this is built, so the caller drops its store before
/// calling [`Restore::apply`]. A validation failure happens before the live files are touched.
#[derive(Debug)]
pub struct Restore {
    live: PathBuf,
    staged: PathBuf,
    pre_restore: PathBuf,
    had_store: bool,
}

impl Restore {
    /// Where the current graph was saved, or will be moved, before the swap.
    pub fn pre_restore(&self) -> &Path {
        &self.pre_restore
    }

    /// Replace the live files with the validated copy. Returns the pre-restore path.
    pub fn apply(self) -> Result<PathBuf> {
        if !self.had_store {
            // The live file could not be opened, so there was no connection to vacuum. Keep the
            // unopenable file and its sidecars beside the backups rather than deleting them.
            move_aside(&self.live, &self.pre_restore)?;
            for suffix in ["-wal", "-shm"] {
                let from = sidecar(&self.live, suffix);
                if from.exists() {
                    let to = sidecar(&self.pre_restore, suffix);
                    let _ = move_aside(&from, &to);
                }
            }
        }

        for path in [
            self.live.clone(),
            sidecar(&self.live, "-wal"),
            sidecar(&self.live, "-shm"),
        ] {
            if path.exists() {
                fs::remove_file(&path).map_err(|error| Error::Backup(error.to_string()))?;
            }
        }

        if let Err(error) = fs::rename(&self.staged, &self.live) {
            if self.had_store {
                let _ = fs::copy(&self.pre_restore, &self.live);
            } else {
                let _ = move_aside(&self.pre_restore, &self.live);
            }
            return Err(Error::Backup(error.to_string()));
        }
        Ok(self.pre_restore)
    }
}

/// Write the pre-restore copy, stage the chosen file, and validate it without touching the live files.
///
/// `store` is the open graph, or `None` when the live database could not be opened. In the second case
/// the pre-restore copy is the unopenable live file, moved aside by [`Restore::apply`].
pub fn restore_database(
    store: Option<&Store>,
    live: &Path,
    chosen: &Path,
    backups: &Path,
) -> Result<Restore> {
    if !chosen.is_file() {
        return Err(Error::Backup(format!("{} is not a file", chosen.display())));
    }
    if same_file(live, chosen) {
        return Err(Error::Backup(
            "a database cannot be restored over itself".to_string(),
        ));
    }

    fs::create_dir_all(backups).map_err(|error| Error::Backup(error.to_string()))?;
    let stamp = chrono::Local::now().format("%Y-%m-%dT%H%M%S").to_string();
    let pre_restore = backups.join(format!("pre-restore-{stamp}-{}.db", std::process::id()));

    let name = live
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| Error::Backup(format!("{} has no file name", live.display())))?;
    let staged = live.with_file_name(format!("{name}.restoring"));
    if staged.exists() {
        fs::remove_file(&staged).map_err(|error| Error::Backup(error.to_string()))?;
    }
    fs::copy(chosen, &staged).map_err(|error| Error::Backup(error.to_string()))?;

    // Check the staged copy before anything live is removed: opening it migrates and writes, so a
    // damaged file must never reach that call. A refused restore leaves no staged file behind.
    if let Err(error) = check_file(&staged) {
        remove_staged(&staged);
        let name = chosen
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| chosen.display().to_string());
        return Err(Error::BackupCheckFailed(name, error.to_string()));
    }

    // Open the copy before anything live is removed. This also migrates a backup made by an older
    // version, so the swap always installs a usable file.
    match Store::open_with_migration_backup(&staged, backups) {
        Ok(candidate) => drop(candidate),
        Err(error) => {
            remove_staged(&staged);
            return Err(Error::Backup(format!(
                "{} is not a usable database: {error}",
                chosen.display()
            )));
        }
    }

    // Only save a pre-restore copy once the chosen copy has passed its checks: a refused restore
    // changes nothing, not even the backups folder.
    if let Some(store) = store {
        store.backup_into(&pre_restore)?;
    }

    Ok(Restore {
        live: live.to_path_buf(),
        staged,
        pre_restore,
        had_store: store.is_some(),
    })
}

fn remove_staged(staged: &Path) {
    let _ = fs::remove_file(staged);
    for suffix in ["-wal", "-shm"] {
        let _ = fs::remove_file(sidecar(staged, suffix));
    }
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!("{name}{suffix}"))
}

fn move_aside(from: &Path, to: &Path) -> Result<()> {
    if !from.exists() {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|error| Error::Backup(error.to_string()))?;
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to).map_err(|error| Error::Backup(error.to_string()))?;
    fs::remove_file(from).map_err(|error| Error::Backup(error.to_string()))?;
    Ok(())
}

fn same_file(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a directory");
        dir
    }

    fn write_copy(dir: &Path, name: &str, bytes: usize) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, vec![b'x'; bytes]).expect("a copy");
        path
    }

    fn daily_name(date: NaiveDate) -> String {
        format!("lognotes-{date}.db")
    }

    fn name_of(copy: &Copy) -> String {
        copy.path
            .file_name()
            .expect("copy.path.file_name")
            .to_string_lossy()
            .into_owned()
    }

    /// Corrupt a copy's pages so `quick_check` reports damage.
    fn corrupt_copy(path: &Path) {
        let mut bytes = fs::read(path).expect("the copy's bytes");
        if bytes.len() < 164 {
            bytes = vec![b'x'; 128];
        }
        let start = 100.min(bytes.len() - 64);
        for byte in &mut bytes[start..start + 64] {
            *byte ^= 0xFF;
        }
        fs::write(path, bytes).expect("the corrupt copy");
    }

    fn failing_remover(locked: PathBuf) -> impl Fn(&Path) -> io::Result<()> {
        move |path| {
            if path == locked {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "locked"));
            }
            fs::remove_file(path)
        }
    }

    #[test]
    fn a_day_is_backed_up_once() {
        let dir = temp_dir("lognotes-backup-daily");
        let database = dir.join("lognotes.db");
        let mut store = Store::open(&database).expect("a store");
        store.ensure_page("Something").expect("a page");

        let first = daily(&store, &database, "2026-11-02").expect("a copy");
        let second = daily(&store, &database, "2026-11-02").expect("the same copy");

        assert_eq!(first.path, second.path);
        assert!(first.written_and_verified, "the first write was verified");
        assert!(
            !second.written_and_verified,
            "an existing copy is not freshly verified"
        );
        assert_eq!(copies(&dir.join("backups")).len(), 1);
        // The copy is a database in its own right.
        assert!(Store::open(&first.path).is_ok());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_manual_copy_sits_beside_the_daily_one() {
        let dir = temp_dir("lognotes-backup-manual");
        let database = dir.join("lognotes.db");
        let mut store = Store::open(&database).expect("a store");
        store.ensure_page("Something").expect("a page");

        let _ = daily(&store, &database, "2026-11-02").expect("a daily copy");
        let manual = now(&store, &database).expect("a copy now");

        let names: Vec<String> = copies(&dir.join("backups"))
            .iter()
            .map(|copy| {
                copy.path
                    .file_name()
                    .expect("copy.path.file_name")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        // The day's copy still sorts first, and the manual one is not mistaken for another day.
        assert_eq!(names[0], "lognotes-2026-11-02.db");
        assert!(manual.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / Backup retention is per kind / Daily retention
    #[test]
    fn thirty_days_of_dailies_keep_seven_daily_and_three_weekly() {
        let dir = temp_dir("lognotes-backup-prune");
        let backups = dir.join("backups");
        fs::create_dir_all(&backups).expect("a directory");
        let start = NaiveDate::from_ymd_opt(2026, 10, 1).expect("a date");
        let dates: Vec<NaiveDate> = (0..35).map(|day| start + Duration::days(day)).collect();
        for date in &dates {
            write_copy(&backups, &daily_name(*date), 1);
        }

        assert!(prune(&backups).is_empty());
        let kept = copies(&backups);
        let count = |kind: CopyKind| kept.iter().filter(|copy| copy.kind == kind).count();
        assert_eq!(count(CopyKind::Daily), DAILY_KEEP);
        assert_eq!(count(CopyKind::Weekly), WEEKLY_KEEP);
        assert_eq!(kept.len(), DAILY_KEEP + WEEKLY_KEEP);

        let names: Vec<String> = kept.iter().map(name_of).collect();
        for date in &dates[dates.len() - DAILY_KEEP..] {
            assert!(names.contains(&daily_name(*date)), "{date} stays daily");
        }
        let newest = dates.last().expect("a date");
        let older = &dates[..dates.len() - DAILY_KEEP];
        for back in 1..=(WEEKLY_KEEP as i64) {
            let week = (*newest - Duration::weeks(back)).iso_week();
            let representative = older
                .iter()
                .rfind(|date| date.iso_week() == week)
                .expect("a day in the preceding week");
            assert!(
                names.contains(&daily_name(*representative)),
                "week {week:?} keeps its newest day {representative}"
            );
        }
        assert!(
            !backups.join(daily_name(dates[0])).exists(),
            "the oldest went"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / Backup retention is per kind / Weekly representatives survive missed days
    #[test]
    fn a_weekly_representative_survives_missed_days() {
        let dir = temp_dir("lognotes-backup-sparse-weeks");
        let backups = dir.join("backups");
        fs::create_dir_all(&backups).expect("a directory");
        let dates = [
            "2026-10-27",
            "2026-10-30", // week 44
            "2026-11-03",
            "2026-11-06", // week 45
            "2026-11-10",
            "2026-11-13", // week 46
            "2026-11-16",
            "2026-11-17",
            "2026-11-18",
            "2026-11-19",
            "2026-11-20",
            "2026-11-21",
            "2026-11-22", // week 47
        ];
        for date in dates {
            write_copy(&backups, &format!("lognotes-{date}.db"), 1);
        }

        assert!(prune(&backups).is_empty());
        let names: Vec<String> = copies(&backups).iter().map(name_of).collect();
        assert_eq!(names.len(), DAILY_KEEP + WEEKLY_KEEP, "{names:?}");
        for date in &dates[6..] {
            assert!(
                names.contains(&format!("lognotes-{date}.db")),
                "{date} stays daily"
            );
        }
        for date in ["2026-10-30", "2026-11-06", "2026-11-13"] {
            assert!(
                names.contains(&format!("lognotes-{date}.db")),
                "{date} is its week's representative"
            );
        }
        for date in ["2026-10-27", "2026-11-03", "2026-11-10"] {
            assert!(
                !names.contains(&format!("lognotes-{date}.db")),
                "{date} went"
            );
        }

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / Backup retention is per kind / Byte ceiling prunes oldest daily first
    #[test]
    fn the_byte_ceiling_removes_oldest_daily_first_and_keeps_the_newest() {
        let dir = temp_dir("lognotes-backup-ceiling");
        let backups = dir.join("backups");
        fs::create_dir_all(&backups).expect("a directory");
        let paths: Vec<PathBuf> = [
            "2026-11-01",
            "2026-11-02",
            "2026-11-03",
            "2026-11-04",
            "2026-11-05",
        ]
        .iter()
        .map(|date| write_copy(&backups, &format!("lognotes-{date}.db"), 10))
        .collect();

        assert!(prune_with(&backups, 25, &remove_file).is_empty());
        assert!(folder_bytes(&backups) <= 25);
        assert!(!paths[0].exists(), "oldest daily went first");
        assert!(!paths[1].exists());
        assert!(!paths[2].exists());
        assert!(paths[3].exists());
        assert!(paths[4].exists(), "the newest daily stays");

        // Even when the newest daily copy alone exceeds the ceiling, it is never removed.
        fs::write(&paths[4], vec![b'x'; 40]).expect("a large newest copy");
        assert!(prune_with(&backups, 25, &remove_file).is_empty());
        assert!(!paths[3].exists());
        assert!(paths[4].exists(), "the newest daily is never evicted");
        assert_eq!(folder_bytes(&backups), 40);

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / Backup retention is per kind / Leftover temporary files count toward the ceiling
    #[test]
    fn leftover_temporary_files_count_toward_the_ceiling() {
        let dir = temp_dir("lognotes-backup-leftovers");
        let backups = dir.join("backups");
        fs::create_dir_all(&backups).expect("a directory");
        let first = write_copy(&backups, "lognotes-2026-11-01.db", 10);
        let second = write_copy(&backups, "lognotes-2026-11-02.db", 10);
        let third = write_copy(&backups, "lognotes-2026-11-03.db", 10);
        let leftover = write_copy(&backups, "lognotes-2026-11-04.db.tmp", 15);

        assert!(prune_with(&backups, 30, &remove_file).is_empty());
        assert!(
            leftover.exists(),
            "leftovers are counted, not classified as copies"
        );
        assert!(!first.exists());
        assert!(!second.exists());
        assert!(third.exists(), "the newest daily stays");
        assert_eq!(folder_bytes(&backups), 25);
        assert_eq!(copies(&backups).len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / Settings shows storage use / Totals match what the ceiling measures
    #[test]
    fn settings_usage_counts_copies_and_matches_the_ceiling_measure() {
        let dir = temp_dir("lognotes-backup-usage");
        let backups = dir.join("backups");
        fs::create_dir_all(&backups).expect("a directory");
        write_copy(&backups, "lognotes-2026-11-01.db", 10);
        write_copy(&backups, "lognotes-2026-11-02.db", 12);
        write_copy(&backups, "lognotes-2026-11-02T120000.db", 8);
        write_copy(&backups, "lognotes-2026-11-03.db.tmp", 7);
        write_copy(&backups, "lognotes-2026-11-02.db.old", 3);
        let (count, bytes) = usage(&backups).expect("the folder is readable");
        assert_eq!(count, copies(&backups).len() as u64);
        assert_eq!(count, 3, "copies only, not the leftovers");
        assert_eq!(
            bytes,
            folder_bytes(&backups),
            "Settings uses the same byte total the ceiling evaluates"
        );
        assert_eq!(bytes, 40);
        // A ceiling one byte below the shown total prunes a daily copy; the shown total is what fits.
        assert!(prune_with(&backups, bytes - 1, &remove_file).is_empty());
        assert!(folder_bytes(&backups) < bytes);

        // A folder path that is not a directory cannot be read.
        let blocker = dir.join("not-a-folder");
        fs::write(&blocker, b"x").expect("a blocking file");
        assert_eq!(usage(&blocker), None);
        assert_eq!(usage(&dir.join("missing")), Some((0, 0)));

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / Backup retention is per kind / A copy that cannot be removed is reported
    #[test]
    fn a_failed_removal_is_reported_and_pruning_continues() {
        let dir = temp_dir("lognotes-backup-failed-removal");
        let backups = dir.join("backups");
        fs::create_dir_all(&backups).expect("a directory");
        let locked = write_copy(&backups, "lognotes-2026-11-01.db", 10);
        let second = write_copy(&backups, "lognotes-2026-11-02.db", 10);
        let third = write_copy(&backups, "lognotes-2026-11-03.db", 10);
        let fourth = write_copy(&backups, "lognotes-2026-11-04.db", 10);
        let fifth = write_copy(&backups, "lognotes-2026-11-05.db", 10);

        let failed = prune_with(&backups, 25, &failing_remover(locked.clone()));
        assert_eq!(failed, vec![locked.clone()]);
        assert!(locked.exists(), "the stuck copy remains");
        assert!(
            !second.exists(),
            "pruning continued with other ceiling candidates"
        );
        assert!(!third.exists());
        assert!(!fourth.exists());
        assert!(fifth.exists());
        assert_eq!(folder_bytes(&backups), 20);

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / Backup retention is per kind / A copy that cannot be removed is reported
    #[test]
    fn a_failed_age_tier_removal_is_reported_and_others_are_removed() {
        let dir = temp_dir("lognotes-backup-failed-age-tier");
        let backups = dir.join("backups");
        fs::create_dir_all(&backups).expect("a directory");
        let start = NaiveDate::from_ymd_opt(2026, 10, 1).expect("a date");
        for day in 0..35 {
            write_copy(&backups, &daily_name(start + Duration::days(day)), 1);
        }
        let locked = backups.join(daily_name(start + Duration::days(4)));

        let failed = prune_with(
            &backups,
            BACKUP_CEILING_BYTES,
            &failing_remover(locked.clone()),
        );
        assert_eq!(failed, vec![locked.clone()]);
        assert!(locked.exists());
        assert_eq!(fs::read_dir(&backups).expect("the folder").count(), 11);

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / Backup retention is per kind / Manual retention is independent
    // Scenario: note-storage / Backup retention is per kind / Safety retention
    #[test]
    fn manual_and_safety_copies_have_their_own_pools() {
        let dir = temp_dir("lognotes-backup-pools");
        let backups = dir.join("backups");
        fs::create_dir_all(&backups).expect("a directory");
        for day in 1..=9 {
            fs::write(backups.join(format!("lognotes-2026-11-{day:02}.db")), b"d").expect("daily");
            fs::write(
                backups.join(format!("lognotes-2026-11-{day:02}T120000.db")),
                b"m",
            )
            .expect("manual");
        }
        for step in 1..=5 {
            fs::write(
                backups.join(format!("pre-migration-v{step}-to-v3-2026-11-02T120000.db")),
                b"p",
            )
            .expect("migration");
            fs::write(
                backups.join(format!("pre-restore-2026-11-0{step}T120000.db")),
                b"r",
            )
            .expect("restore");
        }

        prune(&backups);

        let kept = copies(&backups);
        let count = |kind: CopyKind| kept.iter().filter(|copy| copy.kind == kind).count();
        assert_eq!(count(CopyKind::Daily), DAILY_KEEP);
        assert_eq!(
            count(CopyKind::Weekly),
            2,
            "two preceding ISO weeks had copies"
        );
        assert_eq!(count(CopyKind::Manual), MANUAL_KEEP);
        assert_eq!(count(CopyKind::PreMigration), SAFETY_KEEP);
        assert_eq!(count(CopyKind::PreRestore), SAFETY_KEEP);
        // A manual burst did not take the daily history with it.
        assert!(
            kept.iter().any(|copy| copy.kind == CopyKind::Daily
                && copy.path.ends_with("lognotes-2026-11-09.db"))
        );

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / Backup retention is per kind / Manual and safety copies are protected from the ceiling
    #[test]
    fn manual_and_safety_copies_are_protected_from_the_ceiling() {
        let dir = temp_dir("lognotes-backup-protected");
        let backups = dir.join("backups");
        fs::create_dir_all(&backups).expect("a directory");
        for day in 1..=9 {
            write_copy(&backups, &format!("lognotes-2026-11-{day:02}.db"), 10);
            write_copy(
                &backups,
                &format!("lognotes-2026-11-{day:02}T120000.db"),
                10,
            );
        }
        for step in 1..=5 {
            write_copy(
                &backups,
                &format!("pre-migration-v{step}-to-v3-2026-11-02T120000.db"),
                10,
            );
            write_copy(
                &backups,
                &format!("pre-restore-2026-11-0{step}T120000.db"),
                10,
            );
        }

        assert!(prune_with(&backups, 100, &remove_file).is_empty());
        let kept = copies(&backups);
        let count = |kind: CopyKind| kept.iter().filter(|copy| copy.kind == kind).count();
        assert_eq!(count(CopyKind::Daily), 1, "only the newest daily survived");
        assert_eq!(count(CopyKind::Weekly), 0);
        assert_eq!(count(CopyKind::Manual), MANUAL_KEEP);
        assert_eq!(count(CopyKind::PreMigration), SAFETY_KEEP);
        assert_eq!(count(CopyKind::PreRestore), SAFETY_KEEP);
        assert!(
            folder_bytes(&backups) > 100,
            "protected kinds stay even when they exceed the ceiling"
        );
        assert!(backups.join("lognotes-2026-11-09.db").exists());
        assert!(
            !backups.join("lognotes-2026-11-01T120000.db").exists(),
            "manual copies still follow their count limit"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copies_are_classified_by_their_names() {
        assert_eq!(kind_of("lognotes-2026-11-02.db"), Some(CopyKind::Daily));
        assert_eq!(
            kind_of("lognotes-2026-11-02T120000.db"),
            Some(CopyKind::Manual)
        );
        assert_eq!(
            kind_of("pre-migration-v2-to-v3-2026-11-02T120000-1.db"),
            Some(CopyKind::PreMigration)
        );
        assert_eq!(
            kind_of("pre-restore-2026-11-02T120000.db"),
            Some(CopyKind::PreRestore)
        );
        assert_eq!(kind_of("something-else.db"), None);
        assert_eq!(kind_of("lognotes-2026-11-02.txt"), None);
    }

    // Scenario: note-storage / Backup rows show their kind and state / Weekly copies carry their kind
    #[test]
    fn copy_labels_come_from_the_kind() {
        assert_eq!(CopyKind::Daily.label(), "daily");
        assert_eq!(CopyKind::Weekly.label(), "weekly");
        assert_eq!(CopyKind::Manual.label(), "manual");
        assert_eq!(CopyKind::PreMigration.label(), "pre-migration");
        assert_eq!(CopyKind::PreRestore.label(), "pre-restore");
    }

    #[test]
    fn pruning_a_missing_directory_is_not_an_error() {
        prune(Path::new("/nonexistent/lognotes/backups"));
    }

    fn database(path: &Path, text: &str) -> Store {
        let mut store = Store::open(path).expect("a store");
        let day = store.ensure_journal_page("2026-11-02").expect("a day");
        store.insert_block(day, None, text).expect("a block");
        store
    }

    fn first_block(store: &Store) -> String {
        store.day("2026-11-02").expect("a day").blocks[0]
            .content
            .clone()
    }

    // Scenario: note-storage / A backup can be restored from the app / Restore from settings
    #[test]
    fn a_restore_swaps_in_the_chosen_graph_and_keeps_the_old_one() {
        let dir = temp_dir("lognotes-restore-success");
        let live = dir.join("lognotes.db");
        let chosen = dir.join("chosen.db");
        let backups = dir.join("backups");

        let current = database(&live, "current note");
        let chosen_store = database(&chosen, "restored note");
        drop(chosen_store);

        let prepared =
            restore_database(Some(&current), &live, &chosen, &backups).expect("a prepared restore");
        let pre_restore = prepared.pre_restore().to_path_buf();
        drop(current);

        let saved = prepared.apply().expect("the swap");
        assert_eq!(saved, pre_restore);

        let reopened = Store::open(&live).expect("the restored graph");
        assert_eq!(first_block(&reopened), "restored note");
        let old = Store::open(&pre_restore).expect("the pre-restore copy");
        assert_eq!(first_block(&old), "current note");

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / A backup can be restored from the app / Restore fails
    #[test]
    fn an_unusable_backup_is_refused_before_the_live_files_move() {
        let dir = temp_dir("lognotes-restore-invalid");
        let live = dir.join("lognotes.db");
        let chosen = dir.join("chosen.db");
        let backups = dir.join("backups");

        let current = database(&live, "current note");
        fs::write(&chosen, b"not a database").expect("the bad file");

        let result = restore_database(Some(&current), &live, &chosen, &backups);
        assert!(result.is_err());
        assert_eq!(first_block(&current), "current note");
        assert!(
            !live.with_file_name("lognotes.db.restoring").exists(),
            "the staged copy was cleaned up"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / A backup can be restored from the app / Restore after a failed open
    #[test]
    fn an_unopenable_live_file_is_set_aside_before_the_restore() {
        let dir = temp_dir("lognotes-restore-unopenable");
        let live = dir.join("lognotes.db");
        let chosen = dir.join("chosen.db");
        let backups = dir.join("backups");

        fs::write(&live, b"not a database").expect("the broken live file");
        let chosen_store = database(&chosen, "restored note");
        drop(chosen_store);

        let prepared =
            restore_database(None, &live, &chosen, &backups).expect("a prepared restore");
        let saved = prepared.apply().expect("the swap");

        let reopened = Store::open(&live).expect("the restored graph");
        assert_eq!(first_block(&reopened), "restored note");
        assert!(saved.exists(), "the unopenable file was kept aside");
        assert!(
            Store::open(&saved).is_err(),
            "it is still the unopenable file"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / A backup write never destroys the previous copy / Successful backup
    // Scenario: note-storage / Backups are verified before they are trusted / Daily backup passes its check
    #[test]
    fn a_daily_copy_that_passes_quick_check_prunes_normally_and_clears_a_marker() {
        let dir = temp_dir("lognotes-check-pass");
        let database = dir.join("lognotes.db");
        let mut store = Store::open(&database).expect("a store");
        store.ensure_page("Something").expect("a page");
        let backups = directory(&database);
        fs::create_dir_all(&backups).expect("the backups folder");
        CheckFailure::write(&backups, "lognotes-2026-11-01.db").expect("a marker");

        let copy = daily(&store, &database, "2026-11-02").expect("a daily copy");
        assert!(copy.written_and_verified, "the fresh copy was verified");
        assert!(check_file(&copy.path).is_ok(), "the new copy is healthy");
        assert_eq!(CheckFailure::read(&backups), None, "the marker went");
        assert_eq!(copies(&backups).len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / A failed backup check freezes pruning across restarts / Daily backup fails its check
    // Scenario: note-storage / A failed backup check freezes pruning across restarts / The freeze survives a restart
    #[test]
    fn a_failed_daily_check_freezes_pruning_across_a_fresh_prune() {
        let dir = temp_dir("lognotes-check-freeze");
        let backups = dir.join("backups");
        fs::create_dir_all(&backups).expect("the backups folder");
        let start = NaiveDate::from_ymd_opt(2026, 10, 1).expect("a date");
        let paths: Vec<PathBuf> = (0..35)
            .map(|day| write_copy(&backups, &daily_name(start + Duration::days(day)), 10))
            .collect();
        let failed = paths.last().expect("today's copy").clone();
        corrupt_copy(&failed);
        assert!(
            check_file(&failed).is_err(),
            "the damaged copy does not pass quick_check"
        );

        assert!(
            !verify_copy(&backups, &failed),
            "the failed check is detected"
        );
        assert_eq!(
            CheckFailure::read(&backups),
            Some(CheckFailure {
                copy: daily_name(start + Duration::days(34)),
            }),
            "the marker names the failed copy"
        );
        assert!(
            prune(&backups).is_empty(),
            "pruning removes nothing while the warning stands"
        );
        assert_eq!(copies(&backups).len(), 35, "every older copy survived");
        assert!(
            copies(&backups)
                .iter()
                .any(|copy| copy.path == failed && copy.failed_check),
            "the failed copy is listed as failed check"
        );

        // A fresh prune in a new process reads the same marker from disk.
        assert!(CheckFailure::read(&backups).is_some());
        assert!(prune(&backups).is_empty());
        assert_eq!(copies(&backups).len(), 35);

        // Writing a new backup still happens while the freeze stands, and an unchecked copy
        // cannot lift it.
        let database = dir.join("lognotes.db");
        let mut store = Store::open(&database).expect("a store");
        store.ensure_page("Something").expect("a page");
        let fresh = backups.join("lognotes-2026-11-05T120000.db");
        store.backup_into(&fresh).expect("a fresh backup");
        assert!(fresh.exists(), "backups keep being written");
        assert_eq!(
            CheckFailure::read(&backups),
            Some(CheckFailure {
                copy: daily_name(start + Duration::days(34)),
            }),
            "an unchecked copy cannot clear the marker"
        );
        assert!(prune(&backups).is_empty());
        assert_eq!(
            copies(&backups).len(),
            36,
            "the freeze still holds after an unchecked copy"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / Backups are verified before they are trusted / Daily backup passes its check
    // Scenario: note-storage / A failed backup check freezes pruning across restarts / A later good backup lifts the freeze
    // Scenario: note-storage / Backup rows show their kind and state / A copy that failed its check is marked
    #[test]
    fn a_later_passing_daily_copy_lifts_the_freeze_and_keeps_the_failed_copy_listed() {
        let dir = temp_dir("lognotes-check-lift");
        let database = dir.join("lognotes.db");
        let backups = directory(&database);
        fs::create_dir_all(&backups).expect("the backups folder");
        let start = NaiveDate::from_ymd_opt(2026, 10, 1).expect("a date");
        for day in 0..35 {
            write_copy(&backups, &daily_name(start + Duration::days(day)), 10);
        }
        let failed = backups.join(daily_name(start + Duration::days(34)));
        corrupt_copy(&failed);
        assert!(
            !verify_copy(&backups, &failed),
            "the failed check is detected"
        );
        assert!(CheckFailure::read(&backups).is_some());
        assert!(prune(&backups).is_empty());

        let mut store = Store::open(&database).expect("a store");
        store.ensure_page("Something").expect("a page");
        let good = daily(&store, &database, "2026-11-06").expect("a passing daily copy");
        assert!(good.written_and_verified, "the fresh copy passed its check");
        assert!(check_file(&good.path).is_ok());
        assert_eq!(CheckFailure::read(&backups), None, "the freeze lifted");
        assert!(failed.exists(), "the failed copy was not deleted");
        let kept = copies(&backups);
        assert!(
            kept.iter()
                .any(|copy| copy.path == failed && copy.failed_check)
        );
        assert!(copies(&backups).len() < 35, "older copies are pruned again");

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / A failed backup check freezes pruning across restarts / A later good backup lifts the freeze
    #[test]
    fn an_unchecked_daily_copy_does_not_clear_the_freeze() {
        let dir = temp_dir("lognotes-check-unchecked");
        let database = dir.join("lognotes.db");
        let backups = directory(&database);
        fs::create_dir_all(&backups).expect("the backups folder");
        let mut store = Store::open(&database).expect("a store");
        store.ensure_page("Something").expect("a page");
        let today = daily(&store, &database, "2026-11-02").expect("today's copy");
        assert!(check_file(&today.path).is_ok());
        CheckFailure::write(&backups, "lognotes-2026-11-01.db").expect("a marker");
        write_copy(&backups, "lognotes-2026-11-01.db", 10);

        let same = daily(&store, &database, "2026-11-02").expect("the same copy");
        assert_eq!(same.path, today.path);
        assert!(!same.written_and_verified);
        assert!(
            CheckFailure::read(&backups).is_some(),
            "an existing, unchecked copy cannot clear the marker"
        );
        assert!(
            backups.join("lognotes-2026-11-01.db").exists(),
            "pruning stayed frozen"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / A failed backup check freezes pruning across restarts / A later good backup lifts the freeze
    #[test]
    fn a_passing_fresh_backup_lifts_the_freeze() {
        let dir = temp_dir("lognotes-check-now");
        let database = dir.join("lognotes.db");
        let mut store = Store::open(&database).expect("a store");
        store.ensure_page("Something").expect("a page");
        let backups = directory(&database);
        fs::create_dir_all(&backups).expect("the backups folder");
        let failed = write_copy(&backups, "lognotes-2026-11-01.db", 10);
        CheckFailure::write(&backups, "lognotes-2026-11-01.db").expect("a marker");
        record_failed_copy(&backups, "lognotes-2026-11-01.db");
        assert!(prune(&backups).is_empty());
        assert!(failed.exists(), "the freeze held");

        let fresh = now(&store, &database).expect("a fresh backup");
        assert!(check_file(&fresh).is_ok(), "the fresh copy passed");
        assert_eq!(CheckFailure::read(&backups), None, "the freeze lifted");
        let kept = copies(&backups);
        assert!(
            kept.iter()
                .any(|copy| copy.path == failed && copy.failed_check),
            "the failed copy stays marked"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_failure_marker_and_failed_copy_list_parse_from_disk() {
        let dir = temp_dir("lognotes-check-marker");
        assert_eq!(CheckFailure::read(&dir), None);
        assert!(failed_copies(&dir).is_empty());

        CheckFailure::write(&dir, "lognotes-2026-11-02.db").expect("a marker");
        record_failed_copy(&dir, "lognotes-2026-11-02.db");
        record_failed_copy(&dir, "lognotes-2026-11-03.db");
        record_failed_copy(&dir, "lognotes-2026-11-03.db");
        assert_eq!(
            CheckFailure::read(&dir),
            Some(CheckFailure {
                copy: "lognotes-2026-11-02.db".to_string(),
            })
        );
        assert_eq!(
            failed_copies(&dir),
            vec!["lognotes-2026-11-02.db", "lognotes-2026-11-03.db"]
        );

        CheckFailure::clear(&dir);
        assert_eq!(CheckFailure::read(&dir), None);
        assert_eq!(
            failed_copies(&dir).len(),
            2,
            "the evidence outlives the freeze"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / A backup can be restored from the app / Restore fails
    // Scenario: note-storage / Backups are verified before they are trusted / Restore checks before touching live files
    // Scenario: note-storage / Backups are verified before they are trusted / Restore of a corrupt backup
    #[test]
    fn a_restore_refuses_a_corrupt_copy_and_leaves_live_files_untouched() {
        let dir = temp_dir("lognotes-check-restore");
        let live = dir.join("lognotes.db");
        let chosen = dir.join("chosen.db");
        let backups = dir.join("backups");

        let current = database(&live, "current note");
        let chosen_store = database(&chosen, "restored note");
        drop(chosen_store);
        corrupt_copy(&chosen);
        assert!(check_file(&chosen).is_err(), "the chosen copy is damaged");
        fs::write(dir.join("lognotes.db-wal"), b"sidecar untouched").expect("a sidecar");

        let result = restore_database(Some(&current), &live, &chosen, &backups);
        let error = result.expect_err("a refused restore");
        assert!(
            error.to_string().contains("nothing has changed"),
            "the error says nothing changed: {error}"
        );
        assert!(
            matches!(error, Error::BackupCheckFailed(..)),
            "the refusal is a check failure: {error:?}"
        );
        assert_eq!(
            first_block(&current),
            "current note",
            "the live graph is intact"
        );
        assert_eq!(
            fs::read(dir.join("lognotes.db-wal")).expect("the sidecar"),
            b"sidecar untouched"
        );
        assert!(
            !live.with_file_name("lognotes.db.restoring").exists(),
            "the staged copy was deleted"
        );
        assert!(chosen.exists(), "the chosen corrupt copy is kept");
        assert_eq!(
            fs::read_dir(&backups).expect("the backups folder").count(),
            0,
            "a refused restore changes nothing, not even the backups folder"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    /// A PNG header padded so one stored asset spans many pages.
    fn padded_png(tag: u8, padding: usize) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&10u32.to_be_bytes());
        bytes.extend_from_slice(&10u32.to_be_bytes());
        bytes.extend_from_slice(&[8, 2, 0, 0, 0, tag]);
        bytes.resize(bytes.len() + padding, tag);
        bytes
    }

    /// A database whose bulk assets were deleted and swept, leaving the freelist above one fifth.
    fn bloated_store(name: &str) -> (PathBuf, PathBuf, Store) {
        let dir = temp_dir(name);
        let database = dir.join("lognotes.db");
        {
            let mut store = Store::open(&database).expect("a store");
            store.ensure_page("Kept").expect("a kept page");
            let bulk = store.ensure_page("Bulk").expect("a bulk page");
            for index in 0..24u8 {
                let block = store.insert_block(bulk, None, "").expect("a block");
                store
                    .attach_image(block, 0, &padded_png(index, 250_000), "bulk")
                    .expect("an asset");
                store.delete_block(block).expect("delete");
            }
        }
        let store = Store::open(&database).expect("reopen");
        let freelist = store.freelist_count().expect("freelist");
        let pages = store.page_count().expect("pages");
        assert!(
            Store::should_vacuum(freelist, pages),
            "the fixture has a large freelist: {freelist}/{pages}"
        );
        (dir, database, store)
    }

    // Scenario: note-storage / The database file shrinks after deletions / Deleting many assets shrinks the file after restart
    #[test]
    fn a_verified_daily_backup_vacuums_the_live_file() {
        let (dir, database, mut store) = bloated_store("lognotes-vacuum-verified");
        let before = fs::metadata(&database).expect("metadata").len();

        let copy = daily_and_vacuum(&mut store, &database, "2026-12-28").expect("a daily copy");
        assert!(check_file(&copy).is_ok(), "the backup passed its check");
        let after = fs::metadata(&database).expect("metadata").len();
        assert!(after < before, "the live file shrank: {after} < {before}");
        let freelist = store.freelist_count().expect("freelist");
        let pages = store.page_count().expect("pages");
        assert!(
            !Store::should_vacuum(freelist, pages),
            "the freelist was reclaimed: {freelist}/{pages}"
        );

        drop(store);
        let reopened = Store::open(&database).expect("reopen");
        assert!(reopened.page_by_name("Kept").expect("lookup").is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / The database file shrinks after deletions / No vacuum after a failed backup
    #[test]
    fn no_vacuum_when_the_backup_was_not_written() {
        let (dir, database, mut store) = bloated_store("lognotes-vacuum-no-backup");
        let before = fs::metadata(&database).expect("metadata").len();
        // A file where the backups folder should be makes the daily copy fail to write.
        fs::write(directory(&database), b"not a folder").expect("the blocker");

        assert!(
            daily_and_vacuum(&mut store, &database, "2026-12-28").is_none(),
            "the backup could not be written"
        );
        let after = fs::metadata(&database).expect("metadata").len();
        assert_eq!(after, before, "the live file was not rewritten");
        let freelist = store.freelist_count().expect("freelist");
        let pages = store.page_count().expect("pages");
        assert!(
            Store::should_vacuum(freelist, pages),
            "the freelist was left alone"
        );
        drop(store);
        let _ = fs::remove_dir_all(&dir);
    }

    // Scenario: note-storage / The database file shrinks after deletions / No vacuum after a failed backup
    #[test]
    fn no_vacuum_when_the_backup_is_unverified_or_frozen() {
        let (dir, database, mut store) = bloated_store("lognotes-vacuum-unverified");
        let backups = directory(&database);
        fs::create_dir_all(&backups).expect("the backups folder");
        let existing = backups.join("lognotes-2026-12-28.db");
        fs::write(&existing, b"not a database").expect("a damaged existing copy");
        CheckFailure::write(&backups, "lognotes-2026-12-28.db").expect("a failure marker");
        let before = fs::metadata(&database).expect("metadata").len();

        let copy =
            daily_and_vacuum(&mut store, &database, "2026-12-28").expect("the existing copy");
        assert_eq!(copy, existing);
        assert_eq!(
            CheckFailure::read(&backups),
            Some(CheckFailure {
                copy: "lognotes-2026-12-28.db".to_string(),
            }),
            "the freeze still stands"
        );
        let after = fs::metadata(&database).expect("metadata").len();
        assert_eq!(
            after, before,
            "an unverified backup leaves the file untouched"
        );
        let freelist = store.freelist_count().expect("freelist");
        let pages = store.page_count().expect("pages");
        assert!(
            Store::should_vacuum(freelist, pages),
            "the freelist was not reclaimed"
        );
        drop(store);
        let _ = fs::remove_dir_all(&dir);
    }
}
