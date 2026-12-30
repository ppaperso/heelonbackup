//! Console flows: status of the local backup history, backups stored on the NAS

use super::{Strings, confirm, select};
use crate::config::Config;
use crate::error::Result;
use crate::service::{self, Exit};
use std::path::Path;

/// Status menu entries: each label is paired with its action, so reordering
/// or translating an entry cannot re-route the actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusAction {
    View { all: bool, detailed: bool },
    ClearHistory,
}

fn status_menu(s: &Strings) -> [(&'static str, StatusAction); 4] {
    [
        (
            s.status_summary,
            StatusAction::View {
                all: false,
                detailed: false,
            },
        ),
        (
            s.status_detailed,
            StatusAction::View {
                all: false,
                detailed: true,
            },
        ),
        (
            s.status_full_history,
            StatusAction::View {
                all: true,
                detailed: true,
            },
        ),
        (s.status_clear_history, StatusAction::ClearHistory),
    ]
}

/// Status flow: delegates to the shared `service::status` orchestration
pub(crate) async fn run(s: &'static Strings) -> Result<Exit> {
    let menu = status_menu(s);
    let labels: Vec<&str> = menu.iter().map(|(label, _)| *label).collect();
    let Some(index) = select(s.status_prompt, &labels, 0).await? else {
        return Ok(Exit::Success); // Esc / Ctrl-C: back to the menu
    };
    match menu[index].1 {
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
    use crate::console::strings::Lang;

    #[test]
    fn status_menu_pairs_labels_with_actions() {
        let menu = status_menu(Lang::En.strings());
        assert_eq!(menu.len(), 4);
        assert_eq!(
            menu[0].1,
            StatusAction::View {
                all: false,
                detailed: false
            }
        );
        assert_eq!(
            menu[1].1,
            StatusAction::View {
                all: false,
                detailed: true
            }
        );
        assert_eq!(
            menu[2].1,
            StatusAction::View {
                all: true,
                detailed: true
            }
        );
        assert_eq!(menu[3].1, StatusAction::ClearHistory);
        // both languages expose the same actions in the same order
        let fr = status_menu(Lang::Fr.strings());
        for (en, fr) in menu.iter().zip(fr.iter()) {
            assert_eq!(en.1, fr.1);
        }
    }
}
