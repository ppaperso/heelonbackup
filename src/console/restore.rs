//! Console flow: restore from a backup stored on the NAS — dry run first, always

use super::{Strings, confirm, input, validate};
use crate::error::Result;
use crate::service::Exit;
use crate::service::restore::{self, RestoreRequest};
use std::path::{Path, PathBuf};

/// Restore flow: picks a backup, a target and optional paths, runs a dry run
/// through the shared `service::restore::run`, and only executes the real
/// restore after an explicit confirmation.
pub(crate) async fn run(s: &'static Strings, config_path: &Path) -> Result<Exit> {
    let Some((config, backup)) =
        super::pick::backup(s, config_path, s.restore_prompt, s.restore_latest).await?
    else {
        return Ok(Exit::Success);
    };

    let Some(target_text) = input(s.restore_target_prompt, None).await? else {
        return Ok(Exit::Success);
    };
    let target: Option<PathBuf> = validate::parse_target(&target_text);

    let Some(paths_text) = input(s.restore_paths_prompt, None).await? else {
        return Ok(Exit::Success);
    };
    let paths = validate::parse_path_list(&paths_text);

    let overwrite = matches!(
        confirm(s.restore_overwrite_prompt, s.yes, s.no, false).await?,
        Some(true)
    );

    // dry run first, always: it prints the full plan without writing anything
    let request = RestoreRequest {
        backup,
        target,
        paths,
        dry_run: true,
        overwrite,
        list: true,
    };
    restore::run(&config, request.clone()).await?;

    // the real restore only runs after an explicit confirmation
    match confirm(s.restore_run_prompt, s.yes, s.no, false).await? {
        Some(true) => {
            let mut request = request;
            request.dry_run = false;
            request.list = false;
            restore::run(&config, request).await
        }
        _ => Ok(Exit::Success),
    }
}
