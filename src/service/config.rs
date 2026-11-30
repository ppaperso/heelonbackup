//! Configuration actions shared by `heelonbackup config` (cli) and the console config flow

use super::{Exit, expand_tilde};
use crate::backup::Excludes;
use crate::config::{Config, PASSWORD_ENV, SmbTarget};
use crate::error::{BackupError, ConfigError, Result};
use crate::ui;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Configuration action, without the clap parsing
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Create the configuration file (interactive when run in a terminal)
    Init { force: bool },
    /// Print the configuration (password hidden)
    Show,
    /// Open the configuration in $VISUAL / $EDITOR, then validate it
    Edit,
    /// Validate the configuration file and resolve the configured sources (no network access)
    Check,
    /// List the configured sources (found on disk or missing) and the exclude patterns
    Sources,
    /// Print the path of the configuration file
    Path,
}

pub fn run(path: &Path, action: Option<Action>) -> Result<Exit> {
    let action = action.unwrap_or(if path.exists() {
        Action::Show
    } else {
        Action::Init { force: false }
    });
    match action {
        Action::Init { force } => init(path, force),
        Action::Show => show(path),
        Action::Edit => edit(path),
        Action::Check => check(path),
        Action::Sources => sources(path),
        Action::Path => {
            print_config_path(path);
            Ok(Exit::Success)
        }
    }
}

/// Validate the configuration file: parse + validate + exclude patterns + sources exist.
/// Prints a summary and a final verdict; no network access (use `list` for that).
fn check(path: &Path) -> Result<Exit> {
    let config = Config::load_for_check(path)?;
    Excludes::new(&config.backup.excludes)?; // exclude patterns must compile
    if !matches!(
        config.log_level.as_str(),
        "error" | "warn" | "info" | "debug" | "trace"
    ) {
        return Err(ConfigError::Invalid(
            "log_level must be error, warn, info, debug or trace".into(),
        )
        .into());
    }
    let (found, missing) = resolve_sources(&config);
    let target = SmbTarget::parse(&config.smb.url)?;
    print_check_summary(path, &config, &target, &found);
    print_sealed_sources(&config);
    let sealed = match config
        .sealed
        .as_ref()
        .map(super::seal::Plan::new)
        .transpose()
    {
        Ok(plan) => plan,
        Err(error) => {
            if !missing.is_empty() {
                print_check_missing(&missing);
            }
            return Err(error);
        }
    };
    let missing: Vec<_> = missing
        .into_iter()
        .filter(|(source, error)| {
            error.kind() != std::io::ErrorKind::NotFound
                || sealed
                    .as_ref()
                    .and_then(|plan| plan.pending_source(&expand_tilde(source)))
                    .is_none()
        })
        .collect();
    if missing.is_empty() {
        print_check_ok();
        Ok(Exit::Success)
    } else {
        print_check_missing(&missing);
        Ok(Exit::Failure)
    }
}

/// List the configured sources: success when they all exist, warnings otherwise
fn sources(path: &Path) -> Result<Exit> {
    let config = Config::load(path)?;
    Ok(if print_sources(&config, true) {
        Exit::Success
    } else {
        Exit::Warnings
    })
}

/// Print every configured source (✓ found on disk, ✗ missing) and the exclude
/// patterns (or only their count, so a long exclude list does not hide the
/// sources); returns true when all the sources exist. Shared with the console
/// backup flow, so the user sees what "configured sources" means before choosing.
pub(crate) fn print_sources(config: &Config, list_excludes: bool) -> bool {
    let sources = &config.backup.sources;
    ui::say!("📁 Configured sources ({})", sources.len());
    let mut all_found = true;
    for source in sources {
        match expand_tilde(source).canonicalize() {
            Ok(p) if p.as_os_str() == source.as_str() => ui::say!("    ✓ {source}"),
            Ok(p) => ui::say!("    ✓ {source}  →  {}", p.display()),
            Err(_)
                if config
                    .sealed
                    .as_ref()
                    .is_some_and(|sealed| source == &sealed.staging_dir) =>
            {
                ui::say!("    ✓ {source}  (created automatically by seal)");
            }
            Err(_) => {
                all_found = false;
                ui::say!("    ✗ {source}  (not found: it will be skipped)");
            }
        }
    }
    if let Some(sealed) = &config.sealed {
        ui::say!("Encrypted archives are included automatically in full backups:");
        for item in &sealed.items {
            ui::say!(
                "    {} -> {}/{} (never transferred as plaintext)",
                item.path,
                sealed.staging_dir,
                item.archive
            );
        }
    }
    if sources.is_empty() {
        all_found = false;
        ui::say!("    (none: set backup.sources in the configuration)");
    }
    let excludes = &config.backup.excludes;
    if list_excludes {
        ui::say!("🚫 Exclude patterns ({})", excludes.len());
        for pattern in excludes {
            ui::say!("    • {pattern}");
        }
    } else {
        ui::say!(
            "🚫 {} exclude pattern(s) apply (list: `heelonbackup config sources`)",
            excludes.len()
        );
    }
    all_found
}

