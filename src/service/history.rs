//! Previewed local history cleanup; never contacts the NAS or deletes backup data.

use super::Exit;
use crate::error::Result;
use crate::storage::LocalHistory;
use crate::ui;
use std::path::PathBuf;

/// Snapshot to confirm before removing only the listed local summaries.
pub(crate) struct Cleanup {
    history: LocalHistory,
    files: Vec<PathBuf>,
}

impl Cleanup {
    pub(crate) fn preview() -> Result<Self> {
        Self::from_history(LocalHistory::open())
    }

    #[cfg(test)]
    pub(crate) fn at(dir: PathBuf) -> Result<Self> {
        Self::from_history(LocalHistory::at(dir))
    }

    fn from_history(history: LocalHistory) -> Result<Self> {
        let files = history.cleanup_candidates()?;
        ui::say!(
            "Local history cleanup: {} summary file(s). No NAS data or configuration will be deleted.",
            files.len()
        );
        for path in &files {
            ui::say!("  {}", path.display());
        }
        Ok(Self { history, files })
    }

    pub(crate) fn count(&self) -> usize {
        self.files.len()
    }

    pub(crate) fn execute(self) -> Result<Exit> {
        self.history.clear_previewed(&self.files)?;
        ui::say!(
            "Removed {} local history summary file(s). NAS backups are unchanged.",
            self.files.len()
        );
        Ok(Exit::Success)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::BackupManifest;

    fn save_summary(dir: &std::path::Path, name: &str) {
        let history = LocalHistory::at(dir.to_path_buf());
        let m = BackupManifest::new(name.into(), format!("b/{name}"), "//h/s".into(), vec![]);
        history.save(&m).unwrap();
    }

    #[test]
    fn cleanup_only_removes_previewed_backup_summaries() {
        let dir = tempfile::tempdir().unwrap();
        save_summary(dir.path(), "20260101_120000");
        save_summary(dir.path(), "20260102_120000");
        // unrelated files are never candidates
        std::fs::write(dir.path().join("notes.txt"), b"x").unwrap();
        std::fs::write(dir.path().join("random.json"), b"x").unwrap();

        let cleanup = Cleanup::at(dir.path().to_path_buf()).unwrap();
        assert_eq!(cleanup.count(), 2);
        assert_eq!(cleanup.execute().unwrap(), Exit::Success);

        assert!(!dir.path().join("20260101_120000.json").exists());
        assert!(!dir.path().join("20260102_120000.json").exists());
        assert!(dir.path().join("notes.txt").exists());
        assert!(dir.path().join("random.json").exists());
    }

    #[test]
    fn cleanup_refuses_a_changed_inventory() {
        let dir = tempfile::tempdir().unwrap();
        save_summary(dir.path(), "20260101_120000");
        let cleanup = Cleanup::at(dir.path().to_path_buf()).unwrap();
        // a new summary appears between the preview and the confirmation
        save_summary(dir.path(), "20260102_120000");

        assert!(cleanup.execute().is_err());
        assert!(dir.path().join("20260101_120000.json").exists());
        assert!(dir.path().join("20260102_120000.json").exists());
    }
}
