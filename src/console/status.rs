//! Console flows: status of the local backup history, backups stored on the NAS

use super::{Strings, confirm, select};
use crate::config::Config;
use crate::error::Result;
use crate::service::{self, Exit};
use std::path::Path;

/// Menu index -> action of the status menu. Must stay in sync with
/// `Strings::status_options` (EN and FR arrays): reordering an entry there
/// re-routes the actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusAction {
    View { all: bool, detailed: bool },
    ClearHistory,
}

fn status_action(index: usize) -> StatusAction {
    match index {
        0 => StatusAction::View {
            all: false,
            detailed: false,
        },
        1 => StatusAction::View {
            all: false,
            detailed: true,
        },
        3 => StatusAction::ClearHistory,
        _ => StatusAction::View {
            all: true,
            detailed: true,
        },
    }
}

/// Status flow: delegates to the shared `service::status` orchestration
pub(crate) async fn run(s: &'static Strings) -> Result<Exit> {
    let Some(index) = select(s.status_prompt, &s.status_options, 0).await? else {
        return Ok(Exit::Success); // Esc / Ctrl-C: back to the menu
    };
    match status_action(index) {
        StatusAction::ClearHistory => {
            let cleanup = service::history::Cleanup::preview()?;
            clear_history(s, cleanup).await
        }
        StatusAction::View { all, detailed } => Ok(service::status::status(all, detailed)),
    }
}

pub(crate) async fn clear_history(
    s: &'static Strings,
    cleanup: service::history::Cleanup,
) -> Result<Exit> {
    if cleanup.count() == 0 {
        return Ok(Exit::Success);
    }
    let title = format!("{} ({})", s.history_clear_prompt, cleanup.count());
    if confirm(&title, s.yes, s.no, false).await? == Some(true) {
        cleanup.execute()
    } else {
        Ok(Exit::Success)
    }
}

/// Backups on the NAS: same `service::status::list` as `heelonbackup list`
pub(crate) async fn run_list(s: &'static Strings, config_path: &Path) -> Result<Exit> {
    let config = Config::load(config_path)?;
    if !super::ensure_password(s, &config).await? {
        return Ok(Exit::Success); // password dialog cancelled
    }
    service::status::list(&config).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_action_mapping() {
        assert_eq!(
            status_action(0),
            StatusAction::View {
                all: false,
                detailed: false
            }
        );
        assert_eq!(
            status_action(1),
            StatusAction::View {
                all: false,
                detailed: true
            }
        );
        assert_eq!(
            status_action(2),
            StatusAction::View {
                all: true,
                detailed: true
            }
        );
        assert_eq!(status_action(3), StatusAction::ClearHistory);
    }
}
