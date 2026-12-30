//! SMB connection configuration, `smb://` URL parsing and the remote path
//! safety checks shared by every NAS operation.
use crate::error::ConfigError;
use serde::{Deserialize, Serialize};
use std::fmt;
/// SMB connection configuration
#[derive(Clone, Serialize, Deserialize)]
pub struct SmbConfig {
    /// SMB URL: smb://host[:port]/share[/folder]
    pub url: String,
    /// Username for authentication
    pub username: String,
    /// Legacy key, rejected by [`Config::validate`]: passwords never live in
    /// the configuration file (HEELONBACKUP_SMB_PASSWORD, interactive prompt
    /// or session keyring only). Kept so that old configurations fail with a
    /// clear error instead of being silently ignored; never serialized.
    #[serde(default, skip_serializing)]
    pub password: Option<String>,
    /// Opt in to the generic HeelonBackup SMB password in the session keyring.
    #[serde(default)]
    pub keyring: bool,
    /// Workgroup/domain (optional)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workgroup: Option<String>,
    /// Per-operation timeout in seconds
    #[serde(default = "default_timeout")]
    pub timeout: u64,
    /// Require SMB3 encryption of the traffic
    #[serde(default = "default_true")]
    pub encrypt: bool,
}

impl fmt::Debug for SmbConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmbConfig")
            .field("url", &self.url)
            .field("username", &self.username)
            .field("keyring", &self.keyring)
            .field("workgroup", &self.workgroup)
            .field("timeout", &self.timeout)
            .field("encrypt", &self.encrypt)
            .finish()
    }
}
fn default_timeout() -> u64 {
    30
}
fn default_true() -> bool {
    true
}
impl Default for SmbConfig {
    fn default() -> Self {
        Self {
            url: "smb://192.168.1.100/backup".to_string(),
            username: std::env::var("USER").unwrap_or_else(|_| "admin".to_string()),
            password: None,
            keyring: false,
            workgroup: None,
            timeout: default_timeout(),
            encrypt: true,
        }
    }
}
/// Parsed form of `smb://host[:port]/share[/folder]`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmbTarget {
    pub host: String,
    pub port: Option<u16>,
    pub share: String,
    /// Folder inside the share (components separated by `/`)
    pub folder: Vec<String>,
}

impl SmbTarget {
    pub fn parse(url: &str) -> Result<Self, ConfigError> {
        let invalid = || ConfigError::InvalidSmbUrl(url.to_string());
        let rest = url.strip_prefix("smb://").ok_or_else(invalid)?;
        let (authority, path) = rest.split_once('/').ok_or_else(invalid)?;

        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port.parse::<u16>().map_err(|_| invalid())?)),
            None => (authority, None),
        };
        if host.is_empty()
            || !host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        {
            return Err(invalid());
        }

        let mut components = path.split('/').filter(|c| !c.is_empty());
        let share = components.next().ok_or_else(invalid)?.to_string();
        let folder: Vec<String> = components.map(String::from).collect();
        if !is_safe_component(&share) || !folder.iter().all(|c| is_safe_component(c)) {
            return Err(invalid());
        }

        Ok(Self {
            host: host.to_string(),
            port,
            share,
            folder,
        })
    }

    /// `//host/share` as expected by smbclient
    pub fn service(&self) -> String {
        format!("//{}/{}", self.host, self.share)
    }
}

impl fmt::Display for SmbTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "//{}", self.host)?;
        if let Some(port) = self.port {
            write!(f, ":{port}")?;
        }
        write!(f, "/{}", self.share)
    }
}

/// True if `s` can safely be used inside a quoted smbclient command
/// (no quote, backslash, line break or control character).
pub fn is_safe_for_smbclient(s: &str) -> bool {
    !s.chars().any(|c| c == '"' || c == '\\' || c.is_control())
}

/// True if `s` is a single, safe remote path component
pub fn is_safe_component(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains('/') && is_safe_for_smbclient(s)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smb_keyring_is_opt_in_for_existing_configs() {
        let old = r#"{"url":"smb://nas/share","username":"user"}"#;
        let enabled = r#"{"url":"smb://nas/share","username":"user","keyring":true}"#;
        assert!(!serde_json::from_str::<SmbConfig>(old).unwrap().keyring);
        assert!(serde_json::from_str::<SmbConfig>(enabled).unwrap().keyring);
    }

    #[test]
    fn parse_smb_url() {
        let t = SmbTarget::parse("smb://192.168.1.100/backup").unwrap();
        assert_eq!(t.host, "192.168.1.100");
        assert_eq!(t.port, None);
        assert_eq!(t.share, "backup");
        assert!(t.folder.is_empty());
        assert_eq!(t.service(), "//192.168.1.100/backup");

        let t = SmbTarget::parse("smb://nas.local:4450/home/laptop/").unwrap();
        assert_eq!(t.port, Some(4450));
        assert_eq!(t.share, "home");
        assert_eq!(t.folder, vec!["laptop"]);
    }

    #[test]
    fn reject_invalid_urls() {
        for url in [
            "nas/backup",
            "smb://nas",
            "smb:///backup",
            "smb://nas:x/backup",
            "smb://nas/back\"up",
            "smb://nas/backup/../x",
            "smb://na s/backup",
        ] {
            assert!(SmbTarget::parse(url).is_err(), "{url} should be rejected");
        }
    }
}
