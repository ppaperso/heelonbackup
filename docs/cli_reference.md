# CLI Reference

This document provides a complete reference for all HeelonBackup command-line
options and arguments.

## Table of Contents

1. [Global Options](#global-options)
2. [backup](#backup)
3. [status](#status)
4. [list](#list)
5. [ping](#ping)
6. [verify](#verify)
7. [restore](#restore)
8. [config](#config)
9. [completions](#completions)
10. [Interactive Mode (no subcommand)](#interactive-mode-no-subcommand)
11. [seal](#seal)
12. [history](#history)

## Global Options

These options are available for all commands:

<!-- markdownlint-disable MD013 -->

| Option | Short | Type | Description | Default |
| --- | --- | --- | --- | --- |
| `--verbose` | `-v` | flag | Show debug messages | false |
| `--config` | `-c` | PATH | Configuration file path | `~/.config/heelonbackup/config.json` |
| `--help` | `-h` | flag | Show help message | N/A |
| `--version` | `-V` | flag | Show version | N/A |

<!-- markdownlint-enable MD013 -->

### Global Options Examples

```bash
# Use a custom configuration file
heelonbackup --config /path/to/config.json backup

# Enable verbose logging
heelonbackup -v status

# Show version
heelonbackup --version
```

---

## backup

Backup the configured sources, or the given files/folders, to the NAS.

### backup Usage

```bash
heelonbackup backup [OPTIONS] [PATHS]...
```

### backup Arguments

<!-- markdownlint-disable MD013 -->

| Argument | Type | Description |
| --- | --- | --- |
| `PATHS` | PATH | Files or folders to back up instead of the configured sources (repeatable). If omitted, uses `backup.sources` from the configuration. |

<!-- markdownlint-enable MD013 -->

### backup Options

<!-- markdownlint-disable MD013 -->

| Option | Short | Type | Description | Default |
| --- | --- | --- | --- | --- |
| `--dry-run` | `-n` | flag | Scan without connecting to the NAS or transferring files | false |
| `--list` | `-l` | flag | With `--dry-run`: print every file that would be backed up | false |
| `--exclude` | `-e` | PATTERN | Extra exclude pattern (glob), **appended** to `backup.excludes` (repeatable) | N/A |
| `--workers` | `-w` | NUMBER | Parallel SMB sessions for this backup; overrides `backup.workers` (1-16) | CPU count (clamped 1-4) |
| `--max-file-size` | | SIZE | Maximum file size in bytes for this backup; overrides `backup.max_file_size` | 0 (unlimited) |
| `--sealed-only` | | flag | Back up only configured sealed archives; conflicts with positional paths; partial backup without retention | false |
| `--incremental` | | flag | Reuse the unchanged files of the previous backup (only new and changed files are transferred); overrides `backup.incremental`; conflicts with `--full` | false |
| `--full` | | flag | Transfer every file, even unchanged ones; overrides `backup.incremental` | false |

<!-- markdownlint-enable MD013 -->

Symbolic links are not followed: each one is recorded in the manifest with its
target, and `restore` recreates it. Missing configured sources and skipped files
are reported as warnings (exit 2), including in a dry run. Intentional exclusion
patterns are not counted as skipped. Retention never runs after an incomplete
backup and counts only clean full backups toward its limit; the report then
says why, and how many backups (and how much space) the NAS holds. The report
groups skipped entries by reason, and failed files by reason and common folder.

With `backup.incremental` (or `--incremental`), a backup of the configured
sources reuses the unchanged files of the previous usable backup: files with the
same size and mtime are reused without hashing, others are hashed to detect
metadata-only changes, and only new and changed files are transferred (plus
files that are missing or truncated on the NAS). Reused
files stay in the backup that holds their bytes (`origin` in the manifest);
`restore` and `verify` resolve them through the chain, and retention never
deletes the base of a kept backup — a chain is reclaimed once a newer full
backup (`--full`) pushes it out of the keep window. Backups of specific paths
are always full. A dry run cannot compute the delta (it needs the NAS) and
shows the full scan.

The dry run also runs a readability preflight: files that cannot be opened
(root-owned files such as VM disk images) are listed and a
`fix-permissions.sh` script (sudo `setfacl` lines) is written next to the
local history so the next backup can read them.

### backup Examples

```bash
# Backup configured sources
heelonbackup backup

# Backup specific directories
heelonbackup backup /home/user/Documents /home/user/Pictures

# Backup with temporary exclusions
heelonbackup backup --exclude "*.tmp" --exclude "*.log"

# Dry run to see what would be backed up
heelonbackup backup --dry-run

# Backup with 8 parallel workers
heelonbackup backup --workers 8

# Backup with maximum file size of 1GB
heelonbackup backup --max-file-size 1073741824

# Incremental backup: only new and changed files are transferred
heelonbackup backup --incremental

# Force a full backup even when incremental is configured
heelonbackup backup --full

# Dry run with readability preflight (writes fix-permissions.sh if needed)
heelonbackup backup --dry-run
```

---

## seal

Prepare authenticated encrypted archives of `sealed.items` locally. No NAS
connection or SMB password is needed. Requires the optional `sealed`
configuration.

```bash
heelonbackup seal [OPTIONS]
heelonbackup seal --dry-run
```

<!-- markdownlint-disable MD013 -->

| Option | Short | Description |
| --- | --- | --- |
| `--dry-run` | `-n` | Validate and display the plan without reading the keyring or writing archives |
| `--set-passphrase` | | Store/replace the recovery passphrase in the keyring using two masked prompts; conflicts with `--dry-run` |

<!-- markdownlint-enable MD013 -->

`--set-passphrase` requires an interactive terminal. Preserve an offline copy of
the original passphrase before replacement: old archives are not re-encrypted.
Keyring failures/timeouts are reported without revealing subprocess output.
`HEELONBACKUP_SEAL_PASSPHRASE` remains an override even after updating the
keyring. Source configuration is available via `config edit` in the CLI or
guided console dialogs.

```bash
heelonbackup backup --sealed-only --dry-run
heelonbackup backup --sealed-only
```

Normal `backup` also seals automatically, for both CLI and console. A dry-run
shows planned archives separately from scan counts. Full backups include all
configured archives automatically; partial backups include them only for paths
overlapping sensitive sources or staging. Sensitive subtrees are never scanned
as plaintext, even when selected explicitly or via a parent source. Errors abort
before NAS access; concurrent sealing/backup operations sharing staging are
refused. See [configuration](configuration.md#sealed-sources) and the
[recovery procedure](user_guide.md#sealing-sensitive-sources).

---

## history

Clear only local backup summaries in the current environment. This command does
not load configuration, contact the NAS, remove backups or delete source files.

```bash
heelonbackup history clear             # preview only
heelonbackup history clear --dry-run   # preview only
heelonbackup history clear --yes       # explicit execution
```

Only regular files named `YYYYMMDD_HHMMSS.json` are eligible. Symlinks, other
filenames, temporary files and directories are preserved; a changed file
inventory is refused and must be previewed again. The history directory itself
must not be a symlink. Errors are reported; a filesystem error during deletion
can leave a partial cleanup. Development history is `.heelonbackup/history`;
production history is `~/.local/share/heelonbackup/history` (subject to XDG
data-directory settings).

---

## status

Show the result of the last backups made from this computer.

### status Usage

```bash
heelonbackup status [OPTIONS]
```

### status Options

| Option | Short | Type | Description | Default |
| --- | --- | --- | --- | --- |
| `--all` | `-a` | flag | Show every recorded backup | false |
| `--detailed` | `-d` | flag | Show failed and skipped files | false |

### status Examples

```bash
# Show status of last backup
heelonbackup status

# Show status of all backups
heelonbackup status --all

# Show detailed status with failed/skipped files
heelonbackup status --detailed

# Show all backups with details
heelonbackup status --all --detailed
```

### status Output Format

Times are displayed in the system's local time zone. New manifests store UTC
timestamps and older manifests with offsets remain readable.

The status command outputs information in the following format:

```text
STATUS_ICON BackupName
   Started:   YYYY-MM-DD HH:MM:SS
   Finished:  YYYY-MM-DD HH:MM:SS (Duration)
   Files:     TotalFiles (NewFiles updated, FailedFiles failed)
   Size:      TotalSize
   Rate:      TransferRate
   Status:    status_label
   Sources:   source1, source2, ...
```

**Status Icons:**

- ✅ - Completed
- ⚠️ - Completed with errors
- ❌ - Failed
- ⏳ - In progress (or interrupted)

---

## list

List the backups stored on the NAS.

### list Usage

```bash
heelonbackup list
```

### list Options

This command has no specific options beyond the global ones.

### list Examples

```bash
# List all backups on the NAS
heelonbackup list

# With verbose output
heelonbackup -v list
```

### list Output Format

The list command outputs information in the following format:

```text
BackupName  STATUS_ICON StatusLabel  Size  Files  Timestamp
```

Example:

<!-- markdownlint-disable MD013 -->

```text
heelonbackup/20261007_143022  ✅ completed     45.67 GB  12487 files  2026-10-07 14:30:22
heelonbackup/20261006_180000  ✅ completed     45.23 GB  12345 files  2026-10-06 18:00:00
heelonbackup/20261005_101530  ⚠️  completed w/errors  45.10 GB  12200 files  2026-10-05 10:15:30
```

<!-- markdownlint-enable MD013 -->

---

## ping

Check that the NAS answers on its SMB port. It only opens a TCP connection (port
445, or the port given in `smb.url`) with a 3-second timeout: no SMB session,
**no password needed**. The interactive console uses the same check for its NAS
panel.

### ping Usage

```bash
heelonbackup ping
```

### ping Options

This command has no specific options beyond the global ones.

### Output and exit codes

```text
🟢 NAS online: 192.168.1.100:445 (3 ms)                      # exit code 0
🔴 NAS offline: 192.168.1.100:445 (no answer within 3s)      # exit code 1
```

An invalid configuration exits with code 1 and the configuration error.

---

## verify

Check that a backup is complete on the NAS.

### verify Usage

```bash
heelonbackup verify [OPTIONS] [BACKUP]
```

### verify Arguments

<!-- markdownlint-disable MD013 -->

| Argument | Type | Description |
| --- | --- | --- |
| `BACKUP` | STRING | Backup name (YYYYMMDD_HHMMSS). If not provided, verifies the latest backup. |

<!-- markdownlint-enable MD013 -->

### verify Options

<!-- markdownlint-disable MD013 -->

| Option | Short | Type | Description | Default |
| --- | --- | --- | --- | --- |
| `--deep` | | flag | Download every file and check its SHA-256 checksum (slow) | false |

<!-- markdownlint-enable MD013 -->

### verify Examples

```bash
# Verify the latest backup
heelonbackup verify

# Verify a specific backup
heelonbackup verify 20261007_143022

# Deep verification (thorough but slow)
heelonbackup verify --deep

# Deep verification of a specific backup
heelonbackup verify 20261007_143022 --deep
```

### What Verification Does

**Standard verification:**

- Checks that the manifest file exists and is readable
- Verifies that all files listed in the manifest exist on the NAS
- Checks file sizes match the manifest

**Deep verification:**

- Downloads every file from the NAS
- Computes SHA-256 checksum of each downloaded file
- Compares checksums with those in the manifest
- Optionally deletes downloaded files after verification

Both modes return a warning if the backup recorded skipped files or sources:
they cannot verify anything that was never saved, including for older backups.

---

## restore

Restore files from a backup stored on the NAS.

### restore Usage

```bash
heelonbackup restore [OPTIONS] [BACKUP]
```

### restore Arguments

<!-- markdownlint-disable MD013 -->

| Argument | Type | Required | Description |
| --- | --- | --- | --- |
| `BACKUP` | STRING | No | Backup name (YYYYMMDD_HHMMSS). Default: the latest usable backup |

<!-- markdownlint-enable MD013 -->

### restore Options

<!-- markdownlint-disable MD013 -->

| Option | Short | Type | Description | Default |
| --- | --- | --- | --- | --- |
| `--target` | `-t` | DIR | Restore under this folder instead of the original locations | original locations |
| `--path` | `-p` | PATH | Only restore this file/folder (original absolute path; repeatable) | everything in the backup |
| `--dry-run` | `-n` | flag | Check everything (NAS content, conflicts, free space, permissions) and print the plan without writing anything | false |
| `--overwrite` | | flag | Replace existing files that differ from the backup (otherwise they are kept as conflicts) | false |
| `--list` | `-l` | flag | Print the action planned for every file | false |

<!-- markdownlint-enable MD013 -->

### Semantics

- There is **no `--execute` flag**: without `--dry-run` the restore is
  **executed** (files are written). `--dry-run` only prints the plan and a
  verdict (exit 0 = would succeed, 2 = partial, 1 = would fail) and writes
  nothing.
- Without `--target`, files are restored to their **original absolute
  locations** — use `--target` for tests.
- The interactive console (`heelonbackup` without subcommand) always runs a dry
  run first and requires an explicit confirmation before any write.

### restore Examples

```bash
# Dry run: plan of restoring backup 20261007_143022 under /home/user/restored
heelonbackup restore 20261007_143022 --target /home/user/restored --dry-run

# Real restore under a target folder
heelonbackup restore 20261007_143022 --target /home/user/restored

# Select original paths (repeatable), overwrite differing files and list actions
heelonbackup restore 20261007_143022 --target /home/user/restored \
  --path /home/user/Documents --path /home/user/Pictures \
  --overwrite --list

# Dry run of the latest usable backup, restored to the original locations
heelonbackup restore --dry-run
```

### Restore Behavior

- SHA-256 checksums of downloaded files are verified before they are moved into
  place
- Original permissions and modification times are restored (setuid/setgid bits
  are never restored)
- Each file is restored atomically (temporary `.part` file, then rename)
- Existing differing files are kept unless `--overwrite` is given
- Symbolic links are recreated with their original target, after the files and
  atomically; an existing directory is never replaced by a link. Backups made
  before links were recorded contain none

---

## config

Manage the configuration (without action: create it if missing, otherwise show
it).

### config Usage

```bash
heelonbackup config [OPTIONS] [ACTION]
```

### Actions

<!-- markdownlint-disable MD013 -->

| Action | Description |
| --- | --- |
| `init` | Create default configuration if it doesn't exist (`--force` to replace an existing one) |
| `edit` | Edit the configuration file with default editor |
| `path` | Print the path of the configuration file |
| `check` | Validate JSON, recognized fields, values, excludes, ordinary and sealed sources, and the sealing staging directory. Display each sealed source and archive, and warn about well-known secrets that would be stored unencrypted. Exit 0 when valid, 1 on error; no NAS, keyring or file-content check |
| `show` | Show the current configuration |
| `sources` | List the configured sources — `✓` found on disk (with the resolved path), `✗` missing (skipped by the backup) — then the exclude patterns. Exit 0 when every source exists, 2 otherwise. No network access |

<!-- markdownlint-enable MD013 -->

### config Options

This command accepts the global options and has no specific options.

### config Examples

```bash
# Create default configuration
heelonbackup config init

# Edit configuration
heelonbackup config edit

# Validate configuration
heelonbackup config check

# Show current configuration
heelonbackup config show

# List the sources and exclude patterns
heelonbackup config sources

# Create configuration at a specific path
heelonbackup --config /path/to/config.json config init
```

---

## completions

Generate shell completions for HeelonBackup.

### completions Usage

```bash
heelonbackup completions SHELL
```

### completions Arguments

| Argument | Type | Required | Description |
| --- | --- | --- | --- |
| `SHELL` | STRING | Yes | Shell type: bash, zsh, fish, powershell, elvish |

### completions Examples

```bash
# Generate bash completions
heelonbackup completions bash > ~/.local/share/bash-completion/completions/heelonbackup

# Generate zsh completions
heelonbackup completions zsh > ~/.local/share/zsh/site-functions/_heelonbackup

# Generate fish completions
heelonbackup completions fish > ~/.config/fish/completions/heelonbackup.fish

# Generate PowerShell completions
heelonbackup completions powershell > heelonbackup.ps1
```

### Installing Completions

**Bash:**

```bash
heelonbackup completions bash > ~/.local/share/bash-completion/completions/heelonbackup
source ~/.local/share/bash-completion/completions/heelonbackup
```

**Zsh:**

```bash
heelonbackup completions zsh > ~/.local/share/zsh/site-functions/_heelonbackup
compinit
```

**Fish:**

```bash
heelonbackup completions fish > ~/.config/fish/completions/heelonbackup.fish
```

---

## Exit Codes

HeelonBackup uses the following exit codes:

| Code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | General error |
| 2 | Completed with warnings |
| 130 | Interrupted by user (Ctrl+C) |
| 141 | Broken pipe (e.g., `head` command) |

---

## Environment Variables

<!-- markdownlint-disable MD013 -->

| Variable | Description | Example |
| --- | --- | --- |
| `HEELONBACKUP_SMB_PASSWORD` | SMB password for non-interactive runs only (takes precedence over the keyring) | `export HEELONBACKUP_SMB_PASSWORD="your_password"` |
| `RUST_LOG` | Log level | `export RUST_LOG=heelonbackup=debug` |

<!-- markdownlint-enable MD013 -->

---

## Configuration File

For configuration file options, see [Configuration Reference](configuration.md).

## Interactive Mode (no subcommand)

Running `heelonbackup` with **no subcommand** opens the interactive console
instead of printing this help: a full-screen dashboard (bilingual EN/FR) with
the version, environment, live date/time, NAS state (same check as `ping`), last
backup, and a terminal pane that streams the output and progress of the running
operation. It offers guided flows for backup, seal (`e`: local preview then
explicit confirmation), status, backups on the NAS (`list`), verify, restore and
configuration, using the same engine as the commands documented above. It needs
a terminal (exit code 1 otherwise); quitting returns exit code 0, and `Ctrl-C`
during an operation interrupts it without closing the dashboard. All subcommands
remain unchanged and fully supported; see the user guides for the « Interactive
Mode » section.

The Configuration menu offers guided editing of common NAS, backup and storage
settings without an external editor. Changes are validated and require explicit
confirmation; the active DEV/PROD mode and configuration path are shown before
saving. The external editor remains available for advanced settings.
