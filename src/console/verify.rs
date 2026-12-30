//! Console flow: verify a backup stored on the NAS

use super::{Strings, confirm};
use crate::error::Result;
use crate::service::{self, Exit};
use std::path::Path;

/// Verify flow: picks a backup from the NAS list, then delegates to the
/// same `service::verify::run` as `heelonbackup verify`.
pub(crate) async fn run(s: &'static Strings, config_path: &Path) -> Result<Exit> {
    let Some((config, name)) =
        super::pick::backup(s, config_path, s.verify_prompt, s.verify_latest).await?
    else {
        return Ok(Exit::Success);
    };
    let deep = matches!(
        confirm(s.verify_deep_prompt, s.yes, s.no, false).await?,
        Some(true)
    );
    service::verify::run(&config, name.as_deref(), deep).await
}
