use std::process::Command;

#[test]
fn development_paths_use_runtime_directory_not_build_directory() {
    let working = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let binary = env!("CARGO_BIN_EXE_heelonbackup");

    let run = |dev_root: Option<&std::path::Path>| {
        let mut command = Command::new(binary);
        command
            .current_dir(working.path())
            .env("HEELONBACKUP_ENV", "dev")
            .env_remove("HEELONBACKUP_DEV_ROOT")
            .args(["config", "path"]);
        if let Some(path) = dev_root {
            command.env("HEELONBACKUP_DEV_ROOT", path);
        }

        let output = command.output().unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };

    assert_eq!(run(None), "./.heelonbackup/config.json");
    assert_eq!(
        run(Some(root.path())),
        root.path()
            .join(".heelonbackup/config.json")
            .to_str()
            .unwrap()
    );

    let output = Command::new(binary)
        .current_dir(working.path())
        .env("HEELONBACKUP_ENV", "prod")
        .env("HEELONBACKUP_DEV_ROOT", root.path())
        .env("XDG_CONFIG_HOME", working.path())
        .args(["config", "path"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        working
            .path()
            .join("heelonbackup/config.json")
            .to_str()
            .unwrap()
    );
}

#[test]
fn backup_dry_run_warns_for_missing_sources_and_skipped_files() {
    use heelonbackup::config::Config;
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("file"), b"synthetic data").unwrap();
    symlink("file", source.join("link")).unwrap();
    let config_path = root.path().join("config.json");
    let mut config = Config::default();
    config.backup.sources = vec![
        source.to_string_lossy().into_owned(),
        root.path().join("missing").to_string_lossy().into_owned(),
    ];
    config.storage.base_dir = "dev_test".into();
    config.save(&config_path).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_heelonbackup"))
        .env("HEELONBACKUP_ENV", "dev")
        .env("HEELONBACKUP_DEV_ROOT", root.path())
        .args([
            "--config",
            config_path.to_str().unwrap(),
            "backup",
            "--dry-run",
            "--list",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("Skipped:         1"));
    assert!(stdout.contains("cannot resolve configured source"));
    assert!(stdout.contains("Links:           1 symbolic links"));
    assert!(stdout.contains(&format!("{} -> file", source.join("link").display())));
    assert!(stdout.contains("Dry run completed with skipped entries"));
    assert!(!stdout.contains("Dry run OK"));
}

#[test]
fn config_check_reports_sealed_sources_and_invalid_fields() {
    use heelonbackup::config::{Config, SealSecret, SealedConfig, SealedItem};
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let sensitive = root.path().join("sensitive");
    let missing = root.path().join("missing");
    std::fs::create_dir(&source).unwrap();
    std::fs::create_dir(&sensitive).unwrap();
    let config_path = root.path().join("config.json");
    let mut config = Config::default();
    config.backup.sources = vec![source.display().to_string()];
    config.storage.base_dir = "dev_test".into();
    config.sealed = Some(SealedConfig {
        staging_dir: root.path().join("staging").display().to_string(),
        secret: SealSecret::default(),
        items: vec![
            SealedItem {
                path: sensitive.display().to_string(),
                archive: "sensitive.tar.gz.age".into(),
            },
            SealedItem {
                path: missing.display().to_string(),
                archive: "missing.tar.gz.age".into(),
            },
        ],
    });
    config.save(&config_path).unwrap();

    let check = || {
        Command::new(env!("CARGO_BIN_EXE_heelonbackup"))
            .env("HEELONBACKUP_ENV", "dev")
            .env("HEELONBACKUP_DEV_ROOT", root.path())
            .args(["--config", config_path.to_str().unwrap(), "config", "check"])
            .output()
            .unwrap()
    };
    let output = check();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(stdout.contains(&format!(
        "✓ {} -> sensitive.tar.gz.age",
        sensitive.display()
    )));
    assert!(stdout.contains(&format!("✗ {}", missing.display())));
    assert!(!stdout.contains("Configuration is valid"));

    std::fs::create_dir(&missing).unwrap();
    let output = check();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success());
    assert!(stdout.contains(&format!("✓ {} -> missing.tar.gz.age", missing.display())));
    assert!(stdout.contains("keyring secrets and file contents were not checked"));

    let mut json = serde_json::to_value(&config).unwrap();
    json["backup"]["sealed"] = serde_json::json!({"items": []});
    std::fs::write(&config_path, serde_json::to_vec(&json).unwrap()).unwrap();
    let output = check();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("backup.sealed")
    );

    json["backup"].as_object_mut().unwrap().remove("sealed");
    json["sealed"]["items"][0]["archiv"] = serde_json::json!("typo");
    std::fs::write(&config_path, serde_json::to_vec(&json).unwrap()).unwrap();
    let output = check();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("sealed.items.0.archiv"), "{stderr}");

    json["sealed"]["items"][0]
        .as_object_mut()
        .unwrap()
        .remove("archiv");
    std::fs::set_permissions(&sensitive, std::fs::Permissions::from_mode(0o700)).unwrap();
    json["sealed"]["staging_dir"] = serde_json::json!(sensitive.display().to_string());
    std::fs::write(&config_path, serde_json::to_vec(&json).unwrap()).unwrap();
    let output = check();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("staging directory and sealed sources must not overlap")
    );
}

