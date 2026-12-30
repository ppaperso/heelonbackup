//! Shared console flow: connect to the NAS and pick a backup from its list.
//! Used by every flow that operates on an existing backup (restore, verify).

use super::{Strings, select, validate};
use crate::config::Config;
use crate::error::Result;
use crate::service::remote;
use crate::ui;
use std::path::Path;

/// Load the configuration, ensure the password, list the backups on the NAS
/// and let the user pick one. Returns the configuration and the picked backup
/// name (`None` = "latest"). `Ok(None)` means the flow should stop quietly:
/// password dialog cancelled, no backup on the NAS, or Esc / Ctrl-C.
pub(crate) async fn backup(
    s: &'static Strings,
    config_path: &Path,
    prompt: &str,
    latest_label: &str,
) -> Result<Option<(Config, Option<String>)>> {
    let config = Config::load(config_path)?;
    if !super::ensure_password(s, &config).await? {
        return Ok(None); // password dialog cancelled
    }
    let client = remote::connect(&config).await?;
    let base = config.remote_base()?;
    let summaries = remote::load_summaries(&client, &base).await?;
    if summaries.is_empty() {
        ui::say!("{}", s.no_backup_on_nas);
        return Ok(None);
    }
    let mut items: Vec<&str> = Vec::with_capacity(summaries.len() + 1);
    items.push(latest_label);
    items.extend(summaries.iter().map(|(name, _)| name.as_str()));
    let Some(index) = select(prompt, &items, 0).await? else {
        return Ok(None); // Esc / Ctrl-C: back to the menu
    };
    let name = validate::picked_backup_name(index, &items)?;
    Ok(Some((config, name)))
}
