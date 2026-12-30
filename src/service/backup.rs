//! Backup orchestration: scan the sources, transfer the files to the NAS, apply retention
//!
//! Called identically by `heelonbackup backup` (cli) and the console backup flow.

use super::{Exit, expand_tilde, remote, seal, sensitive};
use crate::backup::{Excludes, ScanReport, ScannedFile, hash_file, scan};
use crate::config::{Config, SmbTarget};
use crate::error::{BackupError, Result};
use crate::storage::backup_manifest::{
    MANIFEST_FILE, NOT_TRANSFERRED, SUMMARY_FILE, new_backup_name,
};
use crate::storage::smb_client::RemoteFiles;
use crate::storage::transfer::{Item, Mode, Outcome, Transfer};
use crate::storage::{BackupManifest, BackupStatus, FileInfo, LocalHistory, SmbClient};
use crate::ui;
use jiff::Timestamp;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tracing::warn;

mod display;
mod preflight;
mod retention;

/// Parameters of a backup run, collected by the CLI or the console
#[derive(Debug, Clone, Default)]
pub struct BackupRequest {
    /// Files or folders to back up instead of the configured sources
    pub paths: Vec<PathBuf>,
    /// Scan without connecting to the NAS or transferring files
    pub dry_run: bool,
    /// With dry_run: print every file that would be backed up
    pub list: bool,
    /// Override `backup.workers` for this run (None = use the configuration)
    pub workers: Option<usize>,
    /// Override `backup.max_file_size` for this run (None = use the configuration)
    pub max_file_size: Option<u64>,
    /// Extra exclude patterns, APPENDED to `backup.excludes` (None = use the configuration as-is)
    pub excludes: Option<Vec<String>>,
    /// Override `backup.incremental` for this run (None = use the configuration)
    pub incremental: Option<bool>,
}

/// Effective configuration for a run: the request overrides win over the configuration;
/// exclude patterns are appended, never replaced (a one-off override must not lose
/// the permanent exclusions)
fn effective_config(config: &Config, request: &BackupRequest) -> Config {
    let mut config = config.clone();
    if let Some(workers) = request.workers {
        config.backup.workers = workers;
    }
    if let Some(max_file_size) = request.max_file_size {
        config.backup.max_file_size = max_file_size;
    }
    if let Some(extra) = &request.excludes {
        config.backup.excludes.extend(extra.iter().cloned());
    }
    if let Some(incremental) = request.incremental {
        config.backup.incremental = incremental;
    }
    config
}

fn resolve_sources(
    config: &Config,
    request: &BackupRequest,
    sealed: Option<&seal::Plan>,
) -> Result<(Vec<PathBuf>, Vec<crate::storage::FileIssue>)> {
    let mut sources = Vec::new();
    let mut skipped = Vec::new();
    if request.paths.is_empty() {
        for source in &config.backup.sources {
            let path = expand_tilde(source);
            if let Some(path) = sealed.and_then(|plan| plan.pending_source(&path)) {
                sources.push(path);
                continue;
            }
            match path.canonicalize() {
                Ok(p) => sources.push(p),
                Err(e) => skipped.push(crate::storage::FileIssue {
                    path: path.to_string_lossy().into_owned(),
                    reason: format!("cannot resolve configured source: {e}"),
                }),
            }
        }
        if sources.is_empty() && sealed.is_none() {
            return Err(BackupError::InvalidPath(
                "none of the configured sources exists (backup.sources)".into(),
            ));
        }
    } else {
        for path in &request.paths {
            let canonical = match sealed.and_then(|plan| plan.pending_source(path)) {
                Some(path) => path,
                None => path
                    .canonicalize()
                    .map_err(|e| BackupError::InvalidPath(format!("{}: {e}", path.display())))?,
            };
            sources.push(canonical);
        }
    }
    sources.sort();
    sources.dedup();
    Ok((sources, skipped))
}

async fn scan_sources(
    config: &Config,
    sources: Vec<PathBuf>,
    protected: Vec<PathBuf>,
) -> Result<ScanReport> {
    let mut excludes = Excludes::new(&config.backup.excludes)?;
    excludes.protect(protected);
    let max_size = config.backup.max_file_size;
    let spinner = ui::spinner("Scanning files...");
    let pb = spinner.clone();
    let report = tokio::task::spawn_blocking(move || {
        scan(&sources, &excludes, max_size, &|files, bytes| {
            pb.set_message(format!(
                "Scanning files... {files} files, {}",
                ui::bytes(bytes)
            ));
        })
    })
    .await
    .expect("scan task panicked");
    spinner.finish_and_clear();
    Ok(report)
}