#[test]
fn config_check_rejects_bad_regular_sources_and_log_levels() {
    use heelonbackup::config::Config;

    let root = tempfile::tempdir().unwrap();
    let config_path = root.path().join("config.json");
    let mut config = Config::default();
    config.storage.base_dir = "dev_test".into();
    config.backup.sources = vec!["relative-source".into()];
    config.save(&config_path).unwrap();
    let check = || {
        Command::new(env!("CARGO_BIN_EXE_heelonbackup"))
            .env("HEELONBACKUP_ENV", "dev")
            .args(["--config", config_path.to_str().unwrap(), "config", "check"])
            .output()
            .unwrap()
    };
    let output = check();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("path must be absolute")
    );

    config.backup.sources = vec![root.path().display().to_string()];
    config.log_level = "verbose".into();
    config.save(&config_path).unwrap();
    let output = check();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("log_level must be")
    );
}

#[test]
fn unsealed_ssh_keys_are_reported_by_config_check_and_dry_run() {
    use heelonbackup::config::{Config, SealSecret, SealedConfig, SealedItem};

    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    std::fs::write(home.join(".ssh/id_test"), b"synthetic").unwrap();
    std::fs::write(home.join("notes.txt"), b"synthetic").unwrap();
    let config_path = root.path().join("config.json");
    let mut config = Config::default();
    config.backup.sources = vec![home.to_string_lossy().into_owned()];
    config.storage.base_dir = "dev_test".into();

    let run = |config: &Config, args: &[&str]| {
        config.save(&config_path).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_heelonbackup"))
            .env("HEELONBACKUP_ENV", "dev")
            .env("HEELONBACKUP_DEV_ROOT", root.path())
            .args(["--config", config_path.to_str().unwrap()])
            .args(args)
            .output()
            .unwrap();
        // a warning only: the exit code does not change
        assert_eq!(output.status.code(), Some(0));
        String::from_utf8(output.stdout).unwrap()
    };
    for args in [&["config", "check"][..], &["backup", "--dry-run"]] {
        let stdout = run(&config, args);
        assert!(stdout.contains("UNENCRYPTED"), "{args:?}: {stdout}");
        assert!(stdout.contains("home/.ssh"), "{args:?}: {stdout}");
    }

    config.sealed = Some(SealedConfig {
        staging_dir: root.path().join("sealed").to_string_lossy().into_owned(),
        secret: SealSecret::default(),
        items: vec![SealedItem {
            path: home.join(".ssh").to_string_lossy().into_owned(),
            archive: "ssh.tar.gz.age".into(),
        }],
    });
    for args in [&["config", "check"][..], &["backup", "--dry-run"]] {
        let stdout = run(&config, args);
        assert!(!stdout.contains("UNENCRYPTED"), "{args:?}: {stdout}");
    }
}
