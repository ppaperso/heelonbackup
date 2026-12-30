//! Sealed sources: sensitive paths archived locally with age before any
//! NAS transfer, and the validation of their configuration.
use super::smb::{is_safe_component, is_safe_for_smbclient};
use crate::error::ConfigError;
use serde::{Deserialize, Serialize};
use std::path::Path;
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
#[cfg(test)]
mod tests {
    use super::*;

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
}
