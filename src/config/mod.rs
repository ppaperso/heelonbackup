//! Configuration management for HeelonBackup
mod environment;
mod password;
mod sealed;
mod smb;
use crate::error::ConfigError;
pub use environment::{DEV_BASE_DIR_PREFIX, DEV_ROOT_ENV, ENV_VAR, Environment};
pub use password::PASSWORD_ENV;
pub(crate) use password::{has_session_password, set_session_password};
pub use sealed::{SealSecret, SealedConfig, SealedItem};
use serde::{Deserialize, Serialize};
pub use smb::{SmbConfig, SmbTarget, is_safe_component, is_safe_for_smbclient};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
/// Backup configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupConfig {
    /// Files or directories to back up
    #[serde(default = "default_sources")]
    pub sources: Vec<String>,
    /// Exclude patterns (glob). Without `/` a pattern matches any file or directory name,
    /// with `/` it matches the end of the path (or the full path if it starts with `/`).
    #[serde(default)]
    pub excludes: Vec<String>,
    /// Maximum file size in bytes (0 = no limit)
    #[serde(default)]
    pub max_file_size: u64,
    /// Check that every uploaded file is present on the NAS with the expected size
    #[serde(default = "default_true")]
    pub verify: bool,
    /// Number of parallel SMB sessions
    #[serde(default = "default_workers")]
    pub workers: usize,
    /// Reuse the unchanged files of the previous backup instead of re-transferring
    /// them (only new and changed files are uploaded)
    #[serde(default)]
    pub incremental: bool,
}

/// Storage configuration for backups
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageConfig {
    /// Base directory on the share
    #[serde(default = "default_base_dir")]
    pub base_dir: String,
    /// Number of backups to keep on the NAS (0 = keep everything)
    #[serde(default = "default_retention")]
    pub retention: usize,
}
/// Main configuration structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub smb: SmbConfig,
    #[serde(default)]
    pub backup: BackupConfig,
    #[serde(default)]
    pub storage: StorageConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sealed: Option<SealedConfig>,
    /// Log level for diagnostics (error, warn, info, debug, trace)
    #[serde(default = "default_log_level")]
    pub log_level: String,
    /// Language of the interactive console ("en" or "fr")
    #[serde(default = "default_language")]
    pub language: String,
}
fn default_true() -> bool {
    true
}

fn default_sources() -> Vec<String> {
    vec![
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/home"))
            .to_string_lossy()
            .into_owned(),
    ]
}

fn default_workers() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4))
}

fn default_base_dir() -> String {
    Environment::detect().default_base_dir()
}

fn default_retention() -> usize {
    5
}

fn default_log_level() -> String {
    "warn".to_string()
}

fn default_language() -> String {
    "en".to_string()
}
impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            sources: default_sources(),
            excludes: [
                ".cache",
                ".thumbnails",
                ".local/share/Trash",
                ".var/app/*/cache",
                // Volatile desktop metadata, rewritten while the backup runs
                ".local/share/gvfs-metadata",
                // Toolchains and runtimes reinstalled by their managers (uv, rustup, nvm, npm)
                ".local/share/uv/python",
                ".rustup/toolchains",
                ".rustup/downloads",
                ".nvm/versions",
                ".npm/_cacache",
                "node_modules",
                "__pycache__",
                "*.tmp",
            ]
            .map(String::from)
            .to_vec(),
            max_file_size: 0,
            verify: true,
            workers: default_workers(),
            incremental: false,
        }
    }
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            base_dir: default_base_dir(),
            retention: default_retention(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            smb: SmbConfig::default(),
            backup: BackupConfig::default(),
            storage: StorageConfig::default(),
            sealed: None,
            log_level: default_log_level(),
            language: default_language(),
        }
    }
}
fn ignored_field_path(path: &serde_ignored::Path<'_>) -> String {
    use serde_ignored::Path as FieldPath;
    match path {
        FieldPath::Root => String::new(),
        FieldPath::Some { parent }
        | FieldPath::NewtypeStruct { parent }
        | FieldPath::NewtypeVariant { parent } => ignored_field_path(parent),
        FieldPath::Seq { parent, index } => {
            format!("{}.{index}", ignored_field_path(parent))
        }
        FieldPath::Map { parent, key } => {
            let prefix = ignored_field_path(parent);
            if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            }
        }
    }
}
impl Config {
    /// Default configuration file path for the current environment
    pub fn default_path() -> PathBuf {
        Environment::detect().config_path()
    }

