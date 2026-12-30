//! Backup manifest and local backup history

use crate::config::Environment;
use crate::error::{BackupError, Result};
use jiff::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::time::Duration;

pub const MANIFEST_VERSION: u32 = 2;
pub const MANIFEST_FILE: &str = "manifest.json";
pub const SUMMARY_FILE: &str = "summary.json";
/// Reason prefix for files that were not attempted (interruption, aborted transfer)
pub const NOT_TRANSFERRED: &str = "not transferred";
/// Number of failed/skipped entries kept in summaries (the full lists stay in the manifest)
const SUMMARY_ISSUES: usize = 100;

/// Status of a backup operation
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackupStatus {
    InProgress,
    Completed,
    CompletedWithErrors,
    Failed,
}

impl BackupStatus {
    pub fn icon(self) -> &'static str {
        match self {
            Self::Completed => "✅",
            Self::CompletedWithErrors => "⚠️",
            Self::Failed => "❌",
            Self::InProgress => "⏳",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::CompletedWithErrors => "completed with errors",
            Self::Failed => "failed",
            Self::InProgress => "in progress (or interrupted)",
        }
    }

    /// True if the backup contains usable data
    pub fn is_usable(self) -> bool {
        matches!(self, Self::Completed | Self::CompletedWithErrors)
    }
}

/// Information about a single backed-up file
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileInfo {
    pub size: u64,
    pub sha256: String,
    /// Modification time (seconds since the Unix epoch)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime: Option<i64>,
    /// Unix permission bits
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u32>,
    /// Name of the backup holding the file bytes (incremental backups reuse the
    /// unchanged files of an earlier backup); None = this backup's own data directory
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

/// A file that was skipped or could not be transferred
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileIssue {
    pub path: String,
    pub reason: String,
}

/// Everything known about one backup. Stored on the NAS as `<backup>/manifest.json`
/// (with `summary.json`, the same document without the file lists).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    pub version: u32,
    pub backup_id: String,
    /// Directory name of the backup (`YYYYMMDD_HHMMSS`)
    pub name: String,
    /// Directory of the backup, relative to the share root
    pub backup_path: String,
    /// `//host/share`
    pub server: String,
    pub hostname: String,
    pub sources: Vec<String>,
    pub status: BackupStatus,
    pub started_at: Timestamp,
    #[serde(default)]
    pub finished_at: Option<Timestamp>,
    pub file_count: u64,
    pub total_size: u64,
    #[serde(default)]
    pub failed_count: u64,
    #[serde(default)]
    pub skipped_count: u64,
    #[serde(default)]
    pub failed: Vec<FileIssue>,
    #[serde(default)]
    pub skipped: Vec<FileIssue>,
    /// Absolute local path -> file information
    #[serde(default)]
    pub files: BTreeMap<String, FileInfo>,
    /// Number of symbolic links recorded (kept in summaries, unlike `links`)
    #[serde(default)]
    pub link_count: u64,
    /// Absolute local path of each symbolic link -> its target. Links are not uploaded:
    /// restore recreates them from this list. Absent from manifests older than links.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub links: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Backup of specific paths given on the command line (not the configured sources)
    #[serde(default)]
    pub partial: bool,
    /// The presence and size of every saved file was checked on the NAS after the upload
    #[serde(default)]
    pub verified: bool,
    /// Previous backup this one reuses unchanged files from (incremental backups)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Files actually transferred during this run (incremental: fewer than file_count)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transferred_count: Option<u64>,
    /// Bytes actually transferred during this run (incremental: less than total_size)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transferred_size: Option<u64>,
}

