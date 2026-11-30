//! Optional session-keyring lookup for the SMB password.

use crate::config::{Config, PASSWORD_ENV};
use crate::error::{BackupError, Result};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

pub(crate) async fn smb_password(config: &Config) -> Result<Option<String>> {
    if !config.smb.keyring {
        return Ok(None);
    }
    let mut command = Command::new("secret-tool");
    command
        .args(["lookup", "application", "heelonbackup", "purpose", "smb"])
        .env_remove(PASSWORD_ENV)
        .env_remove("HEELONBACKUP_SEAL_PASSPHRASE")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    tokio::select! {
        () = super::interrupted() => Err(BackupError::Interrupted),
        result = lookup(command) => result,
    }
}

async fn lookup(mut command: Command) -> Result<Option<String>> {
    let output = tokio::time::timeout(Duration::from_secs(15), command.output())
        .await
        .map_err(|_| {
            BackupError::SmbAuth("keyring lookup timed out; unlock the session keyring".into())
        })?
        .map_err(|e| BackupError::io("cannot run secret-tool lookup", e))?;
    if !output.status.success() {
        if output.status.code() == Some(1) && output.stderr.is_empty() && output.stdout.is_empty() {
            return Ok(None);
        }
        return Err(BackupError::SmbAuth(
            "keyring lookup failed; check the session keyring".into(),
        ));
    }
    let password = String::from_utf8(output.stdout)
        .map_err(|_| BackupError::SmbAuth("keyring password must be UTF-8".into()))?;
    if password.is_empty() {
        return Err(BackupError::SmbAuth("keyring password is empty".into()));
    }
    Ok(Some(password))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]).kill_on_drop(true);
        command
    }

    #[tokio::test]
    async fn lookup_distinguishes_password_absence_and_errors() {
        assert_eq!(
            lookup(shell("printf 'test password '")).await.unwrap(),
            Some("test password ".into())
        );
        assert_eq!(lookup(shell("exit 1")).await.unwrap(), None);
        for script in [
            "printf 'synthetic secret' >&2; exit 1",
            "printf 'synthetic secret'; exit 2",
            "printf '\\377'",
            "exit 0",
        ] {
            let error = lookup(shell(script)).await.unwrap_err().to_string();
            assert!(!error.contains("synthetic secret"));
        }
    }

    #[tokio::test]
    async fn lookup_is_disabled_by_default() {
        assert!(smb_password(&Config::default()).await.unwrap().is_none());
    }
}