/// Resolve the configured backup sources and retain the reason for failures.
fn resolve_sources(config: &Config) -> (Vec<PathBuf>, Vec<(String, std::io::Error)>) {
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for source in &config.backup.sources {
        let path = expand_tilde(source);
        let resolved = if !path.is_absolute() {
            Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "path must be absolute or start with ~/",
            ))
        } else {
            path.canonicalize().and_then(|path| {
                let metadata = std::fs::metadata(&path)?;
                if metadata.is_file() || metadata.is_dir() {
                    Ok(path)
                } else {
                    Err(std::io::Error::other("not a regular file or directory"))
                }
            })
        };
        match resolved {
            Ok(p) => found.push(p),
            Err(error) => missing.push((source.clone(), error)),
        }
    }
    found.sort();
    (found, missing)
}

/// Read one line from stdin, `default` when empty
// CLI only (`config init`): the console never asks questions on stdin
fn ask(question: &str, default: &str) -> Result<String> {
    print!("{question} [{default}]: ");
    std::io::stdout().flush().ok();
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|e| BackupError::io("cannot read answer", e))?;
    let line = line.trim();
    Ok(if line.is_empty() { default } else { line }.to_string())
}

fn init(path: &Path, force: bool) -> Result<Exit> {
    if path.exists() && !force {
        return Err(ConfigError::Invalid(format!(
            "{} already exists (use `config init --force` to replace it, or `config edit`)",
            path.display()
        ))
        .into());
    }
    let mut config = Config::default();
    if std::io::stdin().is_terminal() {
        print_creating(path);
        loop {
            let url = ask(
                "NAS share URL (smb://host[:port]/share[/folder])",
                &config.smb.url,
            )?;
            match SmbTarget::parse(&url) {
                Ok(_) => {
                    config.smb.url = url;
                    break;
                }
                Err(e) => print_url_error(&e),
            }
        }
        config.smb.username = ask("SMB user", &config.smb.username)?;
        let sources = ask(
            "Folders/files to back up (comma separated)",
            &config.backup.sources.join(","),
        )?;
        config.backup.sources = sources
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    config.validate()?;
    config.save(path)?;
    print_config_written(path);
    Ok(Exit::Success)
}

fn show(path: &Path) -> Result<Exit> {
    let mut config = Config::load(path)?;
    if config.smb.password.is_some() {
        config.smb.password = Some("********".into());
    }
    let json = serde_json::to_string_pretty(&config)?;
    let warning = Config::permission_warning(path, &Config::load(path)?);
    print_config(path, &json, warning.as_deref());
    Ok(Exit::Success)
}

fn edit(path: &Path) -> Result<Exit> {
    if !path.exists() {
        Config::default().save(path)?;
    }
    let editor = std::env::var("VISUAL")
        .or_else(|_| std::env::var("EDITOR"))
        .ok()
        .filter(|e| !e.trim().is_empty());
    let candidates: Vec<Vec<String>> = match editor {
        Some(e) => vec![e.split_whitespace().map(String::from).collect()],
        None => vec![vec!["nano".into()], vec!["vi".into()]],
    };
    let mut launched = false;
    for cmd in candidates {
        match Command::new(&cmd[0]).args(&cmd[1..]).arg(path).status() {
            Ok(_) => {
                launched = true;
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(BackupError::io(format!("cannot run {}", cmd[0]), e)),
        }
    }
    if !launched {
        return Err(ConfigError::Invalid("no editor found: set $EDITOR".into()).into());
    }
    match Config::load(path) {
        Ok(_) => {
            print_config_valid();
            Ok(Exit::Success)
        }
        Err(e) => {
            print_config_invalid(&e);
            Ok(Exit::Failure)
        }
    }
}

// ---- Display ----
// Every line goes through `ui::say!`: printed as-is by the CLI, shown in the
// terminal pane by the console.

fn print_config_path(path: &Path) {
    ui::say!("{}", path.display());
}

fn print_creating(path: &Path) {
    ui::say!("Creating {}", path.display());
}

fn print_url_error(e: &ConfigError) {
    ui::say!("  {e}");
}

fn print_config_written(path: &Path) {
    ui::say!("✅ Configuration written to {} (mode 600)", path.display());
    ui::say!(
        "   The password is not stored: it is asked at each run, or read from {PASSWORD_ENV}."
    );
    ui::say!("   Next: `heelonbackup backup --dry-run` to check the setup.");
}

/// The configuration file content (password masked), with an optional permissions warning
fn print_config(path: &Path, json: &str, warning: Option<&str>) {
    ui::say!("# {}", path.display());
    ui::say!("{json}");
    if let Some(warning) = warning {
        ui::say!("⚠️  {warning}");
    }
}

fn print_config_valid() {
    ui::say!("✅ Configuration is valid");
}

fn print_config_invalid(e: &ConfigError) {
    ui::say!("❌ {e}");
    if let Some(source) = std::error::Error::source(e) {
        ui::say!("   {source}");
    }
}

/// Summary of a `config check`: file, SMB target, sources, tuning
fn print_check_summary(path: &Path, config: &Config, target: &SmbTarget, found: &[PathBuf]) {
    ui::say!("# {}", path.display());
    ui::say!(
        "  smb.url:       {} (service {})",
        config.smb.url,
        target.service()
    );
    ui::say!("  smb.username:  {}", config.smb.username);
    ui::say!(
        "  smb.keyring:   {}",
        if config.smb.keyring { "on" } else { "off" }
    );
    ui::say!("  smb.timeout:   {}s", config.smb.timeout);
    ui::say!(
        "  encryption:    {}",
        if config.smb.encrypt { "on" } else { "off" }
    );
    ui::say!(
        "  remote base:   {}",
        config.remote_base().unwrap_or_else(|_| "-".into())
    );
    ui::say!(
        "  sources:       {} configured, {} found on disk",
        config.backup.sources.len(),
        found.len()
    );
    for p in found {
        ui::say!("    ✓ {}", p.display());
    }
    ui::say!(
        "  excludes:      {} pattern(s)",
        config.backup.excludes.len()
    );
    ui::say!("  workers:       {}", config.backup.workers);
    ui::say!(
        "  verify:        {}",
        if config.backup.verify { "on" } else { "off" }
    );
    ui::say!(
        "  max_file_size: {}",
        if config.backup.max_file_size == 0 {
            "unlimited".to_string()
        } else {
            ui::bytes(config.backup.max_file_size)
        }
    );
    ui::say!(
        "  retention:     {}",
        match config.storage.retention {
            0 => "keep all".to_string(),
            n => format!("keep {n}"),
        }
    );
    ui::say!("  log_level:     {}", config.log_level);
    ui::say!("  language:      {}", config.language);
}

fn print_sealed_sources(config: &Config) {
    let Some(sealed) = &config.sealed else {
        ui::say!("  sealed:        none configured (ordinary sources are not sealed)");
        return;
    };
    ui::say!("  sealed:        {} source(s)", sealed.items.len());
    ui::say!("  staging:       {}", sealed.staging_dir);
    for item in &sealed.items {
        let path = expand_tilde(&item.path);
        match std::fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() || metadata.is_dir() => {
                ui::say!("    ✓ {} -> {}", item.path, item.archive);
            }
            Ok(_) => ui::say!("    ✗ {} (not a regular file or directory)", item.path),
            Err(error) => ui::say!("    ✗ {} ({error})", item.path),
        }
    }
}

fn print_check_ok() {
    ui::say!("✅ Configuration is valid (no network access was needed).");
    ui::say!("   NAS access, keyring secrets and file contents were not checked.");
}

fn print_check_missing(missing: &[(String, std::io::Error)]) {
    ui::say!("❌ {} configured source(s) cannot be used:", missing.len());
    for (source, error) in missing {
        ui::say!("    • {source}: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_sources_reports_missing() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.backup.sources = vec![
            dir.path().display().to_string(),
            "/nonexistent/heelonbackup-source".to_string(),
        ];
        let (found, missing) = resolve_sources(&config);
        assert_eq!(found, vec![dir.path().canonicalize().unwrap()]);
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].0, "/nonexistent/heelonbackup-source");
        assert_eq!(missing[0].1.kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn check_ok_on_valid_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut config = Config::default();
        config.backup.sources = vec![dir.path().display().to_string()];
        config.save(&path).unwrap();
        assert_eq!(check(&path).unwrap(), Exit::Success);
    }

    #[test]
    fn check_fails_when_no_source_exists() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut config = Config::default();
        config.backup.sources = vec!["/nonexistent/heelonbackup-source".to_string()];
        config.save(&path).unwrap();
        assert_eq!(check(&path).unwrap(), Exit::Failure);
    }

    #[test]
    fn check_errors_on_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nope.json");
        assert!(check(&path).is_err());
    }
}