    /// Load and validate the configuration
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        Self::load_inner(path, false)
    }

    /// Load and validate, rejecting unrecognized fields for an explicit configuration check.
    pub fn load_for_check(path: &Path) -> Result<Self, ConfigError> {
        Self::load_inner(path, true)
    }

    fn load_inner(path: &Path, check_unknown: bool) -> Result<Self, ConfigError> {
        let content = fs::read_to_string(path).map_err(|source| {
            if source.kind() == std::io::ErrorKind::NotFound {
                ConfigError::NotFound(path.to_path_buf())
            } else {
                ConfigError::Io {
                    path: path.to_path_buf(),
                    source,
                }
            }
        })?;
        let parse_error = |source| ConfigError::Parse {
            path: path.to_path_buf(),
            source,
        };
        let mut deserializer = serde_json::Deserializer::from_str(&content);
        let mut unknown = Vec::new();
        let config: Config = if check_unknown {
            serde_ignored::deserialize(&mut deserializer, |field| {
                unknown.push(ignored_field_path(&field));
            })
        } else {
            Config::deserialize(&mut deserializer)
        }
        .map_err(parse_error)?;
        deserializer.end().map_err(parse_error)?;
        if !unknown.is_empty() {
            return Err(ConfigError::Invalid(format!(
                "unknown configuration field(s): {}",
                unknown.join(", ")
            )));
        }
        config.validate()?;
        Environment::detect().check_base_dir(&config.storage.base_dir)?;
        Ok(config)
    }

    /// Save the configuration atomically, readable by the owner only
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let io_err = |source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(io_err)?;
        }
        let content = serde_json::to_string_pretty(self).map_err(|source| ConfigError::Parse {
            path: path.to_path_buf(),
            source,
        })?;

        let tmp = path.with_extension("json.tmp");
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(io_err)?;
        file.write_all(content.as_bytes()).map_err(io_err)?;
        file.write_all(b"\n").map_err(io_err)?;
        file.sync_all().map_err(io_err)?;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).map_err(io_err)?;
        fs::rename(&tmp, path).map_err(io_err)
    }

    /// Validate configuration values
    pub fn validate(&self) -> Result<(), ConfigError> {
        SmbTarget::parse(&self.smb.url)?;
        if self.smb.password.is_some() {
            return Err(ConfigError::Invalid(
                "smb.password is not allowed: provide the password with HEELONBACKUP_SMB_PASSWORD (non-interactive runs), the interactive prompt, or the session keyring".into(),
            ));
        }
        if self.smb.username.trim().is_empty() {
            return Err(ConfigError::Invalid(
                "smb.username must not be empty".into(),
            ));
        }
        if self.smb.timeout == 0 {
            return Err(ConfigError::Invalid(
                "smb.timeout must be at least 1 second".into(),
            ));
        }
        if self.backup.sources.is_empty() {
            return Err(ConfigError::Invalid(
                "backup.sources must not be empty".into(),
            ));
        }
        if !(1..=16).contains(&self.backup.workers) {
            return Err(ConfigError::Invalid(
                "backup.workers must be between 1 and 16".into(),
            ));
        }
        if self.language != "en" && self.language != "fr" {
            return Err(ConfigError::Invalid(format!(
                "language must be \"en\" or \"fr\" (got `{}`)",
                self.language
            )));
        }
        self.remote_base()?;
        if let Some(sealed) = &self.sealed {
            sealed.validate()?;
        }
        Ok(())
    }

    /// Remote directory (relative to the share root) that holds all backups
    pub fn remote_base(&self) -> Result<String, ConfigError> {
        let target = SmbTarget::parse(&self.smb.url)?;
        let base: Vec<&str> = self
            .storage
            .base_dir
            .split('/')
            .filter(|c| !c.is_empty())
            .collect();
        if base.is_empty() || !base.iter().all(|c| is_safe_component(c)) {
            return Err(ConfigError::Invalid(format!(
                "storage.base_dir `{}` is not a valid relative folder",
                self.storage.base_dir
            )));
        }
        let parts: Vec<&str> = target
            .folder
            .iter()
            .map(String::as_str)
            .chain(base)
            .collect();
        Ok(parts.join("/"))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_base_joins_folder_and_base_dir() {
        let mut config = Config::default();
        config.smb.url = "smb://nas/share/laptop".into();
        config.storage.base_dir = "/heelonbackup/".into();
        assert_eq!(config.remote_base().unwrap(), "laptop/heelonbackup");

        config.storage.base_dir = "../escape".into();
        assert!(config.remote_base().is_err());
    }

    #[test]
    fn legacy_fields_are_ignored() {
        let json = r#"{"smb":{"url":"smb://nas/b","username":"u"},
            "backup":{"sources":["/tmp"],"compress":true,"compression_level":6}}"#;
        let config: Config = serde_json::from_str(json).unwrap();
        assert!(config.validate().is_ok());
        assert!(config.smb.encrypt);
    }

    #[test]
    fn language_defaults_to_en_and_is_validated() {
        let mut config = Config::default();
        assert_eq!(config.language, "en");
        assert!(config.validate().is_ok());
        config.language = "fr".into();
        assert!(config.validate().is_ok());
        config.language = "de".into();
        let err = config.validate().unwrap_err();
        assert!(matches!(err, ConfigError::Invalid(_)));
        assert!(err.to_string().contains("language"));
    }

    #[test]
    fn legacy_config_without_language_is_en() {
        let json = r#"{"smb":{"url":"smb://nas/b","username":"u"},
            "backup":{"sources":["/tmp"]}}"#;
        let config: Config = serde_json::from_str(json).unwrap();
        assert_eq!(config.language, "en");
        assert!(config.sealed.is_none());
        assert!(config.validate().is_ok());
    }

    #[test]
    fn config_file_password_is_rejected() {
        let mut config = Config::default();
        config.smb.password = Some("secret".into());
        let err = config.validate().unwrap_err();
        assert!(
            err.to_string().contains("smb.password"),
            "unexpected: {err}"
        );
        // never serialized, never debugged
        assert!(!serde_json::to_string(&config).unwrap().contains("secret"));
        assert!(!format!("{config:?}").contains("secret"));
    }

    #[test]
    fn save_uses_private_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/config.json");
        Config::default().save(&path).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(Config::load(&path).is_ok());
    }
}
