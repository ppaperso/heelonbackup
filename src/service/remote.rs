//! SMB connection and remote manifest helpers shared by every operation

use crate::config::{Config, SmbTarget};
use crate::error::{BackupError, Result};
use crate::storage::backup_manifest::{MANIFEST_FILE, SUMMARY_FILE, is_backup_name};
use crate::storage::smb_client::{self, Reachability, RemoteEntry, quote};
use crate::storage::{BackupManifest, SmbClient};
use crate::ui;
use std::io::IsTerminal;
use std::time::Duration;

/// How long a reachability check waits for the NAS
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// Is the configured NAS reachable on its SMB port? (no password needed)
pub async fn reachability(config: &Config) -> Result<(SmbTarget, Reachability)> {
    let target = SmbTarget::parse(&config.smb.url)?;
    let state = smb_client::probe(&target, PROBE_TIMEOUT).await;
    Ok((target, state))
}

/// `host:port` actually probed by [`reachability`]
pub fn probed_address(target: &SmbTarget) -> String {
    format!(
        "{}:{}",
        target.host,
        target.port.unwrap_or(smb_client::SMB_PORT)
    )
}

/// Display form of a remote directory: `//host/share/dir`
pub fn remote_display(target: &SmbTarget, dir: &str) -> String {
    format!("{target}/{dir}")
}

/// Ask for the password if needed, then open and test the SMB connection
pub async fn connect(config: &Config) -> Result<SmbClient> {
    let password = if crate::config::has_session_password() {
        config.resolve_password()?
    } else if !std::io::stdin().is_terminal()
        && let Some(password) = config.non_interactive_password()
    {
        password
    } else {
        match super::keyring::smb_password(config).await? {
            Some(password) => password,
            None => config.resolve_password()?,
        }
    };
    let target = SmbTarget::parse(&config.smb.url)?;
    let spinner = ui::spinner(format!("Connecting to {target}..."));
    let result = SmbClient::connect(config, password).await;
    spinner.finish_and_clear();
    result
}

/// Parse a manifest downloaded from the NAS and check that it stays inside
/// the expected backup directory (`base`, relative to the share root)
pub fn parse_manifest(bytes: &[u8], base: &str) -> Result<BackupManifest> {
    let manifest: BackupManifest = serde_json::from_slice(bytes)?;
    manifest.validate_within(base)?;
    Ok(manifest)
}

/// Recursive listing of every data directory holding a manifest's files: the
/// backup's own directory plus the origin directories of an incremental backup.
/// The entries of all directories are merged; paths are relative to the share root.
pub async fn list_file_entries(
    client: &SmbClient,
    manifest: &BackupManifest,
) -> Result<Vec<RemoteEntry>> {
    let mut entries = Vec::new();
    for dir in manifest.data_dirs() {
        entries.extend(client.list(&dir, true).await?);
    }
    Ok(entries)
}

/// Names of the backups on the NAS, newest first
pub async fn remote_backup_names(client: &SmbClient, base: &str) -> Result<Vec<String>> {
    let mut names: Vec<String> = client
        .list(base, false)
        .await?
        .into_iter()
        .filter(|e| e.is_dir)
        .filter_map(|e| e.path.rsplit('/').next().map(String::from))
        .filter(|n| is_backup_name(n))
        .collect();
    names.sort_unstable_by(|a, b| b.cmp(a));
    Ok(names)
}

/// Summaries of all backups on the NAS, newest first (`None`: no readable summary)
pub async fn load_summaries(
    client: &SmbClient,
    base: &str,
) -> Result<Vec<(String, Option<BackupManifest>)>> {
    let names = remote_backup_names(client, base).await?;
    let tmp = tempfile::tempdir().map_err(|e| BackupError::io("cannot create temporary dir", e))?;
    // all summaries in a single SMB session
    let mut script = String::new();
    for name in &names {
        let local = tmp.path().join(name);
        script.push_str(&format!(
            "get {} {}\n",
            quote(&format!("{base}/{name}/{SUMMARY_FILE}"))?,
            quote(local.to_str().unwrap_or_default())?
        ));
    }
    if !script.is_empty() {
        client.run_script(&script).await?;
    }
    Ok(names
        .into_iter()
        .map(|name| {
            let summary = smb_client::read_downloaded(&tmp.path().join(&name))
                .ok()
                .and_then(|b| parse_manifest(&b, base).ok());
            (name, summary)
        })
        .collect())
}

/// Load the full manifest of the given backup, or of the latest usable one
pub async fn resolve_backup(
    client: &SmbClient,
    config: &Config,
    name: Option<&str>,
) -> Result<BackupManifest> {
    let base = config.remote_base()?;
    let spinner = ui::spinner("Loading backup manifest...");
    let result = async {
        let name = match name {
            Some(name) if is_backup_name(name) => name.to_string(),
            Some(name) => {
                return Err(BackupError::BackupNotFound(format!(
                    "`{name}` is not a backup name (expected YYYYMMDD_HHMMSS, see `heelonbackup list`)"
                )));
            }
            None => latest_usable(client, &base).await?,
        };
        let bytes = client
            .download_bytes(&format!("{base}/{name}/{MANIFEST_FILE}"))
            .await
            .map_err(|e| match e {
                BackupError::BackupNotFound(_) => BackupError::BackupNotFound(format!(
                    "{name} (no {MANIFEST_FILE}; the backup is incomplete or does not exist)"
                )),
                e => e,
            })?;
        parse_manifest(&bytes, &base)
    }
    .await;
    spinner.finish_and_clear();
    result
}

async fn latest_usable(client: &SmbClient, base: &str) -> Result<String> {
    for name in remote_backup_names(client, base).await? {
        match client
            .download_bytes(&format!("{base}/{name}/{SUMMARY_FILE}"))
            .await
        {
            Ok(bytes) => {
                if parse_manifest(&bytes, base).is_ok_and(|m| m.status.is_usable()) {
                    return Ok(name);
                }
            }
            Err(BackupError::BackupNotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Err(BackupError::BackupNotFound(
        "no usable backup on the NAS (run `heelonbackup list`)".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_manifest_validates_against_the_base() {
        let manifest = BackupManifest::new(
            "20260101_120000".into(),
            "b/20260101_120000".into(),
            "//h/s".into(),
            vec![],
        );
        let bytes = serde_json::to_vec(&manifest).unwrap();
        assert!(parse_manifest(&bytes, "b").is_ok());
        assert!(parse_manifest(&bytes, "other").is_err());
        assert!(parse_manifest(b"not json", "b").is_err());
    }
}
