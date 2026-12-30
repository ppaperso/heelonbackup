//! Restore orchestration: plan the restore from a manifest, then download the files
//!
//! Called identically by `heelonbackup restore` (cli) and the console restore flow.
//! Planning rules (safe keys, conflicts, free space, permissions) live here so they
//! are testable without a terminal.

use super::{Exit, remote};
use crate::config::{Config, is_safe_for_smbclient};
use crate::error::{BackupError, Result};
use crate::storage::backup_manifest::is_clean_absolute_path;
use crate::storage::smb_client::RemoteFiles;
use crate::storage::transfer::{Item, Mode, Outcome, Transfer};
use crate::storage::{BackupManifest, FileInfo, LocalHistory, SmbClient};
use crate::ui;
use nix::unistd::{AccessFlags, access};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

/// Parameters of a restore run, collected by the CLI or the console
#[derive(Debug, Clone, Default)]
pub struct RestoreRequest {
    /// Backup name (YYYYMMDD_HHMMSS) [default: latest]
    pub backup: Option<String>,
    /// Restore under this folder instead of the original locations
    pub target: Option<PathBuf>,
    /// Only restore this file or folder (original absolute path; repeatable)
    pub paths: Vec<String>,
    /// Check everything (NAS content, conflicts, free space, permissions) without writing anything
    pub dry_run: bool,
    /// Replace existing files that differ from the backup
    pub overwrite: bool,
    /// Print the action planned for every file
    pub list: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Create,
    Overwrite,
    /// Same size and modification time: nothing to do
    Identical,
    /// Exists and differs, kept because overwrite was not requested
    Conflict,
    /// Cannot be restored (reason in `Planned::problem`)
    Blocked,
}

struct Planned<'a> {
    key: &'a str,
    info: &'a FileInfo,
    dest: PathBuf,
    action: Action,
    problem: Option<String>,
}

/// Manifest keys must be clean absolute paths: never restore outside of the destination
fn is_valid_key(key: &str) -> bool {
    is_clean_absolute_path(key) && is_safe_for_smbclient(key)
}

fn matches_prefix(key: &str, prefixes: &[String]) -> bool {
    prefixes.is_empty()
        || prefixes.iter().any(|p| {
            let p = p.trim_end_matches('/');
            p.is_empty() || key == p || key.strip_prefix(p).is_some_and(|r| r.starts_with('/'))
        })
}

fn destination(key: &str, target: Option<&Path>) -> PathBuf {
    match target {
        Some(t) => t.join(key.trim_start_matches('/')),
        None => PathBuf::from(key),
    }
}

/// Reject any existing ancestor of `dest` that is a symbolic link: creating
/// folders or moving a file into place would otherwise write through it,
/// outside of the restore target.
fn symlink_ancestor_problem(dest: &Path) -> Option<String> {
    for ancestor in dest.ancestors().skip(1) {
        match fs::symlink_metadata(ancestor) {
            Ok(meta) if meta.is_symlink() => {
                return Some(format!("{} is a symbolic link", ancestor.display()));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Some(format!("cannot check {}: {e}", ancestor.display())),
        }
    }
    None
}

/// Same check, memoized per parent folder: every file of a folder shares the
/// same ancestor chain.
fn cached_symlink_ancestor_problem(
    dest: &Path,
    cache: &mut HashMap<PathBuf, Option<String>>,
) -> Option<String> {
    let parent = dest.parent().unwrap_or(Path::new("/")).to_path_buf();
    cache
        .entry(parent)
        .or_insert_with(|| symlink_ancestor_problem(dest))
        .clone()
}

fn classify(dest: &Path, info: &FileInfo, overwrite: bool) -> (Action, Option<String>) {
    match fs::symlink_metadata(dest) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Action::Create, None),
        Err(e) => (
            Action::Blocked,
            Some(format!("cannot check destination: {e}")),
        ),
        Ok(meta) if meta.is_dir() => (
            Action::Blocked,
            Some("a directory exists at the destination".into()),
        ),
        Ok(meta) => {
            let same = meta.is_file()
                && meta.len() == info.size
                && info.mtime.is_none_or(|t| t == meta.mtime());
            if same {
                (Action::Identical, None)
            } else if overwrite {
                (Action::Overwrite, None)
            } else {
                (Action::Conflict, None)
            }
        }
    }
}