/// Characters that are valid in Linux file names but rejected by SMB servers are mapped to
/// the private-use characters used by macOS and Samba's `vfs_catia` (e.g. `:` -> U+F022),
/// so that names such as GNOME screenshots (`Screenshot 12:34:56.png`) can be backed up.
/// The manifest always keeps the original name.
pub fn encode_remote_name(path: &str) -> String {
    path.chars()
        .map(|c| match c {
            '*' => '\u{F021}',
            ':' => '\u{F022}',
            '<' => '\u{F023}',
            '>' => '\u{F024}',
            '?' => '\u{F025}',
            '|' => '\u{F027}',
            c => c,
        })
        .collect()
}

/// Issues grouped by reason (the text before the first `:`), most frequent first
pub fn issues_by_reason(issues: &[FileIssue]) -> Vec<(String, usize)> {
    let mut counts = BTreeMap::<&str, usize>::new();
    for issue in issues {
        let reason = issue.reason.split(':').next().unwrap_or(&issue.reason);
        *counts.entry(reason).or_default() += 1;
    }
    let mut grouped: Vec<(String, usize)> = counts
        .into_iter()
        .map(|(r, n)| (r.to_string(), n))
        .collect();
    grouped.sort_by_key(|g| std::cmp::Reverse(g.1));
    grouped
}

/// Name of a new backup directory
pub fn new_backup_name(now: Timestamp) -> String {
    now.to_zoned_datetime(TimeZone::system())
        .strftime("%Y%m%d_%H%M%S")
        .to_string()
}

/// True for directory names produced by [`new_backup_name`]
pub fn is_backup_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 15
        && b[8] == b'_'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 8 || c.is_ascii_digit())
}

/// True for clean absolute paths: leading `/`, no empty, `.` or `..` component.
/// Manifest keys and link paths must satisfy this so that a manifest downloaded
/// from the NAS cannot make a restore write outside of its target.
pub fn is_clean_absolute_path(path: &str) -> bool {
    path.strip_prefix('/').is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .split('/')
                .all(|c| !c.is_empty() && c != "." && c != "..")
    })
}

impl BackupManifest {
    pub fn new(name: String, backup_path: String, server: String, sources: Vec<String>) -> Self {
        Self {
            version: MANIFEST_VERSION,
            backup_id: uuid::Uuid::new_v4().to_string(),
            name,
            backup_path,
            server,
            hostname: nix::unistd::gethostname()
                .map(|h| h.to_string_lossy().into_owned())
                .unwrap_or_default(),
            sources,
            status: BackupStatus::InProgress,
            started_at: Timestamp::now(),
            finished_at: None,
            file_count: 0,
            total_size: 0,
            failed_count: 0,
            skipped_count: 0,
            failed: Vec::new(),
            skipped: Vec::new(),
            files: BTreeMap::new(),
            link_count: 0,
            links: BTreeMap::new(),
            notes: None,
            partial: false,
            verified: false,
            base: None,
            transferred_count: None,
            transferred_size: None,
        }
    }

    /// Remote directory holding the files
    pub fn data_dir(&self) -> String {
        format!("{}/data", self.backup_path)
    }

    /// Share directory holding the backups (`backup_path` without the backup name)
    fn share_dir(&self) -> &str {
        self.backup_path
            .rsplit_once('/')
            .map_or("", |(base, _)| base)
    }

    /// Remote path of a file from its manifest key (absolute local path).
    /// Unchanged files of an incremental backup live in the data directory of the
    /// backup named by their `origin`; files unknown to the manifest (upload items
    /// built before the outcomes are recorded) resolve to this backup's own directory.
    pub fn remote_path(&self, key: &str) -> String {
        let encoded = encode_remote_name(key.trim_start_matches('/'));
        match self.files.get(key).and_then(|info| info.origin.as_deref()) {
            Some(origin) => format!("{}/{origin}/data/{encoded}", self.share_dir()),
            None => format!("{}/data/{encoded}", self.backup_path),
        }
    }

