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
