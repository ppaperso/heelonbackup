//! Bilingual (EN/FR) labels of the interactive console
//!
//! The rest of the application (CLI, errors, logs) stays in English; only the
//! console chrome is bilingual (header, panels, menu, dialogs). The service
//! output shown in the terminal pane stays in English, like the CLI. The active
//! language is stored in the configuration file (`language`: "en" | "fr",
//! default "en") and toggled with the `L` key (« Langue / Language »).

use crate::storage::BackupStatus;

/// Console UI language
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lang {
    En,
    Fr,
}

impl Lang {
    /// From the `language` configuration value; anything else falls back to English
    pub(crate) fn from_config(value: &str) -> Self {
        match value {
            "fr" => Self::Fr,
            _ => Self::En,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Fr => "fr",
        }
    }

    pub(crate) fn toggle(self) -> Self {
        match self {
            Self::En => Self::Fr,
            Self::Fr => Self::En,
        }
    }

    pub(crate) fn strings(self) -> &'static Strings {
        match self {
            Self::En => &EN,
            Self::Fr => &FR,
        }
    }
}

/// Console labels, in one language
pub(crate) struct Strings {
    pub lang: Lang,
    // header and panels
    pub env_dev: &'static str,
    pub env_prod: &'static str,
    pub panel_nas: &'static str,
    pub panel_last: &'static str,
    pub panel_actions: &'static str,
    pub panel_terminal: &'static str,
    pub nas_online: &'static str,
    pub nas_offline: &'static str,
    pub nas_checking: &'static str,
    pub nas_no_config: &'static str,
    pub field_share: &'static str,
    pub field_folder: &'static str,
    pub field_sources: &'static str,
    pub field_retention: &'static str,
    pub field_encryption: &'static str,
    pub field_status: &'static str,
    pub field_date: &'static str,
    pub field_size: &'static str,
    pub field_duration: &'static str,
    pub field_last_ok: &'static str,
    pub on: &'static str,
    pub off: &'static str,
    pub files: &'static str,
    pub no_history: &'static str,
    pub stale_warning: &'static str,
    pub partial: &'static str,
    pub status_completed: &'static str,
    pub status_with_errors: &'static str,
    pub status_failed: &'static str,
    pub status_in_progress: &'static str,
    pub terminal_empty: &'static str,
    pub keys_idle: &'static str,
    pub keys_busy: &'static str,
    pub keys_prompt: &'static str,
    pub keys_terminal: &'static str,
    pub keep_all: &'static str,
    pub running: &'static str,
    pub busy_refused: &'static str,
    pub interrupt_requested: &'static str,
    pub result_ok: &'static str,
    pub result_warnings: &'static str,
    pub result_failed: &'static str,
    pub result_interrupted: &'static str,
    pub error: &'static str,
    pub password_prompt: &'static str,
    pub password_rejected: &'static str,
    pub editor_running: &'static str,
    // main menu
    pub menu_backup: &'static str,
    pub menu_status: &'static str,
    pub menu_list: &'static str,
    pub menu_verify: &'static str,
    pub menu_restore: &'static str,
    pub menu_seal: &'static str,
    pub menu_config: &'static str,
    pub menu_language: &'static str,
    pub menu_quit: &'static str,
    pub language_saved: &'static str,
    // flows
    pub status_prompt: &'static str,
    pub status_summary: &'static str,
    pub status_detailed: &'static str,
    pub status_full_history: &'static str,
    pub status_clear_history: &'static str,
    pub history_clear_prompt: &'static str,
    pub config_prompt: &'static str,
    pub config_show: &'static str,
    pub config_sources: &'static str,
    pub config_check: &'static str,
    pub config_path: &'static str,
    pub config_edit_common: &'static str,
    pub config_edit_editor: &'static str,
    pub config_seal: &'static str,
    pub config_edit_prompt: &'static str,
    pub edit_url: &'static str,
    pub edit_username: &'static str,
    pub edit_workgroup: &'static str,
    pub edit_keyring: &'static str,
    pub edit_encrypt: &'static str,
    pub edit_sources: &'static str,
    pub edit_excludes: &'static str,
    pub edit_base_dir: &'static str,
    pub edit_retention: &'static str,
    pub config_url_prompt: &'static str,
    pub config_user_prompt: &'static str,
    pub config_workgroup_prompt: &'static str,
    pub config_keyring_prompt: &'static str,
    pub config_encrypt_prompt: &'static str,
    pub list_add: &'static str,
    pub list_remove: &'static str,
    pub config_add_source: &'static str,
    pub config_remove_source: &'static str,
    pub config_add_exclusion: &'static str,
    pub config_remove_exclusion: &'static str,
    pub config_empty_list: &'static str,
    pub config_base_prompt: &'static str,
    pub config_retention_prompt: &'static str,
    pub config_save_prompt: &'static str,
    pub config_saved: &'static str,
    pub yes: &'static str,
    pub no: &'static str,
    pub backup_source_prompt: &'static str,
    pub backup_configured: &'static str,
    pub backup_specific_paths: &'static str,
    pub backup_sealed_only: &'static str,
    pub backup_paths_prompt: &'static str,
    pub backup_list_prompt: &'static str,
    pub backup_dryrun_prompt: &'static str,
    pub backup_run_prompt: &'static str,
    pub backup_incremental_prompt: &'static str,
    pub seal_run_prompt: &'static str,
    pub seal_action_prompt: &'static str,
    pub seal_create_archives: &'static str,
    pub seal_backup_only: &'static str,
    pub seal_add_source: &'static str,
    pub seal_store_passphrase: &'static str,
    pub sealed_backup_prompt: &'static str,
    pub seal_source_prompt: &'static str,
    pub seal_archive_prompt: &'static str,
    pub seal_staging_prompt: &'static str,
    pub seal_save_prompt: &'static str,
    pub seal_secret_warning: &'static str,
    pub seal_password_prompt: &'static str,
    pub seal_password_confirm: &'static str,
    pub verify_prompt: &'static str,
    pub verify_latest: &'static str,
    pub verify_deep_prompt: &'static str,
    pub no_backup_on_nas: &'static str,
    pub restore_prompt: &'static str,
    pub restore_latest: &'static str,
    pub restore_target_prompt: &'static str,
    pub restore_paths_prompt: &'static str,
    pub restore_overwrite_prompt: &'static str,
    pub restore_run_prompt: &'static str,
}