    /// Remote data directories holding this manifest's file bytes (own directory plus
    /// the origin directories of an incremental backup), for recursive listings
    pub fn data_dirs(&self) -> Vec<String> {
        let mut dirs = std::collections::BTreeSet::new();
        dirs.insert(self.data_dir());
        for info in self.files.values() {
            if let Some(origin) = &info.origin {
                dirs.insert(format!("{}/{origin}/data", self.share_dir()));
            }
        }
        dirs.into_iter().collect()
    }

    /// Check that a manifest downloaded from the NAS stays inside the expected
    /// backup directory. A compromised NAS must not make us read or write
    /// outside of it: `quote()` stops quotes but not `../`, and `origin` is
    /// interpolated into remote paths as-is.
    pub fn validate_within(&self, base: &str) -> Result<()> {
        if !is_backup_name(&self.name) {
            return Err(BackupError::InvalidManifest(format!(
                "`{}` is not a backup name",
                self.name
            )));
        }
        if self.backup_path != format!("{base}/{}", self.name) {
            return Err(BackupError::InvalidManifest(format!(
                "backup_path `{}` is outside `{base}`",
                self.backup_path
            )));
        }
        if let Some(base_name) = &self.base
            && !is_backup_name(base_name)
        {
            return Err(BackupError::InvalidManifest(format!(
                "unsafe base backup `{base_name}`"
            )));
        }
        for (key, info) in &self.files {
            if !is_clean_absolute_path(key) {
                return Err(BackupError::InvalidManifest(format!(
                    "unsafe file key `{key}`"
                )));
            }
            if let Some(origin) = &info.origin
                && !is_backup_name(origin)
            {
                return Err(BackupError::InvalidManifest(format!(
                    "unsafe origin `{origin}`"
                )));
            }
        }
        for key in self.links.keys() {
            if !is_clean_absolute_path(key) {
                return Err(BackupError::InvalidManifest(format!(
                    "unsafe link key `{key}`"
                )));
            }
        }
        Ok(())
    }

    pub fn add_file(&mut self, key: String, info: FileInfo) {
        self.file_count += 1;
        self.total_size += info.size;
        self.files.insert(key, info);
    }

    pub fn add_links(&mut self, links: BTreeMap<String, String>) {
        self.link_count = links.len() as u64;
        self.links = links;
    }

    pub fn add_failure(&mut self, path: String, reason: String) {
        self.failed_count += 1;
        self.failed.push(FileIssue { path, reason });
    }

    /// Move a file from the backed-up list to the failures (e.g. failed verification)
    pub fn reject(&mut self, key: &str, reason: String) {
        if let Some(info) = self.files.remove(key) {
            self.file_count -= 1;
            self.total_size -= info.size;
            self.add_failure(key.to_string(), reason);
        }
    }

    /// Set the final status from transfer results and skipped sources or files.
    pub fn finish(&mut self) {
        self.finished_at = Some(Timestamp::now());
        self.status = match (self.failed_count, self.skipped_count, self.file_count) {
            (0, 0, _) => BackupStatus::Completed,
            (_, _, 0) => BackupStatus::Failed,
            _ => BackupStatus::CompletedWithErrors,
        };
    }

    pub fn fail(&mut self, reason: impl Into<String>) {
        self.status = BackupStatus::Failed;
        self.finished_at = Some(Timestamp::now());
        self.notes = Some(reason.into());
    }

    pub fn duration(&self) -> Option<Duration> {
        Duration::try_from(self.finished_at? - self.started_at).ok()
    }

    /// Average throughput in bytes per second
    pub fn throughput(&self) -> Option<f64> {
        let secs = self.duration()?.as_secs_f64();
        (secs > 0.0).then_some(self.total_size as f64 / secs)
    }

    /// Same document without the file list, with truncated issue lists
    pub fn summary(&self) -> Self {
        Self {
            files: BTreeMap::new(),
            links: BTreeMap::new(),
            failed: self.failed.iter().take(SUMMARY_ISSUES).cloned().collect(),
            skipped: self.skipped.iter().take(SUMMARY_ISSUES).cloned().collect(),
            ..self.clone()
        }
    }
}