async fn scan_archives(config: &Config, archives: Vec<PathBuf>) -> Result<ScanReport> {
    let mut archive_config = config.clone();
    archive_config.backup.excludes.clear();
    let archived = scan_sources(&archive_config, archives.clone(), Vec::new()).await?;
    if !archived.skipped.is_empty() || archived.files.len() != archives.len() {
        return Err(BackupError::Seal(
            "a required archive cannot be backed up; check readability and backup.max_file_size"
                .into(),
        ));
    }
    Ok(archived)
}

pub async fn run(config: &Config, request: BackupRequest) -> Result<Exit> {
    // request overrides (workers, max_file_size) apply to the whole run
    let config = effective_config(config, &request);
    Excludes::new(&config.backup.excludes)?;
    let sealed = config.sealed.as_ref().map(seal::Plan::new).transpose()?;
    let (mut sources, skipped_sources) = resolve_sources(&config, &request, sealed.as_ref())?;
    let include_archives = sealed
        .as_ref()
        .is_some_and(|plan| plan.includes_archives(&sources, request.paths.is_empty()));
    let protected = sealed
        .as_ref()
        .map_or_else(Vec::new, seal::Plan::protected_paths);
    if let Some(plan) = &sealed {
        seal::print_plan(plan);
        sources.retain(|source| !protected.iter().any(|root| source.starts_with(root)));
        if request.dry_run {
            ui::say!(
                "Dry run: archives will be refreshed before execution; no keyring access or writes."
            );
            if include_archives {
                ui::say!("Planned archives are not included in scan counts or size estimates.");
            }
        }
    }
    // Retain the lock until the transfer finishes, so a concurrent seal cannot replace its inputs.
    let _sealed_guard = if !request.dry_run {
        match &sealed {
            Some(plan) => Some(seal::create(plan.clone()).await?),
            None => None,
        }
    } else {
        None
    };
    let started = Instant::now();
    let mut report = scan_sources(&config, sources.clone(), protected).await?;
    report.skipped.extend(skipped_sources);
    if include_archives && !request.dry_run {
        let archives = sealed
            .as_ref()
            .expect("include_archives requires a sealing plan")
            .archives();
        // Configured globs may not silently omit a required encrypted archive.
        let archived = scan_archives(&config, archives.clone()).await?;
        sources.extend(archives);
        report.total_size += archived.total_size;
        report.files.extend(archived.files);
        report.files.sort_unstable_by(|a, b| a.key.cmp(&b.key));
    }
    let history = LocalHistory::open();
    let base = config.remote_base()?;
    let target = SmbTarget::parse(&config.smb.url)?;
    let name = new_backup_name(Timestamp::now());

    let destination = remote::remote_display(&target, &format!("{base}/{name}"));
    display::print_scan_plan(
        &sources,
        &report,
        &destination,
        started.elapsed(),
        history.measured_rate(),
        request.dry_run,
    );
    sensitive::print_scan_warning(&sensitive::in_scan(&report.files));

    if report.files.is_empty() && report.links.is_empty() {
        if include_archives && request.dry_run {
            ui::say!(
                "Only sealed archives are planned; their contents are not read during a dry run."
            );
            return Ok(if report.skipped.is_empty() {
                Exit::Success
            } else {
                Exit::Warnings
            });
        }
        display::print_nothing_to_back_up();
        return Ok(if report.skipped.is_empty() {
            Exit::Success
        } else {
            Exit::Warnings
        });
    }

    if request.dry_run {
        // Readability preflight: root-owned files (VM disk images...) cannot be
        // read by the backup user and would fail the transfer; generate a
        // remediation script for them. Blocking I/O runs outside the runtime.
        let files = report.files.clone();
        let unreadable =
            tokio::task::spawn_blocking(move || preflight::readability_preflight(&files))
                .await
                .map_err(|e| {
                    BackupError::io("readability preflight failed", std::io::Error::other(e))
                })?;
        display::print_dry_run(&report, request.list, &unreadable);
        if !unreadable.is_empty() {
            match preflight::write_fix_permissions_script(&unreadable) {
                Ok(path) => ui::say!(
                    "Run `sudo bash {}` to grant read access to these files, then retry the backup.",
                    path.display()
                ),
                Err(e) => warn!("Cannot write the permission fix script: {e}"),
            }
            return Ok(Exit::Warnings);
        }
        return Ok(if report.skipped.is_empty() {
            Exit::Success
        } else {
            Exit::Warnings
        });
    }

    let client = remote::connect(&config).await?;
    display::print_connected(&target, config.smb.encrypt);

    // Incremental backups (configured sources only) reuse the unchanged files of the
    // previous usable backup: only new and changed files are transferred.
    let (to_upload, reused, base_name) = if config.backup.incremental && request.paths.is_empty() {
        match previous_manifest(&client, &base).await? {
            Some((prev_name, mut prev)) => {
                let spinner = ui::spinner("Checking the previous backup on the NAS...");
                let listed = remote::list_file_entries(&client, &prev).await;
                spinner.finish_and_clear();
                let lost = forget_lost_files(&mut prev, &RemoteFiles::new(listed?));
                display::print_lost_files(lost);
                let (upload, reuse) = diff_against_previous(&report, &prev, &prev_name).await;
                display::print_incremental_plan(&prev_name, &reuse, &upload);
                (upload, reuse, Some(prev_name))
            }
            None => {
                ui::say!("No previous usable backup on the NAS: running a full backup.");
                (report.files.clone(), BTreeMap::new(), None)
            }
        }
    } else {
        (report.files.clone(), BTreeMap::new(), None)
    };

    let backup_path = format!("{base}/{name}");
    let mut manifest = BackupManifest::new(
        name,
        backup_path,
        target.to_string(),
        sources
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect(),
    );
    manifest.skipped_count = report.skipped.len() as u64;
    manifest.skipped = report.skipped.clone();
    manifest.add_links(report.links.clone());

    // Backups of specific paths are partial: they must never trigger the deletion of full backups
    manifest.partial = !request.paths.is_empty();
    manifest.base = base_name;
    // Reused files belong to the logical backup from the start; their bytes stay in
    // the backup named by their origin.
    for (key, info) in reused {
        manifest.add_file(key, info);
    }
    let exit = execute(&config, &client, &history, &mut manifest, &to_upload).await;
    if let Err(e) = &exit {
        manifest.fail(e.to_string());
        save_history(&history, &manifest);
    }
    let exit = exit?;
    if manifest
        .failed
        .iter()
        .any(|f| f.reason.to_lowercase().contains("permission denied"))
    {
        ui::say!(
            "ℹ️  Some files are not readable by your user (root-owned files such as VM disk images). Run `heelonbackup backup --dry-run` to generate a permission fix script."
        );
    }
    display::print_summary(&manifest, &target);
    if !manifest.partial
        && manifest.status == BackupStatus::CompletedWithErrors
        && config.storage.retention > 0
    {
        retention::explain_retention_kept(&config, &client, &manifest).await;
    }
    Ok(exit)
}

