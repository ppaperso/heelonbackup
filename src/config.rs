//! Configuration management for HeelonBackup

use crate::error::ConfigError;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::io::{IsTerminal, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Environment variable that selects the development environment (`dev`)
pub const ENV_VAR: &str = "HEELONBACKUP_ENV";

/// Project directory for development configuration and history
pub const DEV_ROOT_ENV: &str = "HEELONBACKUP_DEV_ROOT";

/// Prefix required for `storage.base_dir` in the development environment
pub const DEV_BASE_DIR_PREFIX: &str = "dev_";

/// Development or production environment, kept apart so tests never touch real backups
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    /// `HEELONBACKUP_ENV=dev` (set by the justfile): config and history in the project
    Dev,
    /// Default: config in `~/.config`, history in `~/.local/share`
    Prod,
}

impl Environment {
    /// Current environment, from `HEELONBACKUP_ENV`
    pub fn detect() -> Self {
        match std::env::var(ENV_VAR).as_deref() {
            Ok("dev") => Self::Dev,
            _ => Self::Prod,
        }
    }

    /// Local folder holding the configuration (and, in dev, the history)
    fn config_dir(self) -> PathBuf {
        match self {
            Self::Dev => std::env::var_os(DEV_ROOT_ENV)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".heelonbackup"),
            Self::Prod => dirs::config_dir()
                .unwrap_or_else(|| PathBuf::from(".config"))
                .join("heelonbackup"),
        }
    }

    pub fn config_path(self) -> PathBuf {
        self.config_dir().join("config.json")
    }

    pub fn history_dir(self) -> PathBuf {
        match self {
            Self::Dev => self.config_dir().join("history"),
            Self::Prod => dirs::data_local_dir()
                .unwrap_or_else(|| PathBuf::from(".local/share"))
                .join("heelonbackup")
                .join("history"),
        }
    }

    fn default_base_dir(self) -> String {
        match self {
            Self::Dev => format!("{DEV_BASE_DIR_PREFIX}heelonbackup"),
            Self::Prod => "heelonbackup".to_string(),
        }
    }

    /// Dev backups must go to a `dev_*` folder on the NAS, and production backups must not
    pub fn check_base_dir(self, base_dir: &str) -> Result<(), ConfigError> {
        let is_dev_dir = base_dir
            .trim_start_matches('/')
            .starts_with(DEV_BASE_DIR_PREFIX);
        match (self, is_dev_dir) {
            (Self::Dev, false) => Err(ConfigError::Invalid(format!(
                "storage.base_dir `{base_dir}` must start with `{DEV_BASE_DIR_PREFIX}` in the \
                 development environment ({ENV_VAR}=dev), to keep tests apart from real backups"
            ))),
            (Self::Prod, true) => Err(ConfigError::Invalid(format!(
                "storage.base_dir `{base_dir}` is a development folder; production backups \
                 must not start with `{DEV_BASE_DIR_PREFIX}`"
            ))),
            _ => Ok(()),
        }
    }
}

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

/// Sensitive sources archived locally before any NAS transfer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SealedConfig {
    pub staging_dir: String,
    #[serde(default)]
    pub secret: SealSecret,
    pub items: Vec<SealedItem>,
}

/// Keyring lookup attributes, never the passphrase itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SealSecret {
    pub tool: String,
    pub attribute: String,
    pub key: String,
}

impl Default for SealSecret {
    fn default() -> Self {
        Self {
            tool: "secret-tool".into(),
            attribute: "heelonbackup".into(),
            key: "seal".into(),
        }
    }
}

/// A file or directory and its portable age archive filename.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SealedItem {
    pub path: String,
    pub archive: String,
}