/// A symbolic link to recreate (links are restored after the files)
struct PlannedLink<'a> {
    key: &'a str,
    target: &'a str,
    dest: PathBuf,
    action: Action,
    problem: Option<String>,
}

fn classify_link(dest: &Path, target: &str, overwrite: bool) -> (Action, Option<String>) {
    match fs::symlink_metadata(dest) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Action::Create, None),
        Err(e) => (
            Action::Blocked,
            Some(format!("cannot check destination: {e}")),
        ),
        Ok(meta) if meta.is_dir() => (
            Action::Blocked,
            Some("a directory exists at the destination".into()),
        ),
        Ok(meta)
            if meta.is_symlink() && fs::read_link(dest).is_ok_and(|t| t.as_os_str() == target) =>
        {
            (Action::Identical, None)
        }
        Ok(_) if overwrite => (Action::Overwrite, None),
        Ok(_) => (Action::Conflict, None),
    }
}

fn plan_links<'a>(
    manifest: &'a BackupManifest,
    request: &RestoreRequest,
    target: Option<&Path>,
) -> Vec<PlannedLink<'a>> {
    let mut ancestor_cache: HashMap<PathBuf, Option<String>> = HashMap::new();
    manifest
        .links
        .iter()
        .filter(|(key, _)| matches_prefix(key, &request.paths))
        .map(|(key, link_target)| {
            let dest = destination(key, target);
            let (action, problem) = if !is_valid_key(key) {
                (Action::Blocked, Some("unsafe path in manifest".to_string()))
            } else if let Some(problem) =
                cached_symlink_ancestor_problem(&dest, &mut ancestor_cache)
            {
                (Action::Blocked, Some(problem))
            } else {
                classify_link(&dest, link_target, request.overwrite)
            };
            PlannedLink {
                key,
                target: link_target,
                dest,
                action,
                problem,
            }
        })
        .collect()
}

/// Create the link next to its destination, then rename it into place: an existing
/// file or link is replaced atomically, a directory never is. The temporary name is
/// random: `symlink()` fails rather than following a pre-planted entry.
fn restore_link(link: &PlannedLink<'_>) -> std::result::Result<(), String> {
    let parent = link.dest.parent().unwrap_or(Path::new("/"));
    if let Some(problem) = symlink_ancestor_problem(&link.dest) {
        return Err(problem);
    }
    fs::create_dir_all(parent).map_err(|e| format!("cannot create folder: {e}"))?;
    let part = parent.join(format!(
        ".heelonbackup-link-{}.part",
        &uuid::Uuid::new_v4().simple().to_string()[..12]
    ));
    std::os::unix::fs::symlink(link.target, &part)
        .map_err(|e| format!("cannot create symbolic link: {e}"))?;
    fs::rename(&part, &link.dest).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("cannot move symbolic link into place: {e}")
    })
}

fn first_existing_ancestor(path: &Path) -> Option<&Path> {
    path.ancestors()
        .skip(1)
        .find(|p| p.symlink_metadata().is_ok())
}

