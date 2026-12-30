//! SMB password resolution: console session memory, interactive masked
//! prompt, or HEELONBACKUP_SMB_PASSWORD for non-interactive runs. Never
//! written to disk.
use super::Config;
use super::smb::SmbTarget;
use crate::error::ConfigError;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::Mutex;
/// Environment variable that overrides the SMB password from the configuration
pub const PASSWORD_ENV: &str = "HEELONBACKUP_SMB_PASSWORD";

/// Password typed once in the interactive console, reused by every NAS operation
/// of the session. Memory only: never written to disk, gone when the process exits.
static SESSION_PASSWORD: Mutex<Option<String>> = Mutex::new(None);

fn session_password() -> std::sync::MutexGuard<'static, Option<String>> {
    SESSION_PASSWORD
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Set (or forget, with `None`) the console session password
pub(crate) fn set_session_password(password: Option<String>) {
    *session_password() = password.filter(|p| !p.is_empty());
}

/// True once the console session has a password
pub(crate) fn has_session_password() -> bool {
    session_password().is_some()
}
/// `Some` only when the value exists and is not empty
fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|s| !s.is_empty())
}
impl Config {
    /// Resolve a password without consulting the optional session keyring.
    ///
    /// 0. the console session password, when the interactive console has obtained it
    ///    (its full-screen display cannot host a terminal prompt);
    /// 1. interactive terminal (stdin is a tty): masked prompt when the NAS
    ///    connection starts — the password is a secret typed by the user, never
    ///    taken from the environment in an interactive session;
    /// 2. non-interactive (scripts, cron, sudo without a tty): `HEELONBACKUP_SMB_PASSWORD`
    ///    (when set and not empty);
    /// 3. otherwise a clear error (never a prompt on a pipe).
    pub fn resolve_password(&self) -> Result<String, ConfigError> {
        if let Some(password) = session_password().clone() {
            return Ok(password);
        }
        if std::io::stdin().is_terminal() {
            let target = SmbTarget::parse(&self.smb.url)?;
            loop {
                let password = rpassword::prompt_password(format!(
                    "SMB password for {}@{}: ",
                    self.smb.username, target.host
                ))
                .map_err(|source| ConfigError::Io {
                    path: PathBuf::from("/dev/tty"),
                    source,
                })?;
                if !password.is_empty() {
                    return Ok(password);
                }
                eprintln!("the password must not be empty");
            }
        }
        if let Some(password) = self.non_interactive_password() {
            return Ok(password);
        }
        Err(ConfigError::Invalid(format!(
            "no SMB password available: run interactively for a masked prompt, or set {PASSWORD_ENV} (non-interactive runs only)"
        )))
    }

    pub(crate) fn non_interactive_password(&self) -> Option<String> {
        non_empty(std::env::var(PASSWORD_ENV).ok())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_empty_password_values() {
        assert_eq!(non_empty(None), None);
        assert_eq!(non_empty(Some(String::new())), None);
        assert_eq!(non_empty(Some("x".into())), Some("x".into()));
    }
}
