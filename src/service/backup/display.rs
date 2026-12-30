//! Display of the backup flow: scan plan, dry-run report, incremental delta,
//! final summary. Every line goes through `ui::say!` (stdout in CLI, terminal
//! pane in the console).

use super::remote;
use crate::backup::{ScanReport, ScannedFile};
use crate::config::SmbTarget;
use crate::storage::backup_manifest::{NOT_TRANSFERRED, issues_by_reason};
use crate::storage::{BackupManifest, BackupStatus, FileInfo, FileIssue};
use crate::ui;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

/// Display the delta of an incremental backup
pub(super) fn print_incremental_plan(
    previous_name: &str,
    reused: &BTreeMap<String, FileInfo>,
    to_upload: &[ScannedFile],
) {
    let reused_size: u64 = reused.values().map(|info| info.size).sum();
    let upload_size: u64 = to_upload.iter().map(|f| f.size).sum();
    ui::say!(
        "♻️  Incremental backup (base: {previous_name}): {} unchanged files ({}) reused, {} files ({}) to transfer",
        reused.len(),
        ui::bytes(reused_size),
        to_upload.len(),
        ui::bytes(upload_size)
    );
}

/// Files of the previous backup that the NAS no longer holds
pub(super) fn print_lost_files(lost: usize) {
    if lost > 0 {
        ui::say!(
            "⚠️  {lost} file(s) of the previous backup are missing or truncated on the NAS: those still on this computer are uploaded again."
        );
    }
}

// ---- Display ----
// Every line goes through `ui::say!`: printed as-is by the CLI, shown in the
// terminal pane by the console.

/// The scanned plan: sources, file count, destination, estimate
pub(super) fn print_scan_plan(
    sources: &[PathBuf],
    report: &ScanReport,
    destination: &str,
    scanned_in: Duration,
    rate: Option<f64>,
    dry_run: bool,
) {
    ui::say!("📦 Backup plan{}", if dry_run { " (dry run)" } else { "" });
    ui::say!("{}", ui::RULE);
    for source in sources {
        ui::say!("  Source:          {}", source.display());
    }
    ui::say!(
        "  Files:           {} ({})  [scanned in {}]",
        report.files.len(),
        ui::bytes(report.total_size),
        ui::duration(scanned_in)
    );
    if !report.links.is_empty() {
        ui::say!(
            "  Links:           {} symbolic links (recorded, recreated on restore)",
            report.links.len()
        );
    }
    if !report.skipped.is_empty() {
        ui::say!("  Skipped:         {}", report.skipped.len());
        for (reason, count) in report.skipped_by_reason() {
            ui::say!("    • {count} × {reason}");
        }
    }
    ui::say!("  Destination:     {destination}");
    ui::say!(
        "  Estimated time:  {}",
        ui::estimate(report.total_size, rate)
    );
    ui::say!("{}", ui::RULE);
}

pub(super) fn print_nothing_to_back_up() {
    ui::say!("Nothing to back up.");
}

pub(super) fn print_dry_run(report: &ScanReport, list: bool, unreadable: &[FileIssue]) {
    if list {
        for file in &report.files {
            ui::say!("  {}  ({})", file.key, ui::bytes(file.size));
        }
        for (key, target) in &report.links {
            ui::say!("  {key} -> {target}  (symbolic link)");
        }
        if !report.skipped.is_empty() {
            ui::say!("Skipped:");
            for issue in &report.skipped {
                ui::say!("  {}  ({})", issue.path, issue.reason);
            }
        }
    }
    if !unreadable.is_empty() {
        ui::say!(
            "⚠️  {} file(s) cannot be read by your user:",
            unreadable.len()
        );
        ui::print_limited(unreadable, 20, |i| format!("{} ({})", i.path, i.reason));
    }
    if report.skipped.is_empty() && unreadable.is_empty() {
        ui::say!("✅ Dry run OK: nothing was transferred.");
    } else if unreadable.is_empty() {
        ui::say!("⚠️  Dry run completed with skipped entries: nothing was transferred.");
    } else {
        ui::say!("⚠️  Dry run completed with problems: nothing was transferred.");
    }
}

pub(super) fn print_connected(target: &SmbTarget, encrypt: bool) {
    ui::say!(
        "🔌 Connected to {target} (encryption: {})",
        if encrypt { "on" } else { "off" }
    );
}