fn save_history(history: &LocalHistory, manifest: &BackupManifest) {
    if let Err(e) = history.save(manifest) {
        warn!("Cannot update the local backup history: {e}");
    }
}

async fn execute(
    config: &Config,
    client: &SmbClient,
    history: &LocalHistory,
    manifest: &mut BackupManifest,
    to_upload: &[ScannedFile],
) -> Result<Exit> {
    save_history(history, manifest);

    let items: Vec<Item> = to_upload
        .iter()
        .map(|f| Item {
            local: f.key.clone(),
            remote: manifest.remote_path(&f.key),
            size: f.size,
        })
        .collect();

    let spinner = ui::spinner("Preparing remote folders...");
    let backup_dir = manifest.backup_path.clone();
    let parents = items
        .iter()
        .filter_map(|i| i.remote.rsplit_once('/').map(|(dir, _)| dir))
        .chain([backup_dir.as_str()]);
    let prepared = client.mkdirs(parents).await;
    let prepared = match prepared {
        Ok(()) => upload_json(client, manifest, true).await,
        Err(e) => Err(e),
    };
    spinner.finish_and_clear();
    prepared?;

    let pb = ui::transfer_bar(to_upload.iter().map(|f| f.size).sum(), "Uploading");
    let transfer = Transfer::new(items, pb.clone());
    let interrupted = tokio::select! {
        () = transfer.run(client, Mode::Upload, config.backup.workers) => false,
        () = super::interrupted() => true,
    };
    pb.finish_and_clear();

    let fatal = transfer.fatal_error();
    let not_done = if interrupted {
        format!("{NOT_TRANSFERRED}: interrupted by user")
    } else {
        format!(
            "{NOT_TRANSFERRED}: {}",
            fatal.as_deref().unwrap_or("transfer aborted")
        )
    };
    let mut transferred_count = 0u64;
    let mut transferred_size = 0u64;
    for (file, outcome) in to_upload.iter().zip(transfer.outcomes()) {
        match outcome {
            Some(Outcome::Done {
                sha256,
                size,
                mtime,
            }) => {
                transferred_count += 1;
                transferred_size += size;
                manifest.add_file(
                    file.key.clone(),
                    FileInfo {
                        size,
                        sha256,
                        // the version that was sent, which may be newer than the scan
                        mtime: mtime.or(file.mtime),
                        mode: Some(file.mode),
                        origin: None,
                    },
                );
            }
            Some(Outcome::Failed { reason, .. }) => manifest.add_failure(file.key.clone(), reason),
            None => manifest.add_failure(file.key.clone(), not_done.clone()),
        }
    }
    if manifest.base.is_some() {
        manifest.transferred_count = Some(transferred_count);
        manifest.transferred_size = Some(transferred_size);
    }

    // Only the files uploaded by this run are checked here; reused files were
    // verified when their origin backup was made (verify checks them through the origins)
    let own_files = manifest
        .files
        .values()
        .filter(|info| info.origin.is_none())
        .count();
    if config.backup.verify && !interrupted && own_files > 0 {
        let spinner = ui::spinner("Verifying files on the NAS...");
        let listing = client.list(&manifest.data_dir(), true).await;
        spinner.finish_and_clear();
        let remote = RemoteFiles::new(listing?);
        let rejected: Vec<(String, String)> = manifest
            .files
            .iter()
            .filter(|(_, info)| info.origin.is_none())
            .filter_map(
                |(key, info)| match remote.size(&manifest.remote_path(key)) {
                    Some(size) if size == info.size => None,
                    Some(size) => Some((
                        key.clone(),
                        format!(
                            "verification failed: {size} bytes on the NAS, {} expected",
                            info.size
                        ),
                    )),
                    None => Some((
                        key.clone(),
                        "verification failed: missing on the NAS".into(),
                    )),
                },
            )
            .collect();
        for (key, reason) in rejected {
            manifest.reject(&key, reason);
        }
        manifest.verified = true;
    }

    manifest.finish();
    if interrupted {
        manifest.status = BackupStatus::Failed;
        manifest.notes = Some("interrupted by user".into());
    } else if let Some(fatal) = fatal {
        manifest.status = BackupStatus::Failed;
        manifest.notes = Some(format!("transfer aborted: {fatal}"));
    }

    let spinner = ui::spinner("Saving manifest...");
    let saved = upload_json(client, manifest, false).await;
    spinner.finish_and_clear();
    if let Err(e) = saved {
        manifest.status = BackupStatus::Failed;
        manifest.notes = Some(format!("the manifest could not be saved on the NAS: {e}"));
    }
    save_history(history, manifest);

    if manifest.partial {
        // backup of specific paths: old backups are left untouched
    } else if retention::retention_allowed(manifest) {
        retention::apply_retention(config, client, history, &manifest.name).await;
    }

    Ok(if interrupted {
        Exit::Interrupted
    } else {
        match manifest.status {
            BackupStatus::Completed => Exit::Success,
            BackupStatus::CompletedWithErrors => Exit::Warnings,
            _ => Exit::Failure,
        }
    })
}

