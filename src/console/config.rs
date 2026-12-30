//! Console flow: configuration (show / sources / check / path / edit)

use super::{Strings, confirm, input, select};
use crate::backup::Excludes;
use crate::config::{self as cfg, Config, Environment};
use crate::error::{ConfigError, Result};
use crate::service::{self, Exit};
use crate::ui;
use std::path::Path;

/// Configuration menu entries: each label is paired with its action, so
/// reordering or translating an entry cannot re-route the actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConfigChoice {
    Show,
    Sources,
    Check,
    Path,
    EditGuided,
    EditEditor,
    Seal,
}

pub(crate) fn config_menu(s: &Strings) -> [(&'static str, ConfigChoice); 7] {
    [
        (s.config_show, ConfigChoice::Show),
        (s.config_sources, ConfigChoice::Sources),
        (s.config_check, ConfigChoice::Check),
        (s.config_path, ConfigChoice::Path),
        (s.config_edit_common, ConfigChoice::EditGuided),
        (s.config_edit_editor, ConfigChoice::EditEditor),
        (s.config_seal, ConfigChoice::Seal),
    ]
}

/// Edit menu entries, paired the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditChoice {
    Url,
    Username,
    Workgroup,
    Keyring,
    Encrypt,
    Sources,
    Excludes,
    BaseDir,
    Retention,
}

fn edit_menu(s: &Strings) -> [(&'static str, EditChoice); 9] {
    [
        (s.edit_url, EditChoice::Url),
        (s.edit_username, EditChoice::Username),
        (s.edit_workgroup, EditChoice::Workgroup),
        (s.edit_keyring, EditChoice::Keyring),
        (s.edit_encrypt, EditChoice::Encrypt),
        (s.edit_sources, EditChoice::Sources),
        (s.edit_excludes, EditChoice::Excludes),
        (s.edit_base_dir, EditChoice::BaseDir),
        (s.edit_retention, EditChoice::Retention),
    ]
}

/// True for the SMB connection settings: changing them invalidates the
/// session password
fn resets_password(choice: EditChoice) -> bool {
    matches!(
        choice,
        EditChoice::Url
            | EditChoice::Username
            | EditChoice::Workgroup
            | EditChoice::Keyring
            | EditChoice::Encrypt
    )
}

/// Configuration flow: delegates to the shared `service::config` actions.
/// The editor needs the real terminal: the dashboard steps aside while it runs.
pub(crate) async fn run(s: &'static Strings, config_path: &Path) -> Result<Exit> {
    let menu = config_menu(s);
    let labels: Vec<&str> = menu.iter().map(|(label, _)| *label).collect();
    let Some(index) = select(s.config_prompt, &labels, 0).await? else {
        return Ok(Exit::Success); // Esc / Ctrl-C: back to the menu
    };
    match menu[index].1 {
        ConfigChoice::EditGuided => edit_common(s, config_path).await,
        ConfigChoice::Seal => super::seal::configure(s, config_path).await,
        choice => {
            let action = match choice {
                ConfigChoice::Show => service::config::Action::Show,
                ConfigChoice::Sources => service::config::Action::Sources,
                ConfigChoice::Check => service::config::Action::Check,
                ConfigChoice::Path => service::config::Action::Path,
                _ => service::config::Action::Edit,
            };
            if action == service::config::Action::Edit {
                ui::say!("{}", s.editor_running);
                let path = config_path.to_path_buf();
                return super::prompt::suspended(move || service::config::run(&path, Some(action)))
                    .await?;
            }
            service::config::run(config_path, Some(action))
        }
    }
}

async fn edit_common(s: &'static Strings, config_path: &Path) -> Result<Exit> {
    let mut config = Config::load(config_path)?;
    let menu = edit_menu(s);
    let labels: Vec<&str> = menu.iter().map(|(label, _)| *label).collect();
    let Some(index) = select(s.config_edit_prompt, &labels, 0).await? else {
        return Ok(Exit::Success);
    };
    let choice = menu[index].1;
    let reset_password = resets_password(choice);
    let changed = match choice {
        EditChoice::Url => set_text(s.config_url_prompt, &mut config.smb.url).await?,
        EditChoice::Username => set_text(s.config_user_prompt, &mut config.smb.username).await?,
        EditChoice::Workgroup => {
            let mut workgroup = config.smb.workgroup.clone().unwrap_or_default();
            if set_text(s.config_workgroup_prompt, &mut workgroup).await? {
                config.smb.workgroup = (!workgroup.is_empty()).then_some(workgroup);
                true
            } else {
                false
            }
        }
        EditChoice::Keyring => {
            set_bool(s, s.config_keyring_prompt, &mut config.smb.keyring).await?
        }
        EditChoice::Encrypt => {
            set_bool(s, s.config_encrypt_prompt, &mut config.smb.encrypt).await?
        }
        EditChoice::Sources => {
            edit_list(
                s,
                &mut config.backup.sources,
                s.config_add_source,
                s.config_remove_source,
            )
            .await?
        }
        EditChoice::Excludes => {
            edit_list(
                s,
                &mut config.backup.excludes,
                s.config_add_exclusion,
                s.config_remove_exclusion,
            )
            .await?
        }
        EditChoice::BaseDir => set_text(s.config_base_prompt, &mut config.storage.base_dir).await?,
        EditChoice::Retention => {
            let mut retention = config.storage.retention.to_string();
            if set_text(s.config_retention_prompt, &mut retention).await? {
                config.storage.retention = retention.parse().map_err(|_| {
                    ConfigError::Invalid("retention must be a non-negative integer".into())
                })?;
                true
            } else {
                false
            }
        }
    };
    if !changed {
        return Ok(Exit::Success);
    }
    validate_change(&config)?;
    let environment = match Environment::detect() {
        Environment::Dev => "DEV",
        Environment::Prod => "PROD",
    };
    ui::say!("{environment}: {}", config_path.display());
    let title = format!("{} {environment}?", s.config_save_prompt);
    if confirm(&title, s.yes, s.no, false).await? == Some(true) {
        config.save(config_path)?;
        if reset_password {
            cfg::set_session_password(None);
        }
        ui::say!("{}", s.config_saved);
    }
    Ok(Exit::Success)
}

fn validate_change(config: &Config) -> Result<()> {
    config.validate()?;
    Environment::detect().check_base_dir(&config.storage.base_dir)?;
    Excludes::new(&config.backup.excludes)?;
    Ok(())
}

async fn set_text(title: &str, value: &mut String) -> Result<bool> {
    let Some(updated) = input(title, Some(value)).await? else {
        return Ok(false);
    };
    if *value == updated {
        return Ok(false);
    }
    *value = updated;
    Ok(true)
}

async fn set_bool(s: &Strings, title: &str, value: &mut bool) -> Result<bool> {
    let Some(updated) = confirm(title, s.yes, s.no, *value).await? else {
        return Ok(false);
    };
    if *value == updated {
        return Ok(false);
    }
    *value = updated;
    Ok(true)
}

/// List edit menu entries, paired the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListAction {
    Add,
    Remove,
}