pub(super) fn print_summary(m: &BackupManifest, target: &SmbTarget) {
    let title = match m.status {
        BackupStatus::Completed => "Backup completed successfully",
        BackupStatus::CompletedWithErrors => "Backup completed with errors",
        _ => "Backup FAILED",
    };
    ui::say!("{}", ui::RULE);
    ui::say!("{} {title}", m.status.icon());
    ui::say!("{}", ui::RULE);
    ui::say!("  Backup:      {}", m.name);
    ui::say!(
        "  Location:    {}",
        remote::remote_display(target, &m.backup_path)
    );
    ui::say!(
        "  Saved:       {} files ({})",
        m.file_count,
        ui::bytes(m.total_size)
    );
    if let Some(d) = m.duration() {
        let rate = m
            .throughput()
            .map(|r| format!(" — {}", ui::rate(r)))
            .unwrap_or_default();
        ui::say!("  Duration:    {}{rate}", ui::duration(d));
    }
    if m.link_count > 0 {
        ui::say!("  Links:       {} symbolic links recorded", m.link_count);
    }
    if m.verified && m.file_count > 0 {
        ui::say!("  Verified:    all saved files are present on the NAS with the right size");
    }
    if m.skipped_count > 0 {
        ui::say!("  Skipped:     {}", m.skipped_count);
        let grouped = issues_by_reason(&m.skipped);
        ui::print_limited(&grouped, 10, |(reason, count)| {
            format!("{count} × {reason}")
        });
    }
    let (not_done, failed): (Vec<_>, Vec<_>) = m
        .failed
        .iter()
        .partition(|i| i.reason.starts_with(NOT_TRANSFERRED));
    if !not_done.is_empty() {
        ui::say!("  Not sent:    {} files (transfer stopped)", not_done.len());
    }
    if !failed.is_empty() {
        ui::say!("  Failed:      {}", failed.len());
        ui::print_limited(&group_failures(&failed), 10, FailureGroup::line);
    }
    if m.skipped_count > 0 || !failed.is_empty() {
        ui::say!("  Details:     `heelonbackup status --detailed`");
    }
    if let Some(notes) = &m.notes {
        ui::say!("  Note:        {notes}");
    }
    ui::say!("{}", ui::RULE);
}

/// Failures sharing a reason, with the deepest folder that contains them all
#[derive(Debug, PartialEq, Eq)]
struct FailureGroup {
    reason: String,
    count: usize,
    /// The only path of the group, or the folder common to all its paths
    location: String,
}

impl FailureGroup {
    fn line(&self) -> String {
        if self.count == 1 {
            format!("{}: {}", self.location, self.reason)
        } else {
            format!("{} × {} — in {}", self.count, self.reason, self.location)
        }
    }
}

/// Group failures by reason, numbers aside (`908 bytes on the NAS, 2224 expected` and
/// `12 bytes on the NAS, 40 expected` are the same problem), most frequent first
fn group_failures(failed: &[&FileIssue]) -> Vec<FailureGroup> {
    let mut groups: Vec<(String, Vec<&FileIssue>)> = Vec::new();
    for issue in failed {
        let key = without_numbers(&issue.reason);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, members)) => members.push(issue),
            None => groups.push((key, vec![issue])),
        }
    }
    let mut groups: Vec<FailureGroup> = groups
        .into_iter()
        .map(|(key, members)| match members.as_slice() {
            [only] => FailureGroup {
                reason: only.reason.clone(),
                count: 1,
                location: only.path.clone(),
            },
            _ => FailureGroup {
                reason: key,
                count: members.len(),
                location: common_folder(members.iter().map(|i| i.path.as_str())),
            },
        })
        .collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.count));
    groups
}

/// `reason` with every run of digits replaced by `N`
fn without_numbers(reason: &str) -> String {
    let mut out = String::with_capacity(reason.len());
    let mut in_number = false;
    for c in reason.chars() {
        if c.is_ascii_digit() {
            if !in_number {
                out.push('N');
            }
            in_number = true;
        } else {
            out.push(c);
            in_number = false;
        }
    }
    out
}

/// Deepest folder containing all `paths`
fn common_folder<'a>(paths: impl Iterator<Item = &'a str>) -> String {
    let mut common: Option<Vec<&str>> = None;
    for path in paths {
        let folder: Vec<&str> = path
            .rsplit_once('/')
            .map_or("", |(dir, _)| dir)
            .split('/')
            .collect();
        common = Some(match common {
            None => folder,
            Some(prev) => prev
                .iter()
                .zip(&folder)
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| *a)
                .collect(),
        });
    }
    match common.unwrap_or_default().join("/") {
        folder if folder.is_empty() => "/".to_string(),
        folder => folder,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_are_grouped_by_reason_and_folder() {
        let issue = |path: &str, reason: &str| FileIssue {
            path: path.into(),
            reason: reason.into(),
        };
        let terminfo = "/home/u/.local/share/uv/python/cpython/share/terminfo";
        let issues = [
            issue(
                "/home/u/.local/share/gvfs-metadata/root.log",
                "cannot read: No such file or directory (os error 2)",
            ),
            issue(
                &format!("{terminfo}/E/Eterm"),
                "verification failed: 908 bytes on the NAS, 2224 expected",
            ),
            issue(
                &format!("{terminfo}/e/ecma+color"),
                "verification failed: missing on the NAS",
            ),
            issue(
                &format!("{terminfo}/e/elks"),
                "verification failed: missing on the NAS",
            ),
            issue(
                &format!("{terminfo}/x/xterm"),
                "verification failed: missing on the NAS",
            ),
            issue(
                &format!("{terminfo}/s/screen"),
                "verification failed: 10 bytes on the NAS, 20 expected",
            ),
        ];
        let refs: Vec<&FileIssue> = issues.iter().collect();
        let lines: Vec<String> = group_failures(&refs)
            .iter()
            .map(FailureGroup::line)
            .collect();
        assert_eq!(
            lines,
            [
                format!("3 × verification failed: missing on the NAS — in {terminfo}"),
                format!("2 × verification failed: N bytes on the NAS, N expected — in {terminfo}"),
                "/home/u/.local/share/gvfs-metadata/root.log: cannot read: No such file or directory (os error 2)".to_string(),
            ]
        );
        assert_eq!(common_folder(["/a/b", "/c/d"].into_iter()), "/");
        assert_eq!(common_folder(["/a/b/c", "/a/b/d"].into_iter()), "/a/b");
    }
}