/// Full manifest of the newest usable, non-partial backup on the NAS.
/// Partial backups can be removed by retention at any time, so an incremental
/// backup never bases itself on them. Ok(None): no usable previous backup.
/// Listing and download errors are propagated: a partial NAS failure must never
/// silently turn an incremental backup into a full one. Unreadable summaries or
/// manifests are skipped with a visible warning.
async fn previous_manifest(
    client: &SmbClient,
    base: &str,
) -> Result<Option<(String, BackupManifest)>> {
    let names = remote::remote_backup_names(client, base).await?;
    for name in names {
        let bytes = match client
            .download_bytes(&format!("{base}/{name}/{SUMMARY_FILE}"))
            .await
        {
            Ok(bytes) => bytes,
            Err(BackupError::BackupNotFound(_)) => continue, // incomplete backup
            Err(e) => return Err(e),
        };
        let summary = match remote::parse_manifest(&bytes, base) {
            Ok(summary) => summary,
            Err(e) => {
                ui::say!("⚠️  Ignoring unreadable summary of backup {name}: {e}");
                continue;
            }
        };
        if !summary.status.is_usable() || summary.partial {
            continue;
        }
        let bytes = match client
            .download_bytes(&format!("{base}/{name}/{MANIFEST_FILE}"))
            .await
        {
            Ok(bytes) => bytes,
            Err(BackupError::BackupNotFound(_)) => continue, // incomplete backup
            Err(e) => return Err(e),
        };
        let manifest = match remote::parse_manifest(&bytes, base) {
            Ok(manifest) => manifest,
            Err(e) => {
                ui::say!("⚠️  Ignoring unreadable manifest of backup {name}: {e}");
                continue;
            }
        };
        return Ok(Some((name, manifest)));
    }
    Ok(None)
}