async fn edit_list(
    s: &Strings,
    entries: &mut Vec<String>,
    add_title: &str,
    remove_title: &str,
) -> Result<bool> {
    let menu = [
        (s.list_add, ListAction::Add),
        (s.list_remove, ListAction::Remove),
    ];
    let labels: Vec<&str> = menu.iter().map(|(label, _)| *label).collect();
    let Some(index) = select(s.config_edit_prompt, &labels, 0).await? else {
        return Ok(false);
    };
    if menu[index].1 == ListAction::Add {
        let Some(entry) = input(add_title, None).await? else {
            return Ok(false);
        };
        if entry.trim().is_empty() {
            return Err(ConfigError::Invalid("entry must not be empty".into()).into());
        }
        entries.push(entry);
    } else {
        if entries.is_empty() {
            ui::say!("{}", s.config_empty_list);
            return Ok(false);
        }
        let choices: Vec<&str> = entries.iter().map(String::as_str).collect();
        let Some(index) = select(remove_title, &choices, 0).await? else {
            return Ok(false);
        };
        entries.remove(index);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::prompt::{self, Answer, Kind, Request};
    use crate::console::strings::Lang;
    use tokio::sync::mpsc;

    async fn answer(rx: &mut mpsc::UnboundedReceiver<Request>, index: usize, default: usize) {
        let request = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
            .await
            .unwrap()
            .unwrap();
        let Request::Ask { kind, reply, .. } = request else {
            panic!("expected dialog");
        };
        assert!(matches!(kind, Kind::Select { default: d, .. } if d == default));
        reply.send(Some(Answer::Index(index))).unwrap();
    }

    async fn answer_text(rx: &mut mpsc::UnboundedReceiver<Request>, text: &str) {
        let request = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
            .await
            .unwrap()
            .unwrap();
        let Request::Ask { kind, reply, .. } = request else {
            panic!("expected dialog");
        };
        assert!(matches!(kind, Kind::Input { masked: false, .. }));
        reply.send(Some(Answer::Text(text.into()))).unwrap();
    }

    #[test]
    fn config_menu_pairs_labels_with_choices() {
        let menu = config_menu(Lang::En.strings());
        assert_eq!(menu.len(), 7);
        assert_eq!(menu[0].1, ConfigChoice::Show);
        assert_eq!(menu[1].1, ConfigChoice::Sources);
        assert_eq!(menu[2].1, ConfigChoice::Check);
        assert_eq!(menu[3].1, ConfigChoice::Path);
        assert_eq!(menu[4].1, ConfigChoice::EditGuided);
        assert_eq!(menu[5].1, ConfigChoice::EditEditor);
        assert_eq!(menu[6].1, ConfigChoice::Seal);
        // both languages expose the same choices in the same order
        let fr = config_menu(Lang::Fr.strings());
        for (en, fr) in menu.iter().zip(fr.iter()) {
            assert_eq!(en.1, fr.1);
        }
    }

    #[test]
    fn edit_menu_pairs_labels_with_choices() {
        let menu = edit_menu(Lang::En.strings());
        assert_eq!(menu.len(), 9);
        assert_eq!(menu[0].1, EditChoice::Url);
        assert_eq!(menu[4].1, EditChoice::Encrypt);
        assert_eq!(menu[8].1, EditChoice::Retention);
        let fr = edit_menu(Lang::Fr.strings());
        for (en, fr) in menu.iter().zip(fr.iter()) {
            assert_eq!(en.1, fr.1);
        }
        assert!(resets_password(EditChoice::Url));
        assert!(resets_password(EditChoice::Encrypt));
        assert!(!resets_password(EditChoice::Sources));
        assert!(!resets_password(EditChoice::Retention));
    }

    #[test]
    fn edited_settings_are_validated_before_saving() {
        let mut config = Config::default();
        config.smb.keyring = true;
        assert!(validate_change(&config).is_ok());

        config.backup.excludes.push("[".into());
        assert!(validate_change(&config).is_err());
        config.backup.excludes.clear();
        config.backup.sources.clear();
        assert!(validate_change(&config).is_err());
        config.backup.sources.push("/tmp".into());
        config.storage.base_dir = match Environment::detect() {
            Environment::Dev => "production".into(),
            Environment::Prod => "dev_test".into(),
        };
        assert!(validate_change(&config).is_err());
    }

    #[tokio::test]
    async fn keyring_change_requires_confirmation_and_preserves_other_settings() {
        let _guard = prompt::TEST_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut config = Config::default();
        config.backup.sources = vec!["/tmp/example,with-comma".into()];
        config.save(&path).unwrap();
        let original = std::fs::read(&path).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        prompt::connect(Some(tx));

        for confirm_save in [1, 0] {
            let operation = tokio::spawn({
                let path = path.clone();
                async move { edit_common(Lang::Fr.strings(), &path).await }
            });
            answer(&mut rx, 3, 0).await;
            answer(&mut rx, 0, 1).await;
            answer(&mut rx, confirm_save, 1).await;
            assert_eq!(operation.await.unwrap().unwrap(), Exit::Success);
            if confirm_save == 1 {
                assert_eq!(std::fs::read(&path).unwrap(), original);
            }
        }
        prompt::connect(None);
        let saved = Config::load(&path).unwrap();
        assert!(saved.smb.keyring);
        assert_eq!(saved.backup.sources, config.backup.sources);
    }

    #[tokio::test]
    async fn list_edits_preserve_paths_and_reject_invalid_configuration() {
        let _guard = prompt::TEST_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut config = Config::default();
        config.backup.sources = vec!["/tmp/original".into()];
        config.save(&path).unwrap();
        let original = std::fs::read(&path).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        prompt::connect(Some(tx));

        let operation = tokio::spawn({
            let path = path.clone();
            async move { edit_common(Lang::En.strings(), &path).await }
        });
        answer(&mut rx, 6, 0).await;
        answer(&mut rx, 0, 0).await;
        answer_text(&mut rx, "[").await;
        assert!(operation.await.unwrap().is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);

        let operation = tokio::spawn({
            let path = path.clone();
            async move { edit_common(Lang::En.strings(), &path).await }
        });
        answer(&mut rx, 5, 0).await;
        answer(&mut rx, 1, 0).await;
        answer(&mut rx, 0, 0).await;
        assert!(operation.await.unwrap().is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);

        let operation = tokio::spawn({
            let path = path.clone();
            async move { edit_common(Lang::En.strings(), &path).await }
        });
        answer(&mut rx, 5, 0).await;
        answer(&mut rx, 0, 0).await;
        answer_text(&mut rx, "/tmp/with,comma").await;
        answer(&mut rx, 0, 1).await;
        assert_eq!(operation.await.unwrap().unwrap(), Exit::Success);
        prompt::connect(None);
        assert_eq!(
            Config::load(&path).unwrap().backup.sources,
            ["/tmp/original", "/tmp/with,comma"]
        );
    }
}
