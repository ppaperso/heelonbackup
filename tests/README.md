# NAS integration test

Run this real backup and restore test after every code change.

The test uses the development configuration and the files in `backup_files/`.
It removes sealed sources and stored passwords from a temporary configuration.
The password is requested interactively unless `smb.keyring` is enabled. In
non-interactive runs, `HEELONBACKUP_SMB_PASSWORD` takes precedence. The test
requires `jq`, `smbclient`, and access to the NAS.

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
