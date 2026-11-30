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
    assert!(stdout.contains("Skipped:         2"));
    assert!(stdout.contains("cannot resolve configured source"));
    assert!(stdout.contains("symbolic link (not followed)"));
    assert!(stdout.contains("Dry run completed with skipped entries"));
    assert!(!stdout.contains("Dry run OK"));
}