impl Strings {
    /// Localized backup status
    pub(crate) fn status(&self, status: BackupStatus) -> &'static str {
        match status {
            BackupStatus::Completed => self.status_completed,
            BackupStatus::CompletedWithErrors => self.status_with_errors,
            BackupStatus::Failed => self.status_failed,
            BackupStatus::InProgress => self.status_in_progress,
        }
    }

    /// `5 min ago` / `il y a 5 min` from an age in seconds
    pub(crate) fn age(&self, secs: i64) -> String {
        let secs = secs.max(0);
        let (n, unit_en, unit_fr) = match secs {
            0..60 => {
                return match self.lang {
                    Lang::En => "just now".into(),
                    Lang::Fr => "à l'instant".into(),
                };
            }
            60..3600 => (secs / 60, "min", "min"),
            3600..86400 => (secs / 3600, "h", "h"),
            _ => (secs / 86400, "days", "jours"),
        };
        match self.lang {
            Lang::En => format!("{n} {unit_en} ago"),
            Lang::Fr => format!("il y a {n} {unit_fr}"),
        }
    }
}

pub(crate) static EN: Strings = Strings {
    lang: Lang::En,
    env_dev: "DEV",
    env_prod: "PROD",
    panel_nas: "NAS",
    panel_last: "Last backup",
    panel_actions: "Actions",
    panel_terminal: "Terminal",
    nas_online: "ONLINE",
    nas_offline: "OFFLINE",
    nas_checking: "checking…",
    nas_no_config: "no valid configuration (Configuration → check)",
    field_share: "Share",
    field_folder: "Folder",
    field_sources: "Sources",
    field_retention: "Retention",
    field_encryption: "Encryption",
    field_status: "Status",
    field_date: "Date",
    field_size: "Size",
    field_duration: "Duration",
    field_last_ok: "Last success",
    on: "on",
    off: "off",
    files: "files",
    no_history: "No backup recorded on this computer yet.",
    stale_warning: "last success is over 7 days old: time for a new backup",
    partial: "partial",
    status_completed: "Completed",
    status_with_errors: "Completed with errors",
    status_failed: "Failed",
    status_in_progress: "In progress (or interrupted)",
    terminal_empty: "Output of the operations appears here.",
    keys_idle: "↑↓ choose · Enter run · letter = shortcut · Tab/→ terminal · L language · q quit",
    keys_busy: "Ctrl-C interrupt · Tab switch panel",
    keys_prompt: "↑↓ choose · Enter confirm · Esc cancel",
    keys_terminal: "↑↓ scroll · PgUp/PgDn page · Home/End top/bottom · Tab/←/Esc menu",
    keep_all: "keep all",
    running: "Running:",
    busy_refused: "An operation is already running (Ctrl-C to interrupt it).",
    interrupt_requested: "Interruption requested: stopping the transfer…",
    result_ok: "Finished",
    result_warnings: "Finished with warnings",
    result_failed: "Failed",
    result_interrupted: "Interrupted",
    error: "Error",
    password_prompt: "SMB password for",
    password_rejected: "The NAS rejected the password: it will be asked again.",
    editor_running: "Editor open in the terminal…",
    menu_backup: "Start a backup",
    menu_status: "Status / history",
    menu_list: "Backups on the NAS",
    menu_verify: "Verify a backup",
    menu_restore: "Restore",
    menu_seal: "Seal sensitive sources",
    menu_config: "Configuration",
    menu_language: "Langue / Language",
    menu_quit: "Quit",
    language_saved: "Language switched to English (saved in the configuration file).",
    status_prompt: "What do you want to see?",
    status_summary: "Last backup summary",
    status_detailed: "Last backup (detailed)",
    status_full_history: "Full history",
    status_clear_history: "Clear local history (not NAS backups)",
    history_clear_prompt: "Delete these local summaries? NAS backups are unchanged",
    config_prompt: "Configuration: what do you want to do?",
    config_show: "Show the configuration",
    config_sources: "Show the sources and exclusions",
    config_check: "Check config and sealed sources",
    config_path: "Configuration file path",
    config_edit_common: "Edit common settings in the console",
    config_edit_editor: "Open in $EDITOR",
    config_seal: "Configure a sealed source",
    config_edit_prompt: "Which setting do you want to change?",
    edit_url: "NAS share URL",
    edit_username: "SMB username",
    edit_workgroup: "SMB workgroup",
    edit_keyring: "SMB session keyring",
    edit_encrypt: "SMB encryption",
    edit_sources: "Backup sources",
    edit_excludes: "Exclude patterns",
    edit_base_dir: "NAS backup folder",
    edit_retention: "Retention (0 = keep all)",
    config_url_prompt: "NAS share URL (smb://host/share)",
    config_user_prompt: "SMB username",
    config_workgroup_prompt: "SMB workgroup (empty = none)",
    config_keyring_prompt: "Use the shared HeelonBackup SMB keyring entry for this NAS and account?",
    config_encrypt_prompt: "Require SMB encryption?",
    list_add: "Add an entry",
    list_remove: "Remove an entry",
    config_add_source: "Source path to add",
    config_remove_source: "Select a source to remove",
    config_add_exclusion: "Exclude pattern to add",
    config_remove_exclusion: "Select an exclude pattern to remove",
    config_empty_list: "There are no entries to remove.",
    config_base_prompt: "NAS backup folder (relative to the share)",
    config_retention_prompt: "Backups to keep (0 = all; full backups can delete older ones)",
    config_save_prompt: "Save this change to",
    config_saved: "Configuration saved.",
    yes: "Yes",
    no: "No",
    backup_source_prompt: "What to back up?",
    backup_configured: "Configured sources",
    backup_specific_paths: "Specific files/folders",
    backup_sealed_only: "Sealed archives only",
    backup_paths_prompt: "Paths to back up (comma separated, empty = configured sources)",
    backup_list_prompt: "List every file in the dry run?",
    backup_dryrun_prompt: "Run a dry run first (recommended)?",
    backup_run_prompt: "Start the real backup now?",
    backup_incremental_prompt: "Incremental backup (only new and changed files are transferred)?",
    seal_run_prompt: "Create the encrypted archives locally now (no NAS transfer)?",
    seal_action_prompt: "Sensitive sources: what do you want to do?",
    seal_create_archives: "Create encrypted archives locally",
    seal_backup_only: "Back up sealed archives only",
    seal_add_source: "Add/update a sealed source",
    seal_store_passphrase: "Store/replace recovery passphrase in keyring",
    sealed_backup_prompt: "NAS deletion finished? Upload sealed archives only now?",
    seal_source_prompt: "Sensitive file/folder to add or update",
    seal_archive_prompt: "Unique archive filename (.tar.gz.age)",
    seal_staging_prompt: "Private staging directory (outside sensitive sources)",
    seal_save_prompt: "Save this sealed configuration? Other sources are preserved",
    seal_secret_warning: "Store/replace the keyring passphrase?\nOld archives need their old passphrase.\nKeep an independent offline copy.\nAn environment override still wins.",
    seal_password_prompt: "Recovery passphrase (keep an independent offline copy)",
    seal_password_confirm: "Confirm recovery passphrase",
    verify_prompt: "Which backup do you want to verify?",
    verify_latest: "Latest usable backup",
    verify_deep_prompt: "Deep verification (download every file and check its SHA-256; slow)?",
    no_backup_on_nas: "No backup found on the NAS.",
    restore_prompt: "Which backup do you want to restore?",
    restore_latest: "Latest usable backup",
    restore_target_prompt: "Target folder (empty = original locations)",
    restore_paths_prompt: "Only restore these paths (comma separated, empty = everything)",
    restore_overwrite_prompt: "Overwrite existing files that differ from the backup?",
    restore_run_prompt: "Run the restore now?",
};

