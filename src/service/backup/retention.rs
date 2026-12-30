//! Retention of old backups on the NAS: which backups may be deleted,
//! keeping incremental chains intact, and the explanation when retention
//! does not run.

use super::remote;
use crate::config::Config;
use crate::storage::{BackupManifest, BackupStatus, LocalHistory, SmbClient};
use crate::ui;
use tracing::warn;

pub(super) fn retention_allowed(manifest: &BackupManifest) -> bool {
    !manifest.partial
        && manifest.status == BackupStatus::Completed
        && manifest.skipped_count == 0
        && manifest.failed_count == 0
}

/// Keep the newest `storage.retention` clean full backups (the current one included).
/// Failed, interrupted and partial backups older than the current one are removed as well,
/// unless they are newer than the oldest complete backup that is kept.
pub(super) async fn apply_retention(
    config: &Config,
    client: &SmbClient,
    history: &LocalHistory,
    current: &str,
) {
    let keep = config.storage.retention;
    if keep == 0 {
        return;
    }
    let Ok(base) = config.remote_base() else {
        return;
    };
    let backups = match remote::load_summaries(client, &base).await {
        Ok(backups) => backups,
        Err(e) => {
            warn!("Retention skipped: {e}");
            return;
        }
    };
    let to_delete = retention_candidates(&backups, current, keep);
    for name in to_delete {
        match client.deltree(&format!("{base}/{name}")).await {
            Ok(()) => {
                history.remove(name);
                print_removed(name, keep);
            }
            Err(e) => warn!("Cannot remove old backup {name}: {e}"),
        }
    }
}

/// `backups` must be sorted newest first.
///
/// An incremental backup reuses the files of its base chain: a backup that a kept
/// backup depends on (directly or transitively) is never deleted. A chain is only
/// reclaimed once a newer full backup pushes it out of the keep window.
fn retention_candidates<'a>(
    backups: &'a [(String, Option<BackupManifest>)],
    current: &'a str,
    keep: usize,
) -> Vec<&'a str> {
    let mut kept_full = 1; // the current backup
    let mut to_delete = Vec::new();
    for (name, summary) in backups.iter().filter(|(n, _)| n.as_str() < current) {
        let clean_full = summary.as_ref().is_some_and(retention_allowed);
        let usable = summary.as_ref().is_some_and(|s| s.status.is_usable());
        if clean_full && kept_full < keep {
            kept_full += 1;
        } else if usable && kept_full < keep {
            // Partial and incomplete backups do not replace a clean full backup.
        } else {
            to_delete.push(name.as_str());
        }
    }
    // Keep every backup a kept backup depends on, transitively through `base`.
    let mut required: std::collections::HashSet<&str> = std::collections::HashSet::new();
    required.insert(current);
    for (name, _) in backups
        .iter()
        .filter(|(n, _)| !to_delete.contains(&n.as_str()))
    {
        required.insert(name.as_str());
    }
    let summaries: std::collections::HashMap<&str, &Option<BackupManifest>> =
        backups.iter().map(|(n, s)| (n.as_str(), s)).collect();
    let mut stack: Vec<&str> = required.iter().copied().collect();
    while let Some(name) = stack.pop() {
        let Some(base) = summaries
            .get(name)
            .and_then(|s| s.as_ref())
            .and_then(|m| m.base.as_deref())
        else {
            continue;
        };
        if required.insert(base) {
            stack.push(base);
        }
    }
    to_delete.retain(|name| !required.contains(name));
    to_delete
}