/// Remove from the previous manifest the files whose bytes are no longer on the NAS
/// with the expected size, so that they are uploaded again. Reusing them would report
/// every following backup as complete although these files cannot be restored.
fn forget_lost_files(previous: &mut BackupManifest, stored: &RemoteFiles) -> usize {
    let lost: Vec<String> = previous
        .files
        .iter()
        .filter(|(key, info)| stored.size(&previous.remote_path(key)) != Some(info.size))
        .map(|(key, _)| key.clone())
        .collect();
    for key in &lost {
        previous.files.remove(key);
    }
    lost.len()
}

/// Compare the scan with the previous backup manifest. Returns the files to upload
/// and the reused files (origin set to the backup holding their bytes).
/// Same size and mtime means unchanged without hashing; otherwise the file is hashed
/// to tell a content change from a metadata-only one. A file that cannot be hashed
/// is uploaded, so the transfer records the read error like a full backup would.
async fn diff_against_previous(
    report: &ScanReport,
    previous: &BackupManifest,
    previous_name: &str,
) -> (Vec<ScannedFile>, BTreeMap<String, FileInfo>) {
    let mut to_upload = Vec::new();
    let mut reused = BTreeMap::new();
    let mut candidates = Vec::new();
    for file in &report.files {
        match previous.files.get(&file.key) {
            Some(prev) if prev.size == file.size && prev.mtime == file.mtime => {
                reused.insert(file.key.clone(), inherit(prev, previous_name, file));
            }
            Some(prev) => candidates.push((file, prev)),
            None => to_upload.push(file.clone()),
        }
    }
    for (file, prev) in candidates {
        let key = file.key.clone();
        let hashed = tokio::task::spawn_blocking(move || hash_file(Path::new(&key))).await;
        match hashed {
            Ok(Ok((sha256, _))) if sha256 == prev.sha256 => {
                reused.insert(file.key.clone(), inherit(prev, previous_name, file));
            }
            _ => to_upload.push(file.clone()),
        }
    }
    to_upload.sort_unstable_by(|a, b| a.key.cmp(&b.key));
    (to_upload, reused)
}

/// FileInfo reused from the previous backup: the bytes stay in the backup named by
/// the origin, the metadata reflects the current scan
fn inherit(prev: &FileInfo, previous_name: &str, file: &ScannedFile) -> FileInfo {
    FileInfo {
        size: file.size,
        sha256: prev.sha256.clone(),
        mtime: file.mtime,
        mode: Some(file.mode),
        origin: Some(
            prev.origin
                .clone()
                .unwrap_or_else(|| previous_name.to_string()),
        ),
    }
}

