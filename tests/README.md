# NAS integration test

Run this real backup and restore test after every code change.

The test uses the development configuration and the files in `backup_files/`.
It removes sealed sources and stored passwords from a temporary configuration.
The password is requested interactively unless `smb.keyring` is enabled. In
non-interactive runs, `HEELONBACKUP_SMB_PASSWORD` takes precedence. The test
requires `jq`, `smbclient`, and access to the NAS.

Run the complete workflow with one command:

```bash
just nas-test-full
```

To test a prebuilt executable instead, place it at
`tests/restore_folder/heelonbackup-release` and run:

```bash
just nas-test-release
```

Both commands preview, back up, verify, preview the restore, restore and compare
the files. They report the failing stage or `NAS test PASSED` at the end.
They never silently fall back to another executable.

The individual steps are also available:

```bash
just nas-test-preview
just nas-test-backup
just nas-test-restore YYYYMMDD_HHMMSS
```

Replace `YYYYMMDD_HHMMSS` with the backup name printed by the second command.
The last command checks the backup's hashes on the NAS, previews the restoration,
restores into `restore_folder/<backup>/`, and compares the files. It refuses to
reuse an existing destination. The restored files are ignored by Git.

The backup is a real transfer to the configured `dev_*` folder and remains on
the NAS. The test never removes it. To use a different development configuration,
set `HEELONBACKUP_NAS_TEST_CONFIG` to its path before running the recipes.
To test a prebuilt executable instead of compiling the project, set
`HEELONBACKUP_NAS_TEST_BINARY` to its absolute path.