/// Retention did not run: say why, and what the old backups now take on the NAS,
/// so that repeated backups with errors do not fill it up unnoticed
pub(super) async fn explain_retention_kept(
    config: &Config,
    client: &SmbClient,
    m: &BackupManifest,
) {
    let mut issues = Vec::new();
    if m.failed_count > 0 {
        issues.push(format!("{} failed", m.failed_count));
    }
    if m.skipped_count > 0 {
        issues.push(format!("{} skipped", m.skipped_count));
    }
    ui::say!(
        "ℹ️  Retention (keep {}) not applied: this backup has {} entries.",
        config.storage.retention,
        issues.join(" and ")
    );
    let stored = match config.remote_base() {
        Ok(base) => remote::load_summaries(client, &base).await.ok(),
        Err(_) => None,
    };
    if let Some(backups) = stored {
        let size: u64 = backups
            .iter()
            .filter_map(|(_, s)| s.as_ref())
            .map(|s| s.total_size)
            .sum();
        ui::say!(
            "    The NAS now holds {} backups ({}).",
            backups.len(),
            ui::bytes(size)
        );
    }
    ui::say!(
        "    Fix or exclude these entries (`heelonbackup status --detailed`) so that the next backup can remove old ones."
    );
}

fn print_removed(name: &str, keep: usize) {
    ui::say!("🗑  Removed old backup {name} (retention: keep {keep})");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backup(name: &str, status: BackupStatus, partial: bool) -> (String, Option<BackupManifest>) {
        let mut m = BackupManifest::new(name.into(), String::new(), String::new(), vec![]);
        m.status = status;
        m.partial = partial;
        (name.to_string(), Some(m))
    }

    #[test]
    fn retention_keeps_complete_backups() {
        use BackupStatus::*;
        let backups = vec![
            backup("20260107_000000", Completed, false), // current
            backup("20260106_000000", Failed, false),
            backup("20260105_000000", Completed, true),
            backup("20260104_000000", CompletedWithErrors, false),
            ("20260103_000000".to_string(), None),
            backup("20260102_000000", Completed, false),
            backup("20260101_000000", Completed, true),
            backup("20251231_000000", Completed, false),
        ];
        let deleted = retention_candidates(&backups, "20260107_000000", 3);
        assert_eq!(deleted, vec!["20260106_000000", "20260103_000000"]);
        assert!(retention_candidates(&backups, "20260107_000000", 100).len() == 2);
    }

    #[test]
    fn retention_does_not_count_legacy_skipped_backups_as_clean() {
        let mut incomplete = backup("20260102_000000", BackupStatus::Completed, false);
        incomplete.1.as_mut().unwrap().skipped_count = 1;
        let backups = vec![
            backup("20260103_000000", BackupStatus::Completed, false),
            incomplete,
            backup("20260101_000000", BackupStatus::Completed, false),
            backup("20251231_000000", BackupStatus::Completed, false),
        ];
        assert_eq!(
            retention_candidates(&backups, "20260103_000000", 2),
            ["20251231_000000"]
        );
    }

    fn incremental(name: &str, base: Option<&str>) -> (String, Option<BackupManifest>) {
        let (name, mut summary) = backup(name, BackupStatus::Completed, false);
        summary.as_mut().unwrap().base = base.map(String::from);
        (name, summary)
    }

    #[test]
    fn retention_never_orphans_an_incremental_chain() {
        // current incremental -> base -> base: nothing may be deleted
        let backups = vec![
            incremental("20260103_000000", Some("20260102_000000")),
            incremental("20260102_000000", Some("20260101_000000")),
            incremental("20260101_000000", None),
        ];
        assert!(
            retention_candidates(&backups, "20260103_000000", 1).is_empty(),
            "the whole chain must be kept while it is the newest generation"
        );
    }

    #[test]
    fn retention_reclaims_a_chain_replaced_by_a_newer_full_backup() {
        // keep = 2: the new full + the current incremental stay; the old chain goes
        let backups = vec![
            incremental("20260104_000000", Some("20260103_000000")), // current
            incremental("20260103_000000", None),                    // new full
            incremental("20260102_000000", Some("20260101_000000")),
            incremental("20260101_000000", None), // old full
        ];
        assert_eq!(
            retention_candidates(&backups, "20260104_000000", 2),
            ["20260102_000000", "20260101_000000"]
        );
    }

    #[test]
    fn retention_keeps_the_base_of_the_current_backup() {
        // keep = 1: only the current backup would remain, but its base must survive
        let backups = vec![
            incremental("20260102_000000", Some("20260101_000000")), // current
            incremental("20260101_000000", None),
        ];
        assert!(retention_candidates(&backups, "20260102_000000", 1).is_empty());
    }
}