/// Summaries of the backups made from this computer
/// (`~/.local/share/heelonbackup/history`, or `.heelonbackup/history` in development)
pub struct LocalHistory {
    dir: PathBuf,
}

impl LocalHistory {
    pub fn open() -> Self {
        Self {
            dir: Environment::detect().history_dir(),
        }
    }

    #[cfg(test)]
    pub(crate) fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn save(&self, manifest: &BackupManifest) -> Result<()> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)
            .map_err(|e| BackupError::io(format!("cannot create {}", self.dir.display()), e))?;
        let path = self.dir.join(format!("{}.json", manifest.name));
        let tmp = path.with_extension("json.tmp");
        let content = serde_json::to_vec_pretty(&manifest.summary())?;
        fs::write(&tmp, content)
            .and_then(|()| fs::rename(&tmp, &path))
            .map_err(|e| BackupError::io(format!("cannot write {}", path.display()), e))
    }

    pub fn remove(&self, name: &str) {
        let _ = fs::remove_file(self.dir.join(format!("{name}.json")));
    }

    /// List only regular backup summary files; never traverse links or unrelated files.
    pub(crate) fn cleanup_candidates(&self) -> Result<Vec<PathBuf>> {
        let metadata = match fs::symlink_metadata(&self.dir) {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(BackupError::io("cannot inspect local history directory", e)),
        };
        if !metadata.is_dir() {
            return Err(BackupError::InvalidPath(
                "local history must be a directory, not a symbolic link".into(),
            ));
        }
        let mut files = Vec::new();
        for entry in
            fs::read_dir(&self.dir).map_err(|e| BackupError::io("cannot list local history", e))?
        {
            let entry = entry.map_err(|e| BackupError::io("cannot read local history entry", e))?;
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "json")
                && path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .is_some_and(is_backup_name)
                && entry
                    .file_type()
                    .map_err(|e| BackupError::io("cannot inspect history entry", e))?
                    .is_file()
            {
                files.push(path);
            }
        }
        files.sort();
        Ok(files)
    }

    /// Delete the exact previewed set, refusing a changed inventory.
    pub(crate) fn clear_previewed(&self, files: &[PathBuf]) -> Result<()> {
        if self.cleanup_candidates()? != files {
            return Err(BackupError::InvalidPath(
                "local history changed; preview it again before clearing".into(),
            ));
        }
        for path in files {
            fs::remove_file(path).map_err(|e| {
                BackupError::io(
                    format!(
                        "cannot remove local history summary {} (cleanup may be partial)",
                        path.display()
                    ),
                    e,
                )
            })?;
        }
        Ok(())
    }

    /// All summaries, newest first (unreadable files are ignored)
    pub fn load_all(&self) -> Vec<BackupManifest> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut manifests: Vec<BackupManifest> = entries
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|ext| ext == "json"))
            .filter_map(|e| fs::read(e.path()).ok())
            .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
            .collect();
        manifests.sort_by_key(|m| std::cmp::Reverse(m.started_at));
        manifests
    }

    /// Average throughput of the most recent meaningful backup, used for time estimates
    pub fn measured_rate(&self) -> Option<f64> {
        self.load_all()
            .into_iter()
            .filter(|m| m.status.is_usable() && m.total_size >= 8 * 1024 * 1024)
            .filter(|m| m.duration().is_some_and(|d| d.as_secs() >= 1))
            .find_map(|m| m.throughput())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(size: u64) -> FileInfo {
        FileInfo {
            size,
            sha256: "00".into(),
            mtime: None,
            mode: None,
            origin: None,
        }
    }

    #[test]
    fn cleanup_preserves_unrelated_files_links_and_directories() {
        let dir = tempfile::tempdir().unwrap();
        let history = LocalHistory::at(dir.path().join("history"));
        fs::create_dir_all(&history.dir).unwrap();
        let summary = history.dir.join("20261106_120000.json");
        fs::write(&summary, b"even an unreadable JSON summary can be cleared").unwrap();
        fs::write(history.dir.join("config.json"), b"keep").unwrap();
        fs::write(history.dir.join("20261106_120001.json.tmp"), b"keep").unwrap();
        fs::create_dir(history.dir.join("20261106_120002.json")).unwrap();
        let outside = dir.path().join("outside");
        fs::write(&outside, b"keep outside").unwrap();
        std::os::unix::fs::symlink(&outside, history.dir.join("20261106_120003.json")).unwrap();
        let files = history.cleanup_candidates().unwrap();
        assert_eq!(files, vec![summary.clone()]);
        history.clear_previewed(&files).unwrap();
        assert!(!summary.exists());
        assert_eq!(fs::read(outside).unwrap(), b"keep outside");
        assert_eq!(fs::read_dir(&history.dir).unwrap().count(), 4);
    }

    #[test]
    fn cleanup_refuses_changed_inventory_and_symlink_root() {
        let dir = tempfile::tempdir().unwrap();
        let history = LocalHistory::at(dir.path().join("history"));
        assert!(history.cleanup_candidates().unwrap().is_empty());
        fs::create_dir(&history.dir).unwrap();
        fs::write(history.dir.join("20261106_120000.json"), b"old").unwrap();
        let preview = history.cleanup_candidates().unwrap();
        fs::write(history.dir.join("20261106_120001.json"), b"new").unwrap();
        assert!(history.clear_previewed(&preview).is_err());
        assert_eq!(fs::read_dir(&history.dir).unwrap().count(), 2);
        let alias = LocalHistory::at(dir.path().join("alias"));
        std::os::unix::fs::symlink(&history.dir, &alias.dir).unwrap();
        assert!(alias.cleanup_candidates().is_err());
    }

    #[test]
    fn backup_names() {
        let name = new_backup_name(Timestamp::now());
        assert!(is_backup_name(&name));
        assert!(!is_backup_name("2024_backup"));
        assert!(!is_backup_name("20241007-143022"));
        assert!(!is_backup_name("summary.json"));
    }

    #[test]
    fn status_from_results() {
        let mut m = BackupManifest::new("n".into(), "b/n".into(), "//h/s".into(), vec![]);
        m.add_file("/a".into(), info(10));
        m.finish();
        assert_eq!(m.status, BackupStatus::Completed);
        m.add_failure("/b".into(), "denied".into());
        m.finish();
        assert_eq!(m.status, BackupStatus::CompletedWithErrors);
        assert_eq!(m.total_size, 10);
        assert_eq!(m.remote_path("/home/u/x y"), "b/n/data/home/u/x y");
        assert_eq!(
            m.remote_path("/a/b 12:34?.png"),
            "b/n/data/a/b 12\u{F022}34\u{F025}.png"
        );

        let mut empty = BackupManifest::new("n".into(), "b/n".into(), "//h/s".into(), vec![]);
        empty.add_failure("/b".into(), "denied".into());
        empty.finish();
        assert_eq!(empty.status, BackupStatus::Failed);

        let mut skipped = BackupManifest::new("n".into(), "b/n".into(), "//h/s".into(), vec![]);
        skipped.add_file("/a".into(), info(10));
        skipped.skipped_count = 1;
        skipped.finish();
        assert_eq!(skipped.status, BackupStatus::CompletedWithErrors);
        skipped.file_count = 0;
        skipped.finish();
        assert_eq!(skipped.status, BackupStatus::Failed);
    }

    #[test]
    fn incremental_origins_resolve_to_the_base_backup_data() {
        let mut base = BackupManifest::new(
            "20260101_120000".into(),
            "b/20260101_120000".into(),
            "//h/s".into(),
            vec![],
        );
        base.add_file("/a".into(), info(10));
        base.finish();

        let mut inc = BackupManifest::new(
            "20260102_120000".into(),
            "b/20260102_120000".into(),
            "//h/s".into(),
            vec![],
        );
        inc.base = Some("20260101_120000".into());
        // unchanged file: the bytes stay in the base backup
        let mut reused = info(10);
        reused.origin = Some("20260101_120000".into());
        inc.add_file("/a".into(), reused);
        // changed file: uploaded in this backup
        inc.add_file("/b".into(), info(20));
        inc.transferred_count = Some(1);
        inc.transferred_size = Some(20);

        assert_eq!(inc.remote_path("/a"), "b/20260101_120000/data/a");
        assert_eq!(inc.remote_path("/b"), "b/20260102_120000/data/b");
        // keys unknown to the manifest (upload items) resolve to the own directory
        assert_eq!(inc.remote_path("/c"), "b/20260102_120000/data/c");
        assert_eq!(
            inc.data_dirs(),
            vec![
                "b/20260101_120000/data".to_string(),
                "b/20260102_120000/data".to_string()
            ]
        );

        // the new fields survive into summaries (retention needs `base`)
        let summary = serde_json::to_value(inc.summary()).unwrap();
        assert_eq!(summary["base"], "20260101_120000");
        assert_eq!(summary["transferred_count"], 1);
        assert_eq!(summary["files"], serde_json::json!({}));

        // manifests written before incremental backups still load
        let legacy: BackupManifest =
            serde_json::from_value(serde_json::to_value(&base).unwrap()).unwrap();
        assert_eq!(legacy.base, None);
        assert_eq!(legacy.transferred_count, None);
        assert_eq!(legacy.transferred_size, None);
    }

    #[test]
    fn links_stay_in_the_manifest_and_only_their_count_in_summaries() {
        let mut m = BackupManifest::new("n".into(), "b/n".into(), "//h/s".into(), vec![]);
        m.add_links(BTreeMap::from([("/a/link".into(), "target".into())]));
        let full = serde_json::to_value(&m).unwrap();
        assert_eq!(full["links"]["/a/link"], "target");
        assert_eq!(full["link_count"], 1);
        let summary = serde_json::to_value(m.summary()).unwrap();
        assert!(summary.get("links").is_none());
        assert_eq!(summary["link_count"], 1);

        // manifests written before links were recorded still load
        let mut legacy = full;
        legacy.as_object_mut().unwrap().remove("links");
        legacy.as_object_mut().unwrap().remove("link_count");
        let legacy: BackupManifest = serde_json::from_value(legacy).unwrap();
        assert!(legacy.links.is_empty());
        assert_eq!(legacy.link_count, 0);
    }

    #[test]
    fn history_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let history = LocalHistory::at(dir.path().join("history"));
        let mut m = BackupManifest::new(
            "20260101_120000".into(),
            "b/20260101_120000".into(),
            "//h/s".into(),
            vec![],
        );
        m.add_file("/a".into(), info(5));
        m.finish();
        history.save(&m).unwrap();

        let all = history.load_all();
        assert_eq!(all.len(), 1);
        assert!(
            all[0].files.is_empty(),
            "summaries must not contain the file list"
        );
        assert_eq!(all[0].total_size, 5);

        history.remove("20260101_120000");
        assert!(history.load_all().is_empty());
    }

    #[test]
    fn legacy_manifest_timestamps_preserve_instants_and_duration() {
        let mut json = serde_json::to_value(BackupManifest::new(
            "20261025_023000".into(),
            "b/20261025_023000".into(),
            "//h/s".into(),
            vec![],
        ))
        .unwrap();
        json["started_at"] = "2026-10-25T02:30:00.123456789+02:00".into();
        json["finished_at"] = "2026-10-25T02:30:01.123456789+01:00".into();

        let manifest: BackupManifest = serde_json::from_value(json).unwrap();
        assert_eq!(
            manifest.started_at,
            "2026-10-25T00:30:00.123456789Z"
                .parse::<Timestamp>()
                .unwrap()
        );
        assert_eq!(manifest.duration(), Some(Duration::from_secs(3601)));

        let written = serde_json::to_value(&manifest).unwrap();
        assert_eq!(written["started_at"], "2026-10-25T00:30:00.123456789Z");
        assert_eq!(written["finished_at"], "2026-10-25T01:30:01.123456789Z");
        let roundtrip: BackupManifest = serde_json::from_value(written).unwrap();
        assert_eq!(roundtrip.started_at, manifest.started_at);
        assert_eq!(roundtrip.finished_at, manifest.finished_at);

        let mut reversed = manifest;
        reversed.finished_at = Some(reversed.started_at - Duration::from_secs(1));
        assert_eq!(reversed.duration(), None);
    }

    #[test]
    fn history_sorts_legacy_offsets_by_instant() {
        let dir = tempfile::tempdir().unwrap();
        let history = LocalHistory::at(dir.path().into());
        let manifest = BackupManifest::new("base".into(), "b/base".into(), "//h/s".into(), vec![]);
        let mut earlier = serde_json::to_value(&manifest).unwrap();
        earlier["name"] = "earlier".into();
        earlier["started_at"] = "2026-10-25T02:45:00+02:00".into();
        let mut later = earlier.clone();
        later["name"] = "later".into();
        later["started_at"] = "2026-10-25T02:15:00+01:00".into();
        fs::write(dir.path().join("earlier.json"), earlier.to_string()).unwrap();
        fs::write(dir.path().join("later.json"), later.to_string()).unwrap();

        let loaded = history.load_all();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].name, "later");
        assert_eq!(loaded[1].name, "earlier");
    }

    #[test]
    fn validate_within_accepts_a_manifest_of_the_expected_base() {
        let mut m = BackupManifest::new(
            "20260101_120000".into(),
            "b/20260101_120000".into(),
            "//h/s".into(),
            vec![],
        );
        m.base = Some("20251231_120000".into());
        let mut reused = info(10);
        reused.origin = Some("20251231_120000".into());
        m.add_file("/home/u/a b.txt".into(), reused);
        m.add_links(BTreeMap::from([(
            "/home/u/link".into(),
            "../target".into(),
        )]));
        assert!(m.validate_within("b").is_ok());
        // summaries (no file list) validate too
        assert!(m.summary().validate_within("b").is_ok());
    }

    #[test]
    fn validate_within_rejects_anything_outside_the_base() {
        let good = |name: &str, path: &str| {
            BackupManifest::new(name.into(), path.into(), "//h/s".into(), vec![])
        };
        // not a backup name
        assert!(good("n", "b/n").validate_within("b").is_err());
        // backup_path outside the base (traversal)
        assert!(
            good("20260101_120000", "../etc")
                .validate_within("b")
                .is_err()
        );
        assert!(
            good("20260101_120000", "b/other/20260101_120000")
                .validate_within("b")
                .is_err()
        );
        // wrong base
        assert!(
            good("20260101_120000", "b/20260101_120000")
                .validate_within("other")
                .is_err()
        );

        let mut m = good("20260101_120000", "b/20260101_120000");
        // unsafe base backup name
        m.base = Some("../../etc".into());
        assert!(m.validate_within("b").is_err());
        m.base = None;
        // unsafe origin
        let mut reused = info(10);
        reused.origin = Some("../../etc".into());
        m.add_file("/home/u/a".into(), reused);
        assert!(m.validate_within("b").is_err());

        let mut m = good("20260101_120000", "b/20260101_120000");
        // file key with traversal
        m.add_file("/home/../etc/passwd".into(), info(10));
        assert!(m.validate_within("b").is_err());

        let mut m = good("20260101_120000", "b/20260101_120000");
        // link key with traversal
        m.add_links(BTreeMap::from([("/home/../etc/x".into(), "y".into())]));
        assert!(m.validate_within("b").is_err());
    }
}
