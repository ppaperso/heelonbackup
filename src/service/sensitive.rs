//! Warn when well-known secrets (SSH keys, cloud credentials...) are backed up unsealed.
//!
//! SMB encryption only protects the transfer: ordinary files are readable on the NAS.
//! This is a warning, never an error: the user may accept it, and the list below cannot
//! be complete. It never reads the content of the files.

use crate::backup::{Excludes, ScannedFile};
use crate::ui;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Locations of secrets, relative to a home directory
const SENSITIVE: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    ".docker/config.json",
    ".config/gcloud",
    ".config/gh",
    ".local/share/keyrings",
    ".password-store",
    ".netrc",
    ".git-credentials",
];

/// The sensitive location that contains `path` (or is `path`), whatever the home directory
fn sensitive_root(path: &Path) -> Option<&Path> {
    path.ancestors()
        .find(|ancestor| SENSITIVE.iter().any(|known| ancestor.ends_with(known)))
}

/// Sensitive locations among the files about to be sent unencrypted, with their file count.
/// Sealed and excluded paths are absent from the scan, so they are never reported.
pub(crate) fn in_scan(files: &[ScannedFile]) -> BTreeMap<PathBuf, usize> {
    let mut found = BTreeMap::new();
    for file in files {
        if let Some(root) = sensitive_root(&file.path) {
            *found.entry(root.to_path_buf()).or_default() += 1;
        }
    }
    found
}

/// Existing sensitive locations that a backup of `sources` would send unencrypted, found
/// without scanning: only the usual places of the known home directories are looked up.
/// `excludes` must already protect the sealed paths.
pub(crate) fn in_sources(sources: &[PathBuf], excludes: &Excludes) -> Vec<PathBuf> {
    let mut homes: Vec<PathBuf> = dirs::home_dir().into_iter().collect();
    homes.push("/root".into());
    if let Ok(entries) = fs::read_dir("/home") {
        homes.extend(entries.flatten().map(|entry| entry.path()));
    }
    homes.extend(sources.iter().cloned());

    let mut found: Vec<PathBuf> = homes
        .iter()
        .flat_map(|home| SENSITIVE.iter().map(move |known| home.join(known)))
        // the source itself can be a sensitive location, or be inside one
        .chain(
            sources
                .iter()
                .filter(|source| sensitive_root(source).is_some())
                .cloned(),
        )
        .filter(|path| {
            sources
                .iter()
                .any(|source| is_backed_up(path, source, excludes))
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

/// Same rules as the scanner: links are not followed, and an excluded folder hides
/// everything below it. Exclude patterns do not apply to the source itself.
fn is_backed_up(path: &Path, source: &Path, excludes: &Excludes) -> bool {
    path.starts_with(source)
        && !excludes.is_protected(path)
        && path
            .ancestors()
            .take_while(|ancestor| *ancestor != source)
            .all(|ancestor| {
                !excludes.is_excluded(ancestor)
                    && fs::symlink_metadata(ancestor).is_ok_and(|meta| !meta.is_symlink())
            })
}

/// Warning shown before the backup
pub(crate) fn print_scan_warning(found: &BTreeMap<PathBuf, usize>) {
    if found.is_empty() {
        return;
    }
    print_header();
    for (path, count) in found {
        ui::say!("    • {} ({count} file(s))", path.display());
    }
    print_advice();
}

/// Warning shown by `config check`
pub(crate) fn print_sources_warning(found: &[PathBuf]) {
    if found.is_empty() {
        return;
    }
    print_header();
    for path in found {
        ui::say!("    • {}", path.display());
    }
    print_advice();
}

fn print_header() {
    ui::say!("⚠️  Sensitive data will be stored UNENCRYPTED on the NAS:");
}

fn print_advice() {
    ui::say!(
        "    Seal these paths (console: `e`, or `sealed.items` in the configuration), or exclude them."
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn excludes(patterns: &[&str]) -> Excludes {
        Excludes::new(&patterns.iter().map(|p| p.to_string()).collect::<Vec<_>>()).unwrap()
    }

    fn scanned(path: &str) -> ScannedFile {
        ScannedFile {
            path: path.into(),
            key: path.into(),
            size: 1,
            mtime: None,
            mode: 0o600,
        }
    }

    #[test]
    fn scan_reports_each_sensitive_location_of_every_user() {
        let found = in_scan(&[
            scanned("/home/user/.ssh/id_test"),
            scanned("/home/user/.ssh/keys/other"),
            scanned("/root/.ssh/id_test"),
            scanned("/home/user/.docker/config.json"),
            // not sensitive: similar names, other files of the same tool
            scanned("/home/user/.docker/daemon.json"),
            scanned("/home/user/docs/ssh/notes.txt"),
            scanned("/home/user/.sshrc"),
        ]);
        let expected = [
            ("/home/user/.docker/config.json", 1),
            ("/home/user/.ssh", 2),
            ("/root/.ssh", 1),
        ];
        assert_eq!(found, expected.map(|(p, n)| (PathBuf::from(p), n)).into());
    }

    #[test]
    fn sources_follow_the_scanner_rules() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let ssh = home.join(".ssh");
        fs::create_dir(&ssh).unwrap();
        fs::write(ssh.join("id_test"), b"synthetic").unwrap();
        fs::create_dir(home.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink("elsewhere", home.join(".gnupg")).unwrap();
        let source = vec![home.clone()];

        // `.gnupg` is a link: the scanner does not follow it
        assert_eq!(in_sources(&source, &excludes(&[])), vec![ssh.clone()]);
        assert!(in_sources(&source, &excludes(&[".ssh"])).is_empty());
        let mut sealed = excludes(&[]);
        sealed.protect([ssh.clone()]);
        assert!(in_sources(&source, &sealed).is_empty());

        // a source inside a sensitive location, even one that matches an exclusion
        let key = vec![ssh.join("id_test")];
        assert_eq!(in_sources(&key, &excludes(&["id_*"])), key);
        assert!(in_sources(&key, &sealed).is_empty());
        assert!(in_sources(&[home.join("elsewhere")], &excludes(&[])).is_empty());
    }
}
