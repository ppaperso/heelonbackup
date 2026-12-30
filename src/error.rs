//! Error types for HeelonBackup

use std::path::PathBuf;
use thiserror::Error;

pub type Result<T, E = BackupError> = std::result::Result<T, E>;

/// Main error type for the backup application
#[derive(Debug, Error)]
pub enum BackupError {
    #[error(transparent)]
    Config(#[from] ConfigError),

    /// The NAS could not be reached or the share does not exist
    #[error("cannot reach the NAS: {0}")]
    SmbConnection(String),

    #[error("smb authentication failed: {0}")]
    SmbAuth(String),

    /// A command executed on the share failed
    #[error("smb operation failed: {0}")]
    SmbProtocol(String),

    #[error("{context}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },

    #[error("invalid manifest")]
    Manifest(#[from] serde_json::Error),

    /// A manifest downloaded from the NAS failed the safety validation
    #[error("invalid manifest: {0}")]
    InvalidManifest(String),

    #[error("backup not found: {0}")]
    BackupNotFound(String),

    #[error("invalid path: {0}")]
    InvalidPath(String),

    #[error("cannot seal sensitive sources: {0}")]
    Seal(String),

    #[error("operation interrupted by user")]
    Interrupted,
}

impl BackupError {
    pub fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }
}

/// Configuration specific errors
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("configuration file not found at {0} (run `heelonbackup config init` to create it)")]
    NotFound(PathBuf),

    #[error("cannot access configuration file {path}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("invalid configuration file {path}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    #[error("invalid SMB URL `{0}` (expected smb://host[:port]/share[/folder])")]
    InvalidSmbUrl(String),

    #[error("invalid configuration: {0}")]
    Invalid(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn user_messages_are_lowercase_and_action_oriented() {
        assert_eq!(
            BackupError::SmbAuth("denied".into()).to_string(),
            "smb authentication failed: denied"
        );
        assert_eq!(
            BackupError::SmbProtocol("NT_STATUS_X".into()).to_string(),
            "smb operation failed: NT_STATUS_X"
        );
        assert_eq!(
            BackupError::BackupNotFound("b".into()).to_string(),
            "backup not found: b"
        );
        assert_eq!(
            BackupError::InvalidPath("p".into()).to_string(),
            "invalid path: p"
        );
        assert_eq!(
            BackupError::InvalidManifest("bad".into()).to_string(),
            "invalid manifest: bad"
        );
    }

    #[test]
    fn io_error_keeps_its_context_and_source() {
        let err = BackupError::io(
            "cannot read manifest",
            std::io::Error::new(std::io::ErrorKind::NotFound, "gone"),
        );
        assert_eq!(err.to_string(), "cannot read manifest");
        assert!(err.source().is_some());
    }
}