/// Free space and write permission checks for the files to restore.
/// Returns the blocking problems and the per-device space report (for display).
fn check_destinations(plan: &mut [Planned<'_>]) -> (Vec<String>, Vec<(PathBuf, u64, u64)>) {
    let mut problems = Vec::new();
    // device -> (mount point example, bytes needed, bytes available)
    let mut space: BTreeMap<u64, (PathBuf, u64, u64)> = BTreeMap::new();
    let mut checked: HashMap<PathBuf, Option<String>> = HashMap::new();
    for p in plan
        .iter_mut()
        .filter(|p| matches!(p.action, Action::Create | Action::Overwrite))
    {
        let Some(ancestor) = first_existing_ancestor(&p.dest) else {
            p.action = Action::Blocked;
            p.problem = Some("no existing parent folder".into());
            continue;
        };
        let problem = checked
            .entry(ancestor.to_path_buf())
            .or_insert_with(|| {
                let meta = match fs::metadata(ancestor) {
                    Ok(meta) => meta,
                    Err(e) => return Some(format!("cannot access {}: {e}", ancestor.display())),
                };
                if !meta.is_dir() {
                    return Some(format!("{} is not a folder", ancestor.display()));
                }
                if access(ancestor, AccessFlags::W_OK | AccessFlags::X_OK).is_err() {
                    return Some(format!("{} is not writable", ancestor.display()));
                }
                let available = nix::sys::statvfs::statvfs(ancestor)
                    .map(|s| s.blocks_available() * s.fragment_size())
                    .unwrap_or(u64::MAX);
                space
                    .entry(meta.dev())
                    .or_insert((ancestor.to_path_buf(), 0, available));
                None
            })
            .clone();
        if let Some(problem) = problem {
            p.action = Action::Blocked;
            p.problem = Some(problem);
            continue;
        }
        if let Ok(meta) = fs::metadata(ancestor)
            && let Some(entry) = space.get_mut(&meta.dev())
        {
            entry.1 += p.info.size;
        }
    }
    let mut ok = Vec::new();
    for (path, needed, available) in space.values() {
        // keep a small margin for the temporary files and the file system
        if needed.saturating_add(needed / 100) > *available {
            problems.push(format!(
                "not enough free space on the file system of {}: {} needed, {} available",
                path.display(),
                ui::bytes(*needed),
                ui::bytes(*available)
            ));
        } else {
            ok.push((path.clone(), *needed, *available));
        }
    }
    (problems, ok)
}

pub async fn run(config: &Config, request: RestoreRequest) -> Result<Exit> {
    let target = match &request.target {
        Some(t) => {
            Some(std::path::absolute(t).map_err(|e| BackupError::io("invalid --target", e))?)
        }
        None => None,
    };
    let client = remote::connect(config).await?;
    let manifest = remote::resolve_backup(&client, config, request.backup.as_deref()).await?;

    let selected: Vec<(&String, &FileInfo)> = manifest
        .files
        .iter()
        .filter(|(k, _)| matches_prefix(k, &request.paths))
        .collect();
    let mut links = plan_links(&manifest, &request, target.as_deref());
    if selected.is_empty() && links.is_empty() {
        return Err(BackupError::BackupNotFound(format!(
            "no file of backup {} matches {}",
            manifest.name,
            request.paths.join(", ")
        )));
    }

    let remote_files = if selected.is_empty() {
        RemoteFiles::default()
    } else {
        let spinner = ui::spinner("Checking the backup on the NAS...");
        let listed = remote::list_file_entries(&client, &manifest).await;
        spinner.finish_and_clear();
        RemoteFiles::new(listed?)
    };

    let mut plan: Vec<Planned<'_>> = Vec::with_capacity(selected.len());
    let mut ancestor_cache: HashMap<PathBuf, Option<String>> = HashMap::new();
    for (key, info) in selected {
        let dest = destination(key, target.as_deref());
        let (action, problem) = if !is_valid_key(key) {
            (Action::Blocked, Some("unsafe path in manifest".to_string()))
        } else if let Some(problem) = cached_symlink_ancestor_problem(&dest, &mut ancestor_cache) {
            (Action::Blocked, Some(problem))
        } else {
            match remote_files.size(&manifest.remote_path(key)) {
                None => (Action::Blocked, Some("missing on the NAS".to_string())),
                Some(size) if size != info.size => (
                    Action::Blocked,
                    Some(format!("{size} bytes on the NAS, {} expected", info.size)),
                ),
                Some(_) => classify(&dest, info, request.overwrite),
            }
        };
        plan.push(Planned {
            key,
            info,
            dest,
            action,
            problem,
        });
    }

    print_plan_header(&manifest, target.as_deref(), request.dry_run);
    let (space_problems, space_ok) = check_destinations(&mut plan);
    print_free_space_ok(&space_ok);
    print_plan(&plan, &manifest, request.list);
    print_links_plan(&links, request.list);
    print_space_problems(&space_problems);

    let to_restore: Vec<&Planned<'_>> = plan
        .iter()
        .filter(|p| matches!(p.action, Action::Create | Action::Overwrite))
        .collect();
    links.retain(|l| l.action != Action::Identical);
    let link_count = |a: Action| links.iter().filter(|l| l.action == a).count();
    let links_to_restore = link_count(Action::Create) + link_count(Action::Overwrite);
    let blocked =
        plan.iter().filter(|p| p.action == Action::Blocked).count() + link_count(Action::Blocked);
    let conflicts =
        plan.iter().filter(|p| p.action == Action::Conflict).count() + link_count(Action::Conflict);
    let identical = plan
        .iter()
        .filter(|p| p.action == Action::Identical)
        .count();
    let nothing_possible =
        to_restore.is_empty() && links_to_restore == 0 && identical == 0 && blocked > 0;

    if request.dry_run {
        return Ok(print_dry_run_result(
            space_problems.is_empty(),
            nothing_possible,
            blocked,
            conflicts,
        ));
    }
    if !space_problems.is_empty() {
        return Err(BackupError::InvalidPath(space_problems.join("; ")));
    }
    if to_restore.is_empty() && links_to_restore == 0 {
        print_nothing_to_restore();
        return Ok(match (nothing_possible, blocked + conflicts) {
            (true, _) => Exit::Failure,
            (false, 0) => Exit::Success,
            (false, _) => Exit::Warnings,
        });
    }

    links.retain(|l| matches!(l.action, Action::Create | Action::Overwrite));
    execute(
        config,
        &client,
        &manifest,
        &to_restore,
        &links,
        blocked,
        conflicts,
    )
    .await
}

async fn execute(
    config: &Config,
    client: &SmbClient,
    manifest: &BackupManifest,
    to_restore: &[&Planned<'_>],
    links: &[PlannedLink<'_>],
    blocked: usize,
    conflicts: usize,
) -> Result<Exit> {
    let started = std::time::Instant::now();
    let mut failures: Vec<(String, String)> = Vec::new();
    let mut items = Vec::new();
    let mut planned = Vec::new();
    for p in to_restore.iter() {
        let parent = p.dest.parent().unwrap_or(Path::new("/"));
        // Re-check at execution time: the plan was validated earlier, but a
        // symlink planted in between must not redirect the download.
        if let Some(problem) = symlink_ancestor_problem(&p.dest) {
            failures.push((p.dest.display().to_string(), problem));
            continue;
        }
        if let Err(e) = fs::create_dir_all(parent) {
            failures.push((
                p.dest.display().to_string(),
                format!("cannot create folder: {e}"),
            ));
            continue;
        }
        // Random, exclusively created temporary file: a predictable name in a
        // shared folder could be pre-planted as a symlink and make smbclient
        // write through it, outside of the restore target.
        let tmp = match tempfile::NamedTempFile::new_in(parent) {
            Ok(tmp) => tmp,
            Err(e) => {
                failures.push((
                    p.dest.display().to_string(),
                    format!("cannot create temporary file: {e}"),
                ));
                continue;
            }
        };
        let Some(local) = tmp.path().to_str().filter(|s| is_safe_for_smbclient(s)) else {
            failures.push((
                p.dest.display().to_string(),
                "unsupported destination path".into(),
            ));
            continue;
        };
        items.push(Item {
            local: local.to_string(),
            remote: manifest.remote_path(p.key),
            size: p.info.size,
        });
        planned.push((*p, tmp));
    }

    let total: u64 = items.iter().map(|i| i.size).sum();
    let pb = ui::transfer_bar(total, "Restoring");
    let transfer = Transfer::new(items, pb.clone());
    let interrupted = tokio::select! {
        () = transfer.run(client, Mode::Download { discard: false }, config.backup.workers) => false,
        () = super::interrupted() => true,
    };
    pb.finish_and_clear();

    let mut restored = 0u64;
    let mut restored_bytes = 0u64;
    for ((p, tmp), outcome) in planned.iter().zip(transfer.outcomes()) {
        let result = match outcome {
            Some(Outcome::Done { sha256, .. }) if sha256 == p.info.sha256 => {
                finalize(tmp.path(), p)
            }
            Some(Outcome::Done { .. }) => {
                Err("checksum mismatch: the copy on the NAS is corrupted".into())
            }
            Some(Outcome::Failed { reason, .. }) => Err(reason),
            None => Err(if interrupted {
                "not restored: interrupted".to_string()
            } else {
                format!(
                    "not restored: {}",
                    transfer.fatal_error().unwrap_or_default()
                )
            }),
        };
        match result {
            Ok(()) => {
                restored += 1;
                restored_bytes += p.info.size;
            }
            // the NamedTempFile removes the partial download on drop
            Err(reason) => {
                failures.push((p.dest.display().to_string(), reason));
            }
        }
    }

    // Links last: no file above is ever written through a link restored here
    let mut restored_links = 0u64;
    if !interrupted {
        for link in links.iter() {
            match restore_link(link) {
                Ok(()) => restored_links += 1,
                Err(reason) => failures.push((link.dest.display().to_string(), reason)),
            }
        }
    }

    print_restore_summary(
        restored,
        restored_bytes,
        restored_links,
        started.elapsed(),
        conflicts,
        blocked,
        &failures,
        interrupted,
    );

    Ok(if interrupted {
        Exit::Interrupted
    } else if failures.is_empty() && blocked == 0 {
        Exit::Success
    } else if restored + restored_links > 0 {
        Exit::Warnings
    } else {
        Exit::Failure
    })
}

/// Restore permissions and modification time, then atomically move the file in place
fn finalize(part: &Path, p: &Planned<'_>) -> std::result::Result<(), String> {
    let err = |what: &str, e: std::io::Error| format!("{what}: {e}");
    if let Some(mode) = p.info.mode {
        // never restore setuid/setgid bits
        fs::set_permissions(part, fs::Permissions::from_mode(mode & 0o1777))
            .map_err(|e| err("cannot set permissions", e))?;
    }
    if let Some(mtime) = p.info.mtime.and_then(|t| u64::try_from(t).ok()) {
        let file = fs::OpenOptions::new()
            .write(true)
            .open(part)
            .map_err(|e| err("cannot open restored file", e))?;
        file.set_modified(UNIX_EPOCH + Duration::from_secs(mtime))
            .map_err(|e| err("cannot set modification time", e))?;
    }
    fs::rename(part, &p.dest).map_err(|e| err("cannot move file into place", e))
}

// ---- Display ----
// Every line goes through `ui::say!`: printed as-is by the CLI, shown in the
// terminal pane by the console.

/// Header of the restore plan: backup, destination
fn print_plan_header(manifest: &BackupManifest, target: Option<&Path>, dry_run: bool) {
    ui::say!(
        "🔁 Restore plan{}",
        if dry_run {
            " (dry run: nothing will be written)"
        } else {
            ""
        }
    );
    ui::say!("{}", ui::RULE);
    ui::say!(
        "  Backup:          {} ({}, {} from {}, {})",
        manifest.name,
        ui::date(manifest.started_at),
        ui::age(manifest.started_at),
        manifest.hostname,
        manifest.status.label()
    );
    ui::say!(
        "  Destination:     {}",
        target.map_or("original locations".to_string(), |t| t
            .display()
            .to_string())
    );
}

/// One line per file system with enough free space
fn print_free_space_ok(space_ok: &[(PathBuf, u64, u64)]) {
    for (path, needed, available) in space_ok {
        ui::say!(
            "  Free space:      OK on {} ({} needed, {} available)",
            path.display(),
            ui::bytes(*needed),
            ui::bytes(*available)
        );
    }
}

/// Counts per action, then optionally every planned file
fn print_plan(plan: &[Planned<'_>], manifest: &BackupManifest, list: bool) {
    let count = |a: Action| plan.iter().filter(|p| p.action == a).collect::<Vec<_>>();
    let create = count(Action::Create);
    let overwrite = count(Action::Overwrite);
    let restore_bytes: u64 = create.iter().chain(&overwrite).map(|p| p.info.size).sum();
    ui::say!(
        "  To restore:      {} files ({}){}",
        create.len() + overwrite.len(),
        ui::bytes(restore_bytes),
        if overwrite.is_empty() {
            String::new()
        } else {
            format!(", {} will replace an existing file", overwrite.len())
        }
    );
    let identical = count(Action::Identical);
    if !identical.is_empty() {
        ui::say!(
            "  Already present: {} identical files (skipped)",
            identical.len()
        );
    }
    let conflicts = count(Action::Conflict);
    if !conflicts.is_empty() {
        ui::say!(
            "  ⚠️  Conflicts:    {} existing files differ and will be kept (use --overwrite to replace them)",
            conflicts.len()
        );
        if !list {
            ui::print_limited(&conflicts, 10, |p| p.dest.display().to_string());
        }
    }
    let blocked = count(Action::Blocked);
    if !blocked.is_empty() {
        ui::say!("  ❌ Cannot restore: {} files", blocked.len());
        if !list {
            ui::print_limited(&blocked, 10, |p| {
                format!("{}: {}", p.key, p.problem.as_deref().unwrap_or("?"))
            });
        }
    }
    if manifest.failed_count > 0 {
        ui::say!(
            "  ℹ️  {} files had failed during this backup and are not in it",
            manifest.failed_count
        );
    }
    ui::say!(
        "  Estimated time:  {}",
        ui::estimate(restore_bytes, LocalHistory::open().measured_rate())
    );
    if list {
        for p in plan {
            let label = match p.action {
                Action::Create => "restore  ",
                Action::Overwrite => "overwrite",
                Action::Identical => "identical",
                Action::Conflict => "conflict ",
                Action::Blocked => "BLOCKED  ",
            };
            let problem = p
                .problem
                .as_deref()
                .map(|r| format!("  ({r})"))
                .unwrap_or_default();
            ui::say!("    {label} {}{problem}", p.dest.display());
        }
    }
}

/// Symbolic links of the plan: counts per action, then optionally every link
fn print_links_plan(links: &[PlannedLink<'_>], list: bool) {
    if links.is_empty() {
        return;
    }
    let count = |a: Action| links.iter().filter(|l| l.action == a).count();
    let mut parts = vec![format!(
        "{} to recreate",
        count(Action::Create) + count(Action::Overwrite)
    )];
    for (action, label) in [
        (Action::Identical, "already present"),
        (Action::Conflict, "differ and will be kept"),
        (Action::Blocked, "cannot be restored"),
    ] {
        if count(action) > 0 {
            parts.push(format!("{} {label}", count(action)));
        }
    }
    ui::say!("  Links:           {}", parts.join(", "));
    if !list {
        let blocked: Vec<_> = links
            .iter()
            .filter(|l| l.action == Action::Blocked)
            .collect();
        ui::print_limited(&blocked, 10, |l| {
            format!("{}: {}", l.key, l.problem.as_deref().unwrap_or("?"))
        });
        return;
    }
    for l in links {
        let label = match l.action {
            Action::Create => "link     ",
            Action::Overwrite => "overwrite",
            Action::Identical => "identical",
            Action::Conflict => "conflict ",
            Action::Blocked => "BLOCKED  ",
        };
        let problem = l
            .problem
            .as_deref()
            .map(|r| format!("  ({r})"))
            .unwrap_or_default();
        ui::say!("    {label} {} -> {}{problem}", l.dest.display(), l.target);
    }
}

/// Blocking free-space problems, then the closing rule
fn print_space_problems(problems: &[String]) {
    for problem in problems {
        ui::say!("  ❌ {problem}");
    }
    ui::say!("{}", ui::RULE);
}

/// Verdict of a dry run, printed; also returns the matching exit code
fn print_dry_run_result(
    space_ok: bool,
    nothing_possible: bool,
    blocked: usize,
    conflicts: usize,
) -> Exit {
    let (icon, text, exit) = if !space_ok || nothing_possible {
        ("❌", "the restore would fail", Exit::Failure)
    } else if blocked > 0 || conflicts > 0 {
        (
            "⚠️",
            "the restore would be partial (see above)",
            Exit::Warnings,
        )
    } else {
        ("✅", "the restore would succeed", Exit::Success)
    };
    ui::say!("{icon} Dry run: {text}.");
    exit
}

fn print_nothing_to_restore() {
    ui::say!("Nothing to restore.");
}

/// Final report of a restore
#[allow(clippy::too_many_arguments)]
fn print_restore_summary(
    restored: u64,
    restored_bytes: u64,
    restored_links: u64,
    elapsed: Duration,
    conflicts: usize,
    blocked: usize,
    failures: &[(String, String)],
    interrupted: bool,
) {
    let (icon, title) = if interrupted {
        ("⏹", "Restore interrupted")
    } else if failures.is_empty() && blocked == 0 {
        ("✅", "Restore completed successfully")
    } else if restored + restored_links > 0 {
        ("⚠️", "Restore completed with errors")
    } else {
        ("❌", "Restore FAILED")
    };
    ui::say!("{}", ui::RULE);
    ui::say!("{icon} {title}");
    ui::say!("{}", ui::RULE);
    ui::say!(
        "  Restored:        {restored} files ({}), checksums verified",
        ui::bytes(restored_bytes)
    );
    if restored_links > 0 {
        ui::say!("  Links:           {restored_links} symbolic links recreated");
    }
    ui::say!("  Duration:        {}", ui::duration(elapsed));
    if conflicts > 0 {
        ui::say!("  Kept (conflict): {conflicts}");
    }
    if blocked > 0 {
        ui::say!("  Not restorable:  {blocked}");
    }
    if !failures.is_empty() {
        ui::say!("  Failed:          {}", failures.len());
        ui::print_limited(failures, 10, |(p, r)| format!("{p}: {r}"));
    }
    ui::say!("{}", ui::RULE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_keys() {
        assert!(is_valid_key("/home/u/a b.txt"));
        assert!(!is_valid_key("home/u/a"));
        assert!(!is_valid_key("/home/../etc/passwd"));
        assert!(!is_valid_key("/home/./u"));
        assert!(!is_valid_key("/"));
        assert!(!is_valid_key("/a\"b"));
    }

    #[test]
    fn prefixes() {
        let p = vec!["/home/u/Docs/".to_string()];
        assert!(matches_prefix("/home/u/Docs/a.txt", &p));
        assert!(matches_prefix("/home/u/Docs", &p));
        assert!(!matches_prefix("/home/u/Docs2/a.txt", &p));
        assert!(matches_prefix("/x", &[]));
    }

    #[test]
    fn links_are_planned_and_recreated_without_replacing_directories() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("restore");
        let mut manifest = BackupManifest::new("n".into(), "b/n".into(), "//h/s".into(), vec![]);
        manifest.add_links(BTreeMap::from([
            ("/home/u/bin/tool".to_string(), "../apps/tool".to_string()),
            ("/home/u/same".to_string(), "target".to_string()),
            ("/home/u/file".to_string(), "/etc/hosts".to_string()),
            ("/home/u/dir".to_string(), "elsewhere".to_string()),
            ("/home/u/../escape".to_string(), "x".to_string()),
            ("/other/link".to_string(), "y".to_string()),
        ]));
        let home = root.join("home/u");
        fs::create_dir_all(home.join("dir")).unwrap();
        std::os::unix::fs::symlink("target", home.join("same")).unwrap();
        fs::write(home.join("file"), b"regular").unwrap();

        let request = RestoreRequest {
            paths: vec!["/home/u".into()],
            ..Default::default()
        };
        let plan = plan_links(&manifest, &request, Some(&root));
        let action = |key: &str| plan.iter().find(|l| l.key == key).unwrap().action;
        assert_eq!(plan.len(), 5, "/other/link is outside the requested paths");
        assert_eq!(action("/home/u/bin/tool"), Action::Create);
        assert_eq!(action("/home/u/same"), Action::Identical);
        assert_eq!(action("/home/u/file"), Action::Conflict);
        assert_eq!(action("/home/u/dir"), Action::Blocked);
        assert_eq!(action("/home/u/../escape"), Action::Blocked);

        let overwrite = RestoreRequest {
            overwrite: true,
            ..request
        };
        let plan = plan_links(&manifest, &overwrite, Some(&root));
        for link in plan
            .iter()
            .filter(|l| matches!(l.action, Action::Create | Action::Overwrite))
        {
            restore_link(link).unwrap();
        }
        assert_eq!(
            fs::read_link(home.join("bin/tool")).unwrap(),
            PathBuf::from("../apps/tool")
        );
        assert_eq!(
            fs::read_link(home.join("file")).unwrap(),
            PathBuf::from("/etc/hosts")
        );
        assert!(home.join("dir").is_dir());
        assert!(
            fs::read_dir(home.join("bin")).unwrap().all(|e| !e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".part")),
            "no temporary link may be left behind"
        );
        // restoring again finds everything in place
        let again = plan_links(&manifest, &overwrite, Some(&root));
        assert_eq!(
            again
                .iter()
                .filter(|l| l.action == Action::Identical)
                .count(),
            3
        );
    }

    #[test]
    fn destinations() {
        assert_eq!(
            destination("/home/u/a", Some(Path::new("/tmp/r"))),
            PathBuf::from("/tmp/r/home/u/a")
        );
        assert_eq!(destination("/home/u/a", None), PathBuf::from("/home/u/a"));
    }

    #[test]
    fn symlink_ancestors_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("restore");
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink("/etc", root.join("link")).unwrap();

        assert!(symlink_ancestor_problem(&root.join("link/passwd")).is_some());
        assert!(symlink_ancestor_problem(&root.join("ok/file.txt")).is_none());

        let mut cache = HashMap::new();
        assert!(cached_symlink_ancestor_problem(&root.join("link/passwd"), &mut cache).is_some());
        assert!(cached_symlink_ancestor_problem(&root.join("ok/file.txt"), &mut cache).is_none());
        // a file and a link of the same folder share the cached verdict
        assert!(cached_symlink_ancestor_problem(&root.join("link/other"), &mut cache).is_some());
    }

    #[test]
    fn plan_links_blocks_symlinked_ancestors() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("restore");
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink("/etc", root.join("link")).unwrap();
        let mut manifest = BackupManifest::new("n".into(), "b/n".into(), "//h/s".into(), vec![]);
        manifest.add_links(BTreeMap::from([
            ("/link/x".to_string(), "y".to_string()),
            ("/ok/x".to_string(), "y".to_string()),
        ]));

        let plan = plan_links(&manifest, &RestoreRequest::default(), Some(&root));
        let action = |key: &str| plan.iter().find(|l| l.key == key).unwrap().action;
        assert_eq!(action("/link/x"), Action::Blocked);
        assert_eq!(action("/ok/x"), Action::Create);
    }

    #[test]
    fn restore_link_refuses_symlinked_ancestors() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("restore");
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink("/etc", root.join("link")).unwrap();
        let link = PlannedLink {
            key: "/link/x",
            target: "y",
            dest: root.join("link/x"),
            action: Action::Create,
            problem: None,
        };

        let err = restore_link(&link).unwrap_err();
        assert!(err.contains("symbolic link"), "unexpected error: {err}");
        assert!(
            fs::symlink_metadata(root.join("link/x")).is_err(),
            "nothing may be written through the symlinked folder"
        );
    }
}
