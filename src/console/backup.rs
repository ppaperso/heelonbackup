//! Console flow: start a backup — a dry run is always proposed before any real transfer

use super::{Strings, confirm, input, select, validate};
use crate::config::Config;
use crate::error::Result;
use crate::service::Exit;
use crate::service::backup::{self, BackupRequest};
use std::path::Path;

/// Backup source menu entries: each label is paired with its action, so
/// reordering or translating an entry cannot re-route the actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceChoice {
    Configured,
    Paths,
    Seal,
}

/// Backup flow: collects the choices, then calls the same `service::backup::run`
/// as `heelonbackup backup`. No real transfer happens without an explicit confirmation.
pub(crate) async fn run(s: &'static Strings, config_path: &Path) -> Result<Exit> {
    let config = Config::load(config_path)?;

    // 1. what to back up: the configured sources are listed first, so the choice is informed
    crate::service::config::print_sources(&config, false);
    let configured = format!("{} ({})", s.backup_configured, config.backup.sources.len());
    let menu = [
        (configured.as_str(), SourceChoice::Configured),
        (s.backup_specific_paths, SourceChoice::Paths),
        (s.backup_sealed_only, SourceChoice::Seal),
    ];
    let labels: Vec<&str> = menu.iter().map(|(label, _)| *label).collect();
    let Some(index) = select(s.backup_source_prompt, &labels, 0).await? else {
        return Ok(Exit::Success); // Esc / Ctrl-C: back to the menu
    };
    let paths = match menu[index].1 {
        SourceChoice::Seal => return super::seal::backup_only(s, config_path).await,
        SourceChoice::Configured => Vec::new(),
        SourceChoice::Paths => {
            let Some(text) = input(s.backup_paths_prompt, None).await? else {
                return Ok(Exit::Success);
            };
            // every given path must exist (InvalidPath otherwise)
            validate::existing_paths(&validate::parse_path_list(&text))?
        }
    };

    // 2. a dry run is always proposed before any real transfer
    let run_dry = matches!(
        confirm(s.backup_dryrun_prompt, s.yes, s.no, true).await?,
        Some(true)
    );
    if run_dry {
        let list = matches!(
            confirm(s.backup_list_prompt, s.yes, s.no, false).await?,
            Some(true)
        );
        backup::run(
            &config,
            BackupRequest {
                paths: paths.clone(),
                dry_run: true,
                list,
                // technical overrides (workers, max_file_size) stay CLI-only: None = config values
                workers: None,
                max_file_size: None,
                excludes: None,
                incremental: None,
            },
        )
        .await?;
    }

    // 2b. incremental choice (configured sources only: backups of specific paths
    // are always full). Esc keeps the configured default.
    let incremental = if paths.is_empty() {
        confirm(
            s.backup_incremental_prompt,
            s.yes,
            s.no,
            config.backup.incremental,
        )
        .await?
    } else {
        None
    };

    // 3. the real backup only runs after an explicit confirmation
    match confirm(s.backup_run_prompt, s.yes, s.no, false).await? {
        Some(true) => {
            if !super::ensure_password(s, &config).await? {
                return Ok(Exit::Success); // password dialog cancelled
            }
            backup::run(
                &config,
                BackupRequest {
                    paths,
                    dry_run: false,
                    list: false,
                    workers: None,
                    max_file_size: None,
                    excludes: None,
                    incremental,
                },
            )
            .await
        }
        _ => Ok(Exit::Success),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::strings::Lang;

    #[test]
    fn source_menu_pairs_labels_with_choices() {
        let s = Lang::En.strings();
        let configured = format!("{} (2)", s.backup_configured);
        let menu = [
            (configured.as_str(), SourceChoice::Configured),
            (s.backup_specific_paths, SourceChoice::Paths),
            (s.backup_sealed_only, SourceChoice::Seal),
        ];
        assert_eq!(menu[0].1, SourceChoice::Configured);
        assert_eq!(menu[1].1, SourceChoice::Paths);
        assert_eq!(menu[2].1, SourceChoice::Seal);
    }
}