impl SealedConfig {
    /// Validate without accessing sources or the keyring.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let absolute = |path: &str| {
            (Path::new(path).is_absolute() || path.starts_with("~/"))
                && !Path::new(path)
                    .components()
                    .any(|part| part == std::path::Component::ParentDir)
                && is_safe_for_smbclient(path)
        };
        if !absolute(&self.staging_dir) {
            return Err(ConfigError::Invalid(
                "sealed.staging_dir must be an absolute path (or ~/path) without '..'".into(),
            ));
        }
        if self.secret.tool != "secret-tool"
            || [&self.secret.attribute, &self.secret.key].iter().any(|s| {
                s.trim().is_empty() || s.starts_with('-') || s.chars().any(char::is_control)
            })
        {
            return Err(ConfigError::Invalid(
                "sealed.secret requires secret-tool and non-empty lookup attributes without options or control characters".into(),
            ));
        }
        if self.items.is_empty() {
            return Err(ConfigError::Invalid(
                "sealed.items must not be empty".into(),
            ));
        }
        let mut names = std::collections::HashSet::new();
        for item in &self.items {
            if !absolute(&item.path) || Path::new(&item.path).file_name().is_none() {
                return Err(ConfigError::Invalid(
                    "sealed item paths must be absolute (or ~/path), not roots, and without '..'"
                        .into(),
                ));
            }
            if !is_safe_component(&item.archive)
                || !item.archive.ends_with(".tar.gz.age")
                || !names.insert(item.archive.to_lowercase())
            {
                return Err(ConfigError::Invalid(
                    "sealed archive names must be unique filenames ending in .tar.gz.age".into(),
                ));
            }
        }
        Ok(())
    }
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

fn default_timeout() -> u64 {
    30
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
            smb: SmbConfig {
                url: "smb://192.168.1.100/backup".to_string(),
                username: std::env::var("USER").unwrap_or_else(|_| "admin".to_string()),
                password: None,
                keyring: false,
                workgroup: None,
                timeout: default_timeout(),
                encrypt: true,
            },
            backup: BackupConfig::default(),
            storage: StorageConfig::default(),
            sealed: None,
            log_level: default_log_level(),
            language: default_language(),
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

/// `Some` only when the value exists and is not empty
fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|s| !s.is_empty())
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
    fn base_dir_matches_environment() {
        assert!(Environment::Dev.check_base_dir("dev_heelonbackup").is_ok());
        assert!(
            Environment::Dev
                .check_base_dir("/dev_heelonbackup/")
                .is_ok()
        );
        assert!(Environment::Dev.check_base_dir("heelonbackup").is_err());
        assert!(Environment::Dev.check_base_dir("backups/dev_x").is_err());
        assert!(Environment::Prod.check_base_dir("heelonbackup").is_ok());
        assert!(Environment::Prod.check_base_dir("backup_devices").is_ok());
        assert!(
            Environment::Prod
                .check_base_dir("dev_heelonbackup")
                .is_err()
        );
        assert_eq!(
            Environment::Dev.history_dir().parent(),
            Some(Environment::Dev.config_path().parent().unwrap())
        );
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
    fn sealed_configuration_validates_names_paths_and_keyring_attributes() {
        let config = SealedConfig {
            staging_dir: "~/sealed".into(),
            secret: SealSecret::default(),
            items: vec![SealedItem {
                path: "~/.ssh".into(),
                archive: "ssh.tar.gz.age".into(),
            }],
        };
        assert!(config.validate().is_ok());
        for name in [
            "../ssh.tar.gz.age",
            "ssh.enc",
            "/ssh.tar.gz.age",
            "bad\n.tar.gz.age",
        ] {
            let mut invalid = config.clone();
            invalid.items[0].archive = name.into();
            assert!(invalid.validate().is_err());
        }
        for path in ["", ".ssh", "/", "/tmp/../keys"] {
            let mut invalid = config.clone();
            invalid.items[0].path = path.into();
            assert!(invalid.validate().is_err());
        }
        let mut duplicate = config.clone();
        duplicate.items.push(duplicate.items[0].clone());
        assert!(duplicate.validate().is_err());
        for key in ["", "--help", "seal\n"] {
            let mut invalid = config.clone();
            invalid.secret.key = key.into();
            assert!(invalid.validate().is_err());
        }
        let mut invalid = config;
        invalid.secret.tool = "sh".into();
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn non_empty_password_values() {
        assert_eq!(non_empty(None), None);
        assert_eq!(non_empty(Some(String::new())), None);
        assert_eq!(non_empty(Some("x".into())), Some("x".into()));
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
