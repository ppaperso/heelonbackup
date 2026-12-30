//! Backup orchestration: scan the sources, transfer the files to the NAS, apply retention
//!
//! Called identically by `heelonbackup backup` (cli) and the console backup flow.

use super::{Exit, expand_tilde, remote, seal};
use crate::backup::{Excludes, ScanReport, ScannedFile, hash_file, scan};
use crate::config::{Config, SmbTarget};
use crate::error::{BackupError, Result};
use crate::storage::backup_manifest::{
    MANIFEST_FILE, NOT_TRANSFERRED, SUMMARY_FILE, issues_by_reason, new_backup_name,
};
use crate::storage::smb_client::RemoteFiles;
use crate::storage::transfer::{Item, Mode, Outcome, Transfer};
use crate::storage::{BackupManifest, BackupStatus, FileInfo, FileIssue, LocalHistory, SmbClient};
use crate::ui;
use jiff::Timestamp;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tracing::warn;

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
    print_scan_plan(
        &sources,
        &report,
        &destination,
        started.elapsed(),
        history.measured_rate(),
        request.dry_run,
    );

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
        print_nothing_to_back_up();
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
        let unreadable = tokio::task::spawn_blocking(move || readability_preflight(&files))
            .await
            .map_err(|e| {
                BackupError::io("readability preflight failed", std::io::Error::other(e))
            })?;
        print_dry_run(&report, request.list, &unreadable);
        if !unreadable.is_empty() {
            match write_fix_permissions_script(&unreadable) {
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
    print_connected(&target, config.smb.encrypt);

    // Incremental backups (configured sources only) reuse the unchanged files of the
    // previous usable backup: only new and changed files are transferred.
    let (to_upload, reused, base_name) = if config.backup.incremental && request.paths.is_empty() {
        match previous_manifest(&client, &base).await? {
            Some((prev_name, prev)) => {
                let (upload, reuse) = diff_against_previous(&report, &prev, &prev_name).await;
                print_incremental_plan(&prev_name, &reuse, &upload);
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
    print_summary(&manifest, &target);
    if !manifest.partial
        && manifest.status == BackupStatus::CompletedWithErrors
        && config.storage.retention > 0
    {
        explain_retention_kept(&config, &client, &manifest).await;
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
    } else if retention_allowed(manifest) {
        apply_retention(config, client, history, &manifest.name).await;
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

/// Display the delta of an incremental backup
fn print_incremental_plan(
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

fn retention_allowed(manifest: &BackupManifest) -> bool {
    !manifest.partial
        && manifest.status == BackupStatus::Completed
        && manifest.skipped_count == 0
        && manifest.failed_count == 0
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

/// Keep the newest `storage.retention` clean full backups (the current one included).
/// Failed, interrupted and partial backups older than the current one are removed as well,
/// unless they are newer than the oldest complete backup that is kept.
async fn apply_retention(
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

// ---- Display ----
// Every line goes through `ui::say!`: printed as-is by the CLI, shown in the
// terminal pane by the console.

/// The scanned plan: sources, file count, destination, estimate
fn print_scan_plan(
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

fn print_nothing_to_back_up() {
    ui::say!("Nothing to back up.");
}

fn print_dry_run(report: &ScanReport, list: bool, unreadable: &[FileIssue]) {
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

/// Test that every scanned file can be opened by the backup user; returns the
/// unreadable ones (root-owned files such as VM disk images fail here and would
/// fail the transfer too). Blocking I/O: callers in async context must wrap
/// this in `tokio::task::spawn_blocking`.
fn readability_preflight(files: &[ScannedFile]) -> Vec<FileIssue> {
    files
        .iter()
        .filter_map(|file| match std::fs::File::open(&file.path) {
            Ok(_) => None,
            Err(e) => Some(FileIssue {
                path: file.key.clone(),
                reason: format!("cannot read: {e}"),
            }),
        })
        .collect()
}

/// Write a script granting the current user read access to the unreadable files
/// (root-owned files such as VM disk images), so the next backup can read them.
/// Returns the script path.
fn write_fix_permissions_script(unreadable: &[FileIssue]) -> Result<PathBuf> {
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .map_err(|_| {
            BackupError::InvalidPath("cannot determine the user name for the fix script".into())
        })?;
    let dir = crate::config::Environment::detect()
        .history_dir()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    write_fix_script(&dir, &user, unreadable)
}

fn write_fix_script(dir: &Path, user: &str, unreadable: &[FileIssue]) -> Result<PathBuf> {
    let path = dir.join("fix-permissions.sh");
    let mut script = String::from(
        "#!/usr/bin/env bash\n\
         # Generated by `heelonbackup backup --dry-run`: grant the backup user read\n\
         # access to files it cannot read (root-owned files such as VM disk images).\n\
         # Review this script before running it.\n\
         set -euo pipefail\n\n",
    );
    for issue in unreadable {
        // single-quote the path, escaping embedded single quotes
        let quoted = issue.path.replace('\'', "'\\''");
        script.push_str(&format!("sudo setfacl -m u:{user}:r-- '{quoted}'\n"));
    }
    std::fs::write(&path, script)
        .map_err(|e| BackupError::io(format!("cannot write {}", path.display()), e))?;
    Ok(path)
}

fn print_connected(target: &SmbTarget, encrypt: bool) {
    ui::say!(
        "🔌 Connected to {target} (encryption: {})",
        if encrypt { "on" } else { "off" }
    );
}

/// Retention did not run: say why, and what the old backups now take on the NAS,
/// so that repeated backups with errors do not fill it up unnoticed
async fn explain_retention_kept(config: &Config, client: &SmbClient, m: &BackupManifest) {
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

fn print_summary(m: &BackupManifest, target: &SmbTarget) {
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

    fn backup(name: &str, status: BackupStatus, partial: bool) -> (String, Option<BackupManifest>) {
        let mut m = BackupManifest::new(name.into(), String::new(), String::new(), vec![]);
        m.status = status;
        m.partial = partial;
        (name.to_string(), Some(m))
    }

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
        assert!(retention_allowed(&manifest));
        manifest.skipped_count = 1;
        assert!(!retention_allowed(&manifest));

        config.backup.sources.remove(0);
        assert!(resolve_sources(&config, &BackupRequest::default(), None).is_err());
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

    #[test]
    fn preflight_reports_unreadable_files() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let readable = scanned(dir.path(), "ok.txt", b"hello", Some(1));
        let locked_path = dir.path().join("locked.txt");
        std::fs::write(&locked_path, b"secret").unwrap();
        std::fs::set_permissions(&locked_path, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::File::open(&locked_path).is_ok() {
            // running as root: permission bits are not enforced, nothing to test
            return;
        }
        let locked = ScannedFile {
            key: locked_path.to_string_lossy().into_owned(),
            path: locked_path,
            size: 6,
            mtime: Some(1),
            mode: 0o000,
        };
        let report = ScanReport {
            files: vec![readable, locked],
            ..ScanReport::default()
        };
        let unreadable = readability_preflight(&report.files);
        assert_eq!(unreadable.len(), 1);
        assert!(unreadable[0].reason.contains("ermission denied"));
    }

    #[test]
    fn fix_script_grants_read_access_to_each_unreadable_file() {
        let dir = tempfile::tempdir().unwrap();
        let issues = vec![
            FileIssue {
                path: "/home/user/disk one.qcow2".into(),
                reason: "cannot read".into(),
            },
            FileIssue {
                path: "/home/user/it's.qcow2".into(),
                reason: "cannot read".into(),
            },
        ];
        let path = write_fix_script(dir.path(), "user", &issues).unwrap();
        let script = std::fs::read_to_string(path).unwrap();
        assert!(script.starts_with("#!/usr/bin/env bash"));
        assert!(
            script.contains("sudo setfacl -m u:user:r-- '/home/user/disk one.qcow2'"),
            "paths with spaces are quoted: {script}"
        );
        assert!(
            script.contains("'/home/user/it'\\''s.qcow2'"),
            "single quotes in paths are escaped: {script}"
        );
    }
}