pub(crate) static FR: Strings = Strings {
    lang: Lang::Fr,
    env_dev: "DEV",
    env_prod: "PROD",
    panel_nas: "NAS",
    panel_last: "Dernière sauvegarde",
    panel_actions: "Actions",
    panel_terminal: "Terminal",
    nas_online: "EN LIGNE",
    nas_offline: "HORS LIGNE",
    nas_checking: "vérification…",
    nas_no_config: "configuration invalide (Configuration → check)",
    field_share: "Partage",
    field_folder: "Dossier",
    field_sources: "Sources",
    field_retention: "Rétention",
    field_encryption: "Chiffrement",
    field_status: "Statut",
    field_date: "Date",
    field_size: "Taille",
    field_duration: "Durée",
    field_last_ok: "Dernier succès",
    on: "activé",
    off: "désactivé",
    files: "fichiers",
    no_history: "Aucune sauvegarde enregistrée sur cet ordinateur.",
    stale_warning: "dernier succès il y a plus de 7 jours : lancez une sauvegarde",
    partial: "partielle",
    status_completed: "Terminée",
    status_with_errors: "Terminée avec erreurs",
    status_failed: "Échec",
    status_in_progress: "En cours (ou interrompue)",
    terminal_empty: "La sortie des opérations s'affiche ici.",
    keys_idle: "↑↓ choisir · Entrée lancer · lettre = raccourci · Tab/→ terminal · L langue · q quitter",
    keys_busy: "Ctrl-C interrompre · Tab changer de panneau",
    keys_prompt: "↑↓ choisir · Entrée valider · Échap annuler",
    keys_terminal: "↑↓ défiler · PgPréc/PgSuiv page · Début/Fin haut/bas · Tab/←/Échap menu",
    keep_all: "tout garder",
    running: "En cours :",
    busy_refused: "Une opération est déjà en cours (Ctrl-C pour l'interrompre).",
    interrupt_requested: "Interruption demandée : arrêt du transfert…",
    result_ok: "Terminé",
    result_warnings: "Terminé avec avertissements",
    result_failed: "Échec",
    result_interrupted: "Interrompu",
    error: "Erreur",
    password_prompt: "Mot de passe SMB pour",
    password_rejected: "Le NAS a refusé le mot de passe : il sera redemandé.",
    editor_running: "Éditeur ouvert dans le terminal…",
    menu_backup: "Lancer une sauvegarde",
    menu_status: "Statut / historique",
    menu_list: "Sauvegardes sur le NAS",
    menu_verify: "Vérifier une sauvegarde",
    menu_restore: "Restaurer",
    menu_seal: "Sceller les sources",
    menu_config: "Configuration",
    menu_language: "Langue / Language",
    menu_quit: "Quitter",
    language_saved: "Langue changée : français (enregistrée dans le fichier de configuration).",
    status_prompt: "Que voulez-vous voir ?",
    status_summary: "Résumé de la dernière sauvegarde",
    status_detailed: "Dernière sauvegarde (détaillée)",
    status_full_history: "Historique complet",
    status_clear_history: "Effacer l'historique local (pas les backups NAS)",
    history_clear_prompt: "Supprimer ces résumés locaux ? Backups NAS inchangés",
    config_prompt: "Configuration : que voulez-vous faire ?",
    config_show: "Voir la configuration",
    config_sources: "Voir les sources et exclusions",
    config_check: "Vérifier config et sources scellées",
    config_path: "Chemin du fichier de configuration",
    config_edit_common: "Modifier les réglages courants dans la console",
    config_edit_editor: "Ouvrir dans $EDITOR",
    config_seal: "Configurer une source scellée",
    config_edit_prompt: "Quel réglage modifier ?",
    edit_url: "Adresse du partage NAS",
    edit_username: "Utilisateur SMB",
    edit_workgroup: "Groupe de travail SMB",
    edit_keyring: "Trousseau de session SMB",
    edit_encrypt: "Chiffrement SMB",
    edit_sources: "Sources à sauvegarder",
    edit_excludes: "Motifs d'exclusion",
    edit_base_dir: "Dossier de sauvegarde sur le NAS",
    edit_retention: "Rétention (0 = tout garder)",
    config_url_prompt: "Adresse du partage NAS (smb://hôte/partage)",
    config_user_prompt: "Utilisateur SMB",
    config_workgroup_prompt: "Groupe de travail SMB (vide = aucun)",
    config_keyring_prompt: "Utiliser l'entrée SMB HeelonBackup partagée pour ce NAS et ce compte ?",
    config_encrypt_prompt: "Exiger le chiffrement SMB ?",
    list_add: "Ajouter une entrée",
    list_remove: "Supprimer une entrée",
    config_add_source: "Chemin source à ajouter",
    config_remove_source: "Choisir une source à supprimer",
    config_add_exclusion: "Motif d'exclusion à ajouter",
    config_remove_exclusion: "Choisir un motif d'exclusion à supprimer",
    config_empty_list: "Aucune entrée à supprimer.",
    config_base_prompt: "Dossier de sauvegarde NAS (relatif au partage)",
    config_retention_prompt: "À conserver (0 = toutes ; un backup complet peut supprimer les anciennes)",
    config_save_prompt: "Enregistrer cette modification dans",
    config_saved: "Configuration enregistrée.",
    yes: "Oui",
    no: "Non",
    backup_source_prompt: "Que sauvegarder ?",
    backup_configured: "Sources configurées",
    backup_specific_paths: "Fichiers/dossiers précis",
    backup_sealed_only: "Archives scellées uniquement",
    backup_paths_prompt: "Chemins à sauvegarder (séparés par des virgules, vide = sources configurées)",
    backup_list_prompt: "Lister tous les fichiers dans le dry-run ?",
    backup_dryrun_prompt: "Faire d'abord un dry-run (recommandé) ?",
    backup_run_prompt: "Lancer la vraie sauvegarde maintenant ?",
    backup_incremental_prompt: "Sauvegarde incrémentale (seuls les fichiers nouveaux et modifiés sont transférés) ?",
    seal_run_prompt: "Créer les archives chiffrées localement maintenant (sans transfert NAS) ?",
    seal_action_prompt: "Sources sensibles : que voulez-vous faire ?",
    seal_create_archives: "Créer les archives chiffrées localement",
    seal_backup_only: "Sauvegarder uniquement les archives scellées",
    seal_add_source: "Ajouter/modifier une source scellée",
    seal_store_passphrase: "Enregistrer/remplacer la passphrase dans le trousseau",
    sealed_backup_prompt: "Suppression NAS terminée ? Envoyer uniquement les archives scellées ?",
    seal_source_prompt: "Fichier/dossier sensible à ajouter ou modifier",
    seal_archive_prompt: "Nom d'archive unique (.tar.gz.age)",
    seal_staging_prompt: "Dossier de staging privé (hors des sources sensibles)",
    seal_save_prompt: "Enregistrer cette configuration ? Autres sources conservées",
    seal_secret_warning: "Enregistrer/remplacer la passphrase ?\nLes anciens backups gardent leur passphrase.\nGardez une copie indépendante hors ligne.\nLa variable d'environnement est prioritaire.",
    seal_password_prompt: "Passphrase de récupération (gardez une copie indépendante hors ligne)",
    seal_password_confirm: "Confirmer la passphrase de récupération",
    verify_prompt: "Quelle sauvegarde voulez-vous vérifier ?",
    verify_latest: "Dernière sauvegarde utilisable",
    verify_deep_prompt: "Vérification approfondie (télécharge chaque fichier et vérifie le SHA-256 ; lent) ?",
    no_backup_on_nas: "Aucune sauvegarde trouvée sur le NAS.",
    restore_prompt: "Quelle sauvegarde voulez-vous restaurer ?",
    restore_latest: "Dernière sauvegarde utilisable",
    restore_target_prompt: "Dossier cible (vide = emplacements d'origine)",
    restore_paths_prompt: "Restaurer seulement ces chemins (séparés par des virgules, vide = tout)",
    restore_overwrite_prompt: "Écraser les fichiers existants différents de la sauvegarde ?",
    restore_run_prompt: "Lancer la restauration maintenant ?",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lang_roundtrip_and_toggle() {
        assert_eq!(Lang::from_config("en"), Lang::En);
        assert_eq!(Lang::from_config("fr"), Lang::Fr);
        assert_eq!(Lang::from_config("de"), Lang::En); // invalid falls back to English
        assert_eq!(Lang::En.toggle(), Lang::Fr);
        assert_eq!(Lang::Fr.toggle(), Lang::En);
        assert_eq!(Lang::from_config(Lang::Fr.as_str()), Lang::Fr);
    }

    #[test]
    fn both_languages_define_the_menu() {
        for lang in [Lang::En, Lang::Fr] {
            let s = lang.strings();
            assert_eq!(s.lang, lang);
            // every menu entry is a named field: a missing translation is a
            // compile error, not a silent positional shift
            for label in [
                s.status_summary,
                s.status_detailed,
                s.status_full_history,
                s.status_clear_history,
                s.config_show,
                s.config_sources,
                s.config_check,
                s.config_path,
                s.config_edit_common,
                s.config_edit_editor,
                s.config_seal,
                s.edit_url,
                s.edit_username,
                s.edit_workgroup,
                s.edit_keyring,
                s.edit_encrypt,
                s.edit_sources,
                s.edit_excludes,
                s.edit_base_dir,
                s.edit_retention,
                s.list_add,
                s.list_remove,
                s.backup_configured,
                s.backup_specific_paths,
                s.backup_sealed_only,
                s.seal_create_archives,
                s.seal_backup_only,
                s.seal_add_source,
                s.seal_store_passphrase,
            ] {
                assert!(!label.is_empty());
            }
            assert_ne!(s.yes, s.no);
        }
        assert_ne!(Lang::En.strings().menu_quit, Lang::Fr.strings().menu_quit);
        assert_ne!(
            Lang::En.strings().menu_backup,
            Lang::Fr.strings().menu_backup
        );
        assert_ne!(
            Lang::En.strings().config_check,
            Lang::Fr.strings().config_check
        );
    }

    #[test]
    fn localized_ages() {
        let (en, fr) = (Lang::En.strings(), Lang::Fr.strings());
        assert_eq!(en.age(10), "just now");
        assert_eq!(fr.age(10), "à l'instant");
        assert_eq!(en.age(300), "5 min ago");
        assert_eq!(fr.age(7200), "il y a 2 h");
        assert_eq!(fr.age(3 * 86400), "il y a 3 jours");
        assert_eq!(en.age(-5), "just now");
    }

    #[test]
    fn localized_statuses() {
        assert_eq!(Lang::Fr.strings().status(BackupStatus::Failed), "Échec");
        assert_eq!(
            Lang::En.strings().status(BackupStatus::Completed),
            "Completed"
        );
    }
}