/// Upload `summary.json` (and `manifest.json` unless `summary_only`)
async fn upload_json(
    client: &SmbClient,
    manifest: &BackupManifest,
    summary_only: bool,
) -> Result<()> {
    let dir = &manifest.backup_path;
    if !summary_only {
        let full = serde_json::to_vec_pretty(manifest)?;
        client
            .upload_bytes(&format!("{dir}/{MANIFEST_FILE}"), &full)
            .await?;
    }
    let summary = serde_json::to_vec_pretty(&manifest.summary())?;
    client
        .upload_bytes(&format!("{dir}/{SUMMARY_FILE}"), &summary)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_overrides_win_over_config() {
        let mut config = Config::default();
        config.backup.workers = 4;
        config.backup.max_file_size = 1024;
        let request = BackupRequest {
            workers: Some(2),
            max_file_size: Some(2048),
            ..Default::default()
        };
        let effective = effective_config(&config, &request);
        assert_eq!(effective.backup.workers, 2);
        assert_eq!(effective.backup.max_file_size, 2048);
    }

    #[test]
    fn config_values_used_when_no_override() {
        let mut config = Config::default();
        config.backup.workers = 3;
        config.backup.max_file_size = 999;
        let effective = effective_config(&config, &BackupRequest::default());
        assert_eq!(effective.backup.workers, 3);
        assert_eq!(effective.backup.max_file_size, 999);
    }

    #[tokio::test]
    async fn sealed_backup_scan_never_includes_plaintext_or_unlisted_staging_files() {
        use crate::config::{SealSecret, SealedConfig, SealedItem};
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let sensitive = dir.path().join(".ssh");
        let database = dir.path().join("vault.db");
        let otp = dir.path().join("otp");
        let staging = dir.path().join("sealed");
        fs::create_dir(&sensitive).unwrap();
        fs::create_dir(&otp).unwrap();
        fs::create_dir(&staging).unwrap();
        fs::set_permissions(&staging, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(sensitive.join("id_test"), b"synthetic key").unwrap();
        fs::write(&database, b"synthetic database").unwrap();
        fs::write(otp.join("codes"), b"synthetic otp").unwrap();
        fs::write(dir.path().join("ordinary"), b"data").unwrap();
        fs::write(staging.join("accidental-plaintext"), b"secret").unwrap();
        let archive = staging.join("ssh.tar.gz.age");
        fs::write(&archive, b"synthetic ciphertext").unwrap();
        let mut config = Config::default();
        config.backup.sources = vec![dir.path().to_str().unwrap().into()];
        config.sealed = Some(SealedConfig {
            staging_dir: staging.to_str().unwrap().into(),
            secret: SealSecret::default(),
            items: vec![
                SealedItem {
                    path: sensitive.to_str().unwrap().into(),
                    archive: "ssh.tar.gz.age".into(),
                },
                SealedItem {
                    path: database.to_str().unwrap().into(),
                    archive: "vault.tar.gz.age".into(),
                },
                SealedItem {
                    path: otp.to_str().unwrap().into(),
                    archive: "otp.tar.gz.age".into(),
                },
            ],
        });
        let plan = seal::Plan::new(config.sealed.as_ref().unwrap()).unwrap();
        let (sources, skipped) =
            resolve_sources(&config, &BackupRequest::default(), Some(&plan)).unwrap();
        assert!(skipped.is_empty());
        let report = scan_sources(&config, sources, plan.protected_paths())
            .await
            .unwrap();
        assert_eq!(report.files.len(), 1);
        assert_eq!(report.files[0].path, dir.path().join("ordinary"));
        let explicit = scan_sources(
            &config,
            vec![sensitive.join("id_test")],
            plan.protected_paths(),
        )
        .await
        .unwrap();
        assert!(explicit.files.is_empty());
        config.backup.excludes = vec!["*.age".into()];
        assert_eq!(
            scan_archives(&config, vec![archive.clone()])
                .await
                .unwrap()
                .files
                .len(),
            1
        );
        config.backup.max_file_size = 1;
        assert!(scan_archives(&config, vec![archive.clone()]).await.is_err());
        config.backup.max_file_size = 0;
        fs::remove_file(&archive).unwrap();
        let external = dir.path().join("external");
        fs::write(&external, b"must not follow a staged archive symlink").unwrap();
        std::os::unix::fs::symlink(&external, &archive).unwrap();
        let (selected, skipped) = resolve_sources(
            &config,
            &BackupRequest {
                paths: vec![archive.clone()],
                ..Default::default()
            },
            Some(&plan),
        )
        .unwrap();
        assert!(skipped.is_empty());
        assert_eq!(selected, vec![archive.clone()]);
        assert!(scan_archives(&config, vec![archive.clone()]).await.is_err());
        fs::remove_file(&archive).unwrap();
        assert!(scan_archives(&config, vec![archive]).await.is_err());
    }

    #[test]
    fn request_excludes_are_appended_to_config_not_replaced() {
        use crate::error::ConfigError;
        let mut config = Config::default();
        config.backup.excludes = vec![".cache".to_string()];
        let request = BackupRequest {
            excludes: Some(vec!["*.iso".to_string(), "*.tmp".to_string()]),
            ..Default::default()
        };
        let effective = effective_config(&config, &request);
        assert_eq!(
            effective.backup.excludes,
            vec![
                ".cache".to_string(),
                "*.iso".to_string(),
                "*.tmp".to_string()
            ]
        );
        // no override: the configured excludes are kept as-is
        let effective = effective_config(&config, &BackupRequest::default());
        assert_eq!(effective.backup.excludes, vec![".cache".to_string()]);
        // an invalid pattern is rejected by Excludes::new with ConfigError::Invalid
        let err = Excludes::new(&["[invalid".to_string()]).unwrap_err();
        assert!(matches!(err, ConfigError::Invalid(_)));
    }

    #[test]
    fn skipped_sources_are_reported_and_do_not_allow_retention() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.backup.sources = vec![
            dir.path().to_string_lossy().into_owned(),
            dir.path().join("missing").to_string_lossy().into_owned(),
        ];
        let (sources, skipped) = resolve_sources(&config, &BackupRequest::default(), None).unwrap();
        assert_eq!(sources, vec![dir.path().canonicalize().unwrap()]);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].path, config.backup.sources[1]);
        assert!(
            skipped[0]
                .reason
                .starts_with("cannot resolve configured source:")
        );
        let mut manifest = BackupManifest::new("n".into(), "b/n".into(), "//h/s".into(), vec![]);
        manifest.status = BackupStatus::Completed;
        assert!(retention::retention_allowed(&manifest));
        manifest.skipped_count = 1;
        assert!(!retention::retention_allowed(&manifest));

        config.backup.sources.remove(0);
        assert!(resolve_sources(&config, &BackupRequest::default(), None).is_err());
    }

    fn scanned(dir: &Path, name: &str, content: &[u8], mtime: Option<i64>) -> ScannedFile {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        ScannedFile {
            key: path.to_string_lossy().into_owned(),
            path,
            size: content.len() as u64,
            mtime,
            mode: 0o644,
        }
    }

    fn previous_with(name: &str, files: &[(&str, u64, Option<i64>, &str)]) -> BackupManifest {
        let mut m = BackupManifest::new(name.into(), format!("b/{name}"), "//h/s".into(), vec![]);
        for (key, size, mtime, sha) in files {
            m.add_file(
                key.to_string(),
                FileInfo {
                    size: *size,
                    sha256: sha.to_string(),
                    mtime: *mtime,
                    mode: Some(0o644),
                    origin: None,
                },
            );
        }
        m
    }

    #[tokio::test]
    async fn diff_reuses_unchanged_files_and_uploads_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        // same size and mtime as the previous backup: reused without hashing
        let same = scanned(dir.path(), "same.txt", b"hello", Some(100));
        // same content but a newer mtime: hashed, then reused (metadata-only change)
        let touched = scanned(dir.path(), "touched.txt", b"world", Some(200));
        // different content: uploaded
        let changed = scanned(dir.path(), "changed.txt", b"new content", Some(100));
        // unknown to the previous backup: uploaded
        let new = scanned(dir.path(), "new.txt", b"brand new", Some(100));
        let report = ScanReport {
            files: vec![same.clone(), touched.clone(), changed.clone(), new.clone()],
            ..ScanReport::default()
        };
        let hello_sha = hash_file(Path::new(&same.key)).unwrap().0;
        let world_sha = hash_file(Path::new(&touched.key)).unwrap().0;
        let mut previous = previous_with(
            "20260101_000000",
            &[
                (&same.key, 5, Some(100), &hello_sha),
                (&touched.key, 5, Some(100), &world_sha),
                (&changed.key, 3, Some(100), "deadbeef"),
            ],
        );
        previous.status = BackupStatus::Completed;

        let (to_upload, reused) =
            diff_against_previous(&report, &previous, "20260101_000000").await;

        let uploaded: Vec<&str> = to_upload.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(uploaded, vec![changed.key.as_str(), new.key.as_str()]);
        assert_eq!(reused.len(), 2);
        // reused files point at the backup holding their bytes
        let same_info = &reused[&same.key];
        assert_eq!(same_info.origin.as_deref(), Some("20260101_000000"));
        assert_eq!(same_info.sha256, hello_sha);
        // the metadata-only change keeps the bytes but refreshes the mtime
        let touched_info = &reused[&touched.key];
        assert_eq!(touched_info.origin.as_deref(), Some("20260101_000000"));
        assert_eq!(touched_info.mtime, Some(200));
        assert_eq!(touched_info.sha256, world_sha);
    }

    #[test]
    fn files_lost_on_the_nas_are_not_reused() {
        use crate::storage::smb_client::RemoteEntry;
        let mut previous = previous_with(
            "20260102_000000",
            &[
                ("/h/kept", 5, Some(1), "aa"),
                ("/h/old", 5, Some(1), "bb"),
                ("/h/truncated", 5, Some(1), "cc"),
                ("/h/missing", 5, Some(1), "dd"),
            ],
        );
        // the bytes of `old` live in an earlier backup of the chain
        previous.files.get_mut("/h/old").unwrap().origin = Some("20260101_000000".into());
        let entry = |path: &str, size| RemoteEntry {
            path: path.into(),
            size,
            is_dir: false,
        };
        let stored = RemoteFiles::new([
            entry("b/20260102_000000/data/h/kept", 5),
            entry("b/20260101_000000/data/h/old", 5),
            entry("b/20260102_000000/data/h/truncated", 2),
        ]);
        assert_eq!(forget_lost_files(&mut previous, &stored), 2);
        let left: Vec<&str> = previous.files.keys().map(String::as_str).collect();
        assert_eq!(left, ["/h/kept", "/h/old"]);
    }

    #[tokio::test]
    async fn diff_inherits_the_origin_of_an_already_incremental_backup() {
        let dir = tempfile::tempdir().unwrap();
        let file = scanned(dir.path(), "a.txt", b"hello", Some(100));
        let report = ScanReport {
            files: vec![file.clone()],
            ..ScanReport::default()
        };
        let sha = hash_file(Path::new(&file.key)).unwrap().0;
        let mut previous = previous_with("20260102_000000", &[(&file.key, 5, Some(100), &sha)]);
        // the previous backup was itself incremental: the bytes live one generation earlier
        previous.files.get_mut(&file.key).unwrap().origin = Some("20260101_000000".into());

        let (to_upload, reused) =
            diff_against_previous(&report, &previous, "20260102_000000").await;

        assert!(to_upload.is_empty());
        assert_eq!(
            reused[&file.key].origin.as_deref(),
            Some("20260101_000000"),
            "the origin must not be rewritten to the immediate previous backup"
        );
    }

    #[tokio::test]
    async fn diff_uploads_files_that_cannot_be_hashed() {
        let dir = tempfile::tempdir().unwrap();
        let file = scanned(dir.path(), "gone.txt", b"hello", Some(100));
        let report = ScanReport {
            files: vec![file.clone()],
            ..ScanReport::default()
        };
        let mut previous = previous_with("20260101_000000", &[(&file.key, 5, Some(100), "00")]);
        previous.status = BackupStatus::Completed;
        // the local file disappeared between the scan and the diff
        std::fs::remove_file(&file.path).unwrap();
        // force the hashing path (different mtime) so the read error is exercised
        let mut report = report;
        report.files[0].mtime = Some(999);

        let (to_upload, reused) =
            diff_against_previous(&report, &previous, "20260101_000000").await;

        assert!(reused.is_empty());
        assert_eq!(
            to_upload.len(),
            1,
            "unreadable files go to the transfer, which records the error"
        );
    }
}
