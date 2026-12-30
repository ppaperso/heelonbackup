# HeelonBackup User Guide

> **Note**: This is the English version of the user guide. For the French
> version, see [user_guide_fr.md](user_guide_fr.md).

## Table of Contents

1. [Introduction](#-introduction)
2. [Installation](#-installation)
3. [Configuration](#️-configuration)
4. [Basic Usage](#-basic-usage)
5. [Interactive Mode](#️-interactive-mode)
6. [Advanced Features](#-advanced-features)
7. [Troubleshooting](#-troubleshooting)
8. [Security Considerations](#️-security-considerations)

## 📖 Introduction

HeelonBackup is a command-line backup tool designed for Linux users who want to
reliably back up their data to a Synology NAS (or any SMB-compatible storage)
via the SMB protocol.

### Key Features

- **Reliable**: SHA-256 checksums ensure data integrity
- **Fast**: Parallel transfers using multiple smbclient sessions
- **Flexible**: Customizable source directories and exclusion patterns
- **Transparent**: Clear status reporting and progress tracking
- **Restore-capable**: Can restore individual files or entire backups

### Use Cases

- Personal laptop backup to Synology NAS
- Home server backup
- Important documents backup
- Media files backup (photos, videos, music)
- Configuration files backup

## 🚀 Installation

### Prerequisites

Before installing HeelonBackup, ensure you have the following:

1. **Linux System**: Fedora 44+ or any recent distribution with glibc 2.34+
2. **Rust Compiler**: Latest stable version (Rust 2024 edition)
3. **SMB Client**: `smbclient` must be installed

### Install Prerequisites

#### On Fedora/RHEL/CentOS

```bash
sudo dnf install samba-client rust cargo git
```

#### On Debian/Ubuntu

```bash
sudo apt-get install smbclient rust cargo git
```

#### On Arch Linux

```bash
sudo pacman -S smbclient rust git
```

### Install HeelonBackup

#### Method 1: From Source (Recommended)

```bash
# Clone the repository
git clone https://github.com/ppaperso/heelonbackup.git
cd heelonbackup

# Build, install into ~/.cargo/bin and check the active version
just install          # or: bash scripts/install.sh
```

To update, run `git pull` then `just install` again. `just build-release` alone
does not update the installed command. The script reports any older copy that
comes first in your PATH (for example in `/usr/local/bin/`).

#### Method 2: Using Cargo

```bash
cargo install --git https://github.com/ppaperso/heelonbackup.git
```

#### Method 3: Manual Download

1. Download the latest release binary from GitHub
2. Make it executable: `chmod +x heelonbackup`
3. Place it in your PATH (e.g., `/usr/local/bin/`)

### Verify Installation

```bash
heelonbackup --help
```

This should display the help message with all available commands.

## ⚙️ Configuration

### Quick Configuration

The easiest way to get started is to let HeelonBackup create a default
configuration:

```bash
heelonbackup config init
```

This creates a configuration file at `~/.config/heelonbackup/config.json`.

### Configuration File Location

By default, HeelonBackup looks for its configuration file at:

```text
~/.config/heelonbackup/config.json
```

You can specify a different configuration file using the `--config` or `-c`
option:

```bash
heelonbackup --config /path/to/custom/config.json backup
```

### Configuration Options

Here's a detailed explanation of all configuration options:

#### SMB Configuration (`smb`)

<!-- markdownlint-disable MD013 -->

| Option | Type | Required | Default | Description |
| --- | --- | --- | --- | --- |
| `url` | string | Yes | - | SMB share URL (e.g., `smb://192.168.1.100/backup`) |
| `username` | string | Yes | - | Username for SMB authentication |
| `keyring` | boolean | No | false | Opt in to the session keyring for SMB |
| `workgroup` | string | No | null | Workgroup or domain name |
| `timeout` | integer | No | 30 | Connection timeout in seconds |
| `encrypt` | boolean | No | true | Require SMB3 encryption |

<!-- markdownlint-enable MD013 -->

**Example:**

```json
"smb": {
  "url": "smb://192.168.1.100/backup",
  "username": "backup_user",
  "workgroup": "WORKGROUP",
  "timeout": 60,
  "encrypt": true
}
```

#### Backup Configuration (`backup`)

<!-- markdownlint-disable MD013 -->

| Option | Type | Required | Default | Description |
| --- | --- | --- | --- | --- |
| `sources` | array | No | ["/home"] | Directories to back up |
| `excludes` | array | No | [] | Patterns to exclude (glob syntax) |
| `max_file_size` | integer | No | 0 | Maximum file size in bytes (0 = unlimited) |
| `workers` | integer | No | CPU count | Number of parallel workers |

<!-- markdownlint-enable MD013 -->

**Example:**

```json
"backup": {
  "sources": ["/home/user/Documents", "/home/user/Pictures"],
  "excludes": ["*.cache*", "*.thumbnails*", ".Trash*"],
  "max_file_size": 1073741824,
  "workers": 4
}
```

#### Storage Configuration (`storage`)

<!-- markdownlint-disable MD013 -->

| Option | Type | Required | Default | Description |
| --- | --- | --- | --- | --- |
| `base_dir` | string | No | "heelonbackup" | Base directory on the NAS for backups |
| `retention` | integer | No | 5 | Number of backups to keep |

<!-- markdownlint-enable MD013 -->

**Example:**

```json
"storage": {
  "base_dir": "my_backups",
  "retention": 10
}
```

#### General Options

<!-- markdownlint-disable MD013 -->

| Option | Type | Required | Default | Description |
| --- | --- | --- | --- | --- |
| `log_level` | string | No | "warn" | Log level for diagnostics (error, warn, info, debug, trace) |
| `language` | string | No | "en" | Language of the interactive console: "en" or "fr" (set from the « Langue / Language » menu entry) |

<!-- markdownlint-enable MD013 -->

### Environment Variables

HeelonBackup supports the following environment variables:

#### `HEELONBACKUP_SMB_PASSWORD`

With `"keyring": true` in `smb`, the session keyring is checked first in
interactive mode; see [Authentication](configuration.md#authentication).
Otherwise, or when no entry exists, the SMB password is asked with a **masked
prompt** when the NAS connection starts (the interactive console asks it once
per session, in memory only) — it is never read from the environment, never
stored in the shell history, and never displayed:

```bash
heelonbackup backup   # asks "SMB password for user@nas: " (hidden input)
```

For **non-interactive runs only** (scripts, cron, `sudo` without a tty), provide
the password via the environment variable:

```bash
# Non-interactive run (script/cron) with the password from the environment
HEELONBACKUP_SMB_PASSWORD="your_secure_password" heelonbackup backup
```

This is the **recommended** way to provide the password, as it's more secure
than storing it in a configuration file.

#### `RUST_LOG`

Controls the verbosity of log output:

```bash
# Debug level logging
export RUST_LOG=heelonbackup=debug

# Info level (default)
export RUST_LOG=heelonbackup=info

# Warning level only
export RUST_LOG=heelonbackup=warn
```

### Complete Configuration Example

```json
{
  "smb": {
    "url": "smb://192.168.1.100/backup",
    "username": "backup_user",
    "workgroup": "WORKGROUP",
    "timeout": 60,
    "encrypt": true
  },
  "backup": {
    "sources": ["/home/user/Documents", "/home/user/Pictures", "/home/user/Projects"],
    "excludes": [
      "*.cache*",
      "*.thumbnails*",
      ".Trash*",
      ".local/share/Trash*",
      "node_modules",
      ".git",
      "target",
      ".vscode",
      ".idea"
    ],
    "max_file_size": 1073741824,
    "workers": 4
  },
  "storage": {
    "base_dir": "heelonbackup",
    "retention": 5
  }
}
```

### Configuration Validation

To check if your configuration is valid:

```bash
heelonbackup config check
```

This checks JSON structure, unrecognized fields, configuration values, exclude
patterns, ordinary and sealed source paths, and the sealing staging directory.
It lists each sealed source and its archive, or indicates that none is
configured. It does not connect to the NAS, access the keyring or verify file
contents; success does not guarantee a backup or restoration will succeed.
An unknown field makes this check fail, even though other commands currently
ignore unknown fields.

To see the configured sources (✓ found on disk, ✗ missing) and the exclude
patterns:

```bash
heelonbackup config sources
```

## 🎯 Basic Usage

### Making Your First Backup

Once you have configured HeelonBackup, making a backup is simple:

```bash
heelonbackup backup
```

This will:

1. Scan all files in your configured source directories
2. Exclude files matching your exclusion patterns
3. Transfer files to your NAS via SMB
4. Check presence and size of transferred files when verification is enabled
5. Create a manifest with all backup metadata

Skipped files and missing configured sources produce a warning, even during a
dry run. Review the details before proceeding. Exclusions are intentional and
are not counted as skipped. Retention is not applied after an incomplete backup;
only clean full backups count toward the retention limit. A deep verification
checks the hashes of saved files but cannot check files that were never saved.

The final report groups skipped entries by reason and failed files by reason and
folder (for example `131 × verification failed: missing on the NAS — in
/home/user/.local/share/uv/…`), so the folder to exclude stands out. When
retention is not applied, the report says why and how many backups, of what
total size, the NAS now holds. Symbolic links are recorded, not skipped.

### Sealing Sensitive Sources

SMB3 encrypts transport, not files stored on the NAS. Configure
[sealed sources](configuration.md#sealed-sources) to protect SSH keys at rest.
Remove `~/.ssh` from ordinary sources; a parent source can remain, because
sealed paths are automatically excluded from plaintext scans. No executable
`age` is needed for sealing: its encryption library is integrated.

For a database, close the application and seal a directory containing the
database and any journal or WAL files, or use a consistent database export.
Add other sensitive directories, such as recovery codes, as separate sealed
sources. Only explicitly configured paths are protected; an entire home
directory is not automatically encrypted.

`config check` and `backup` (dry run included) warn when well-known secrets
would be stored unencrypted: `.ssh`, `.gnupg`, `.aws`, `.azure`, `.kube`,
`.docker/config.json`, `.config/gcloud`, `.config/gh`, `.local/share/keyrings`,
`.password-store`, `.netrc` and `.git-credentials`. Seal or exclude them. The
warning neither blocks the backup nor changes its exit code, and it cannot know
your other secrets (`.env` files, exports, recovery codes).

**Everything can be done from the console**, without preparation commands:

1. **Seal sensitive sources (`e`) → Add/update a sealed source**: select
   `~/.ssh`, `ssh.tar.gz.age` and the suggested staging directory. A plan is
   shown before confirmation of the configuration save; other sources are
   preserved. Repeat to add other sensitive items.
2. **`e` → Store/replace recovery passphrase in keyring**: confirm the warning,
   then enter the masked passphrase twice. It is never saved in JSON. The
   session keyring must be unlocked. Keep an offline copy: replacing the secret
   does not re-encrypt old archives, which still need their old passphrase. A
   configured `HEELONBACKUP_SEAL_PASSPHRASE` environment override remains higher
   priority.
3. **`e` → Back up sealed archives only**: mandatory dry-run, explicit
   confirmation that NAS deletion has finished, then masked SMB authentication.
   Archives are refreshed automatically before transfer. This is a partial
   backup and never triggers full-backup retention. The same choice is available
   under **Start a backup**.

To forget summaries of backups already deleted from the NAS: **Status / history
(`s`) → Clear local history** lists the files and asks for confirmation (No by
default). Only summaries from the current environment are removed;
configuration, source files, symlinks, directories and NAS backups are
preserved. The dashboard reloads history after the operation. No NAS connection
is required.

Store a **strong, unique recovery passphrase** in the session keyring once.
`secret-tool store` accepts it on stdin; this Bash example reads it without echo
or putting it in process arguments:

```bash
read -r -s -p 'Seal passphrase: ' seal_passphrase; printf '\n'
printf '%s' "$seal_passphrase" | \
  secret-tool store --label="heelonbackup seal" heelonbackup seal
unset seal_passphrase
heelonbackup seal --dry-run
heelonbackup seal
```

Keep the passphrase separately in an offline password manager/recovery kit. Do
not verify it by printing `secret-tool lookup` output. Cron may lack an unlocked
keyring or session bus; unlock the keyring through your desktop session, or use
a trusted provider for `HEELONBACKUP_SEAL_PASSPHRASE`. `secret-tool` has no
`unlock` subcommand. Lookup failure or timeout blocks backup, never falls back
to plaintext.

Each real backup refreshes all encrypted archives automatically. Staging is
created with mode 0700, archives with 0600; full backups include them
automatically without adding staging as a source. Dry-runs do not read the
keyring or write archives, and cannot estimate the new archive sizes. Partial
runs include archives only when their selected paths overlap sensitive sources
or staging.

To recover, restore the encrypted file normally, then install `age` (or
compatible `rage`) on the recovery machine. In a **new private recovery
directory**, decrypt completely before extracting; do not pipe unauthenticated
partial output into tar:

```bash
heelonbackup restore BACKUP --target /tmp/restore \
  --path /home/user/.local/share/heelonbackup/sealed/ssh.tar.gz.age
umask 077
mkdir /tmp/ssh-recovery
# age asks for the independently saved passphrase
age -d -o /tmp/ssh-recovery/ssh.tar.gz \
  /tmp/restore/home/user/.local/share/heelonbackup/sealed/ssh.tar.gz.age &&
  tar xzf /tmp/ssh-recovery/ssh.tar.gz -C /tmp/ssh-recovery
```

Inspect the recovered `.ssh` before copying it home; remove the plaintext
recovery archive when finished. **Old NAS backups containing plaintext keys are
not changed.** Remove those copies (including snapshots/recycle bins) and rotate
exposed private keys if the NAS or its accounts may have been compromised.

### Finding Old Private Keys on a Mounted Share

```bash
just scan-cles-nas /mnt/nas
# Read all file sizes (slower):
MAX_BYTES=0 just scan-cles-nas /mnt/nas
# Keep the progress bar out of the saved report:
just scan-cles-nas /mnt/nas > key-report.txt
```

The script requires Python 3.15.0 minimum, with `python3.15` available on PATH,
and no additional packages. Scanner tests run explicitly on Python 3.15. It is
read-only and never prints file contents. It inventories one filesystem without
following symlinks, then reads files in chunks, including binary files. On a
terminal, stderr shows byte progress, file and detection counts, elapsed time
and estimated time remaining. Inventory uses an indeterminate indicator because
the total is not yet known. Redirected output contains no animated progress.

The path must be a local directory on an **already mounted** share, not an
`smb://` URL. Skipped links and nested mounts are displayed: scan each actual
target separately. An inventory with no files returns **2** and reports an
incomplete search, even when the local directory exists.

`NOM_SUSPECT` identifies a suspicious name, not evidence of a leak. `CLE_PRIVEE`
identifies a private-key marker (OpenSSH, PEM, PuTTY), not necessarily a key
owned by your account. Paths are JSON-escaped to handle spaces/newlines safely
without injecting terminal commands.

Exit codes: **0** no markers in examined files, **1** markers found, **2**
incomplete search/error, **130** interrupted. The default size limit is 10 MiB,
inclusive; larger files make the search incomplete. `MAX_BYTES=0` removes this
limit. Errors are reported explicitly. Archives are not decompressed and
encrypted files are not decrypted; check recycle bins, snapshots and other
shares separately. Even a result with no markers cannot guarantee that no copies
remain.

### Monitoring Progress

During the backup, you'll see:

- A progress bar showing transfer progress
- File count and size information
- Estimated time remaining (ETA)
- Transfer speed

Example output:

```text
Scanning /home/user... ✓
Found 12,487 files to back up (45.67 GB)
Transferring files... [==========>          ] 1248/12487 4.56 GB/s ETA 2m 30s
```

### Checking Backup Status

To see the status of your last backup:

```bash
heelonbackup status
```

This displays:

- Backup name (timestamp)
- Start and finish times
- Number of files backed up
- Total size
- Transfer rate
- Status (completed, completed with errors, failed)

Times are displayed in the system's local time zone. New backup manifests store
timestamps in UTC; manifests with older time-zone offsets remain readable.

For more details:

```bash
heelonbackup status --detailed
```

### Viewing All Backups

To see a list of all backups on your NAS:

```bash
heelonbackup list
```

This shows all backups with their status, size, and timestamp.

To only check that the NAS is reachable (no password needed):

```bash
heelonbackup ping   # exit code 0 = online, 1 = offline
```

### Verifying a Backup

To ensure your backup is complete and intact:

```bash
heelonbackup verify
```

For a thorough verification that downloads and checks every file:

```bash
heelonbackup verify --deep
```

**Note**: Deep verification can take a long time and uses significant bandwidth.

### Restoring Files

To restore files from a backup:

```bash
# Dry run: plan only, nothing is written
heelonbackup restore 20261007_143022 --target /home/user/restored --dry-run

# Actual restore under a target folder (without --dry-run, files are written)
heelonbackup restore 20261007_143022 --target /home/user/restored

# Restore only specific original paths (repeatable)
heelonbackup restore 20261007_143022 --target /home/user/restored \
  --path /home/user/Documents --path /home/user/Pictures

# Replace existing files that differ, and list the planned action per file
heelonbackup restore 20261007_143022 --target /home/user/restored --overwrite --list
```

Replace `20261007_143022` with your backup name (timestamp). Without `--target`,
files are restored to their original absolute locations. Symbolic links are
recreated with their original target, even under `--target`: an absolute target
still points to the original location. In the interactive
console (`heelonbackup` without subcommand), a dry run is always shown first and
an explicit confirmation is required before any write.

## 🖥️ Interactive Mode

Running `heelonbackup` **without a subcommand** opens the interactive console, a
full-screen dashboard:

<!-- markdownlint-disable MD013 -->

```text
 HeelonBackup v0.1.0   PROD                                     2026-11-06 14:32:05    EN | FR
╭ NAS ─────────────────────────────────────╮╭ Last backup ───────────────────────────────────╮
│ ● ONLINE  192.168.1.100:445 · 3 ms       ││ Status       Completed                         │
│ Share        //192.168.1.100/backup      ││ Date         2026-11-05 22:00 (16 h ago)       │
│ Folder       laptop/heelonbackup         ││ Size         12.40 GiB · 41238 files           │
│ Sources      (3) ~/Documents, ~/Pictures,││ Duration     18m 02s                           │
│ Retention    7                           ││                                                │
│ Encryption   on                          ││                                                │
╰──────────────────────────────────────────╯╰────────────────────────────────────────────────╯
╭ Actions ──────────────────╮╭ Terminal — ⠹ Running: Start a backup ─────────────────────────╮
│▶ b Start a backup         ││14:30:04   Files:  41238 (12.40 GiB)                           │
│  s Status / history       ││14:30:05 Connected to //192.168.1.100/backup                   │
│  n Backups on the NAS     ││                                                               │
│  v Verify a backup        ││                                                               │
│  r Restore                ││                                                               │
│  c Configuration          ││                                                               │
│  L Langue / Language      ││ Uploading 48% · 5.95 GiB/12.40 GiB · 85 MiB/s · ETA 1m 17s    │
│  q Quit                   ││                                                               │
╰───────────────────────────╯╰───────────────────────────────────────────────────────────────╯
 Ctrl-C interrupt · Tab switch panel
```

<!-- markdownlint-enable MD013 -->

- **Header**: version, environment (`DEV` in red when `HEELONBACKUP_ENV=dev`,
  `PROD` otherwise), live date and time, active language.
- **NAS panel**: `ONLINE` / `OFFLINE` with the response time, checked in the
  background every 15 seconds and after each operation (a TCP connection to the
  SMB port: no password needed, same check as `heelonbackup ping`), plus the
  share, folder, sources, retention and encryption from the configuration.
- **Last backup panel**: status, date and age, size, file count and duration of
  the last backup made from this computer; the last successful one if it
  differs, and a warning when it is more than 7 days old.
- **Terminal pane**: the output of the running operation, with timestamps, and
  its live progress (percentage, sizes, rate, ETA).
- **Actions**: choose with `↑` `↓` + `Enter`, or press the shortcut letter shown
  in front of each entry.
- **Focus**: the arrow keys act on the panel with the thick cyan border. `Tab`
  (or `→` / `←`) moves between Actions and Terminal. In the terminal, `↑` `↓`
  scroll line by line, `PgUp` / `PgDn` by page, `Home` / `End` go to the top /
  bottom, and `Esc` goes back to the menu; the shortcut letters keep working.
  When an operation's output does not fit (e.g. the configuration), the terminal
  takes the focus and shows it from its first line.

Actions:

- **Start a backup**: the configured sources are listed first (✓ found, ✗
  missing, plus the number of exclude patterns), then you choose between them
  (full backup, applies retention) and specific files/folders (partial backup,
  never triggers retention); a **dry run is always proposed first**, and a real
  transfer only starts after an explicit confirmation.
- **Status / history**: summary, detailed view, full history, or confirmed
  cleanup of local summaries only.
- **Backups on the NAS**: every backup stored on the NAS (same output as
  `heelonbackup list`).
- **Verify a backup**: pick a backup on the NAS (or the latest usable one), with
  optional deep SHA-256 verification.
- **Restore**: pick a backup, a target folder (empty = original locations) and
  optional path filters; a dry run is always run first.
- **Seal sensitive sources** (`e`): local archive creation, sealed-only backup
  (mandatory dry-run), adding/updating a source, or masked keyring passphrase
  storage. Writes/transfers require confirmation.
- **Configuration** (`c`): show, sources/exclusions, check and path. “Edit
  common settings in the console” changes the NAS URL, SMB user and workgroup,
  keyring, encryption, sources, exclusions, NAS folder and retention. Each
  change is validated and requires confirmation before saving. The DEV or PROD
  mode and file path are displayed; other settings are preserved. The external
  editor and guided sealed-source configuration remain available.
- **Langue / Language** (`L`): switch the console between English and French;
  the choice is saved in the configuration file (`"language": "en"` or `"fr"`,
  default `"en"`). The operation output in the terminal pane stays in English,
  like the CLI.

Every flow uses the same engine as the CLI commands, so the output in the
terminal pane is identical to the CLI output. The SMB password is retrieved
from the enabled keyring or asked **once per console session** in a masked
dialog (never displayed), kept in memory only
and forgotten when the console closes or when the NAS rejects it;
`HEELONBACKUP_SMB_PASSWORD` is only used for non-interactive runs. In a dialog,
`Esc` / `Ctrl-C` cancel and go back. While an operation runs, `Ctrl-C`
interrupts it and the dashboard stays open; otherwise `q`, `Esc` or `Ctrl-C`
quit (exit code 0). Without a terminal, the console refuses to start (exit code
1). Passing any subcommand keeps the classic CLI behavior.

To use the existing HeelonBackup SMB session-keyring entry, choose `c` → “Edit
common settings in the console” → “SMB session keyring”, answer yes and confirm.
The entry is shared: enable it only for the matching NAS and account. Unlock the
keyring first; see [Authentication](configuration.md#authentication) for the
required attributes.

The terminal environment selects the mode: `HEELONBACKUP_ENV=dev` selects DEV;
otherwise it is PROD. `just` always selects DEV. The console displays the mode,
and `heelonbackup config path` shows the selected file. To start explicitly in
production from a terminal where the variable is set:

```bash
env -u HEELONBACKUP_ENV heelonbackup
```

## 🚀 Advanced Features

### Backup Specific Paths

You can back up specific directories or files that are not in your
configuration:

```bash
heelonbackup backup /home/user/Documents /home/user/Pictures/Vacation
```

### Temporary Exclusions

Add temporary exclusions for a specific backup:

```bash
heelonbackup backup --exclude "*.tmp" --exclude "*.log" --exclude "temp/"
```

### Dry Run Mode

See what would be backed up without actually transferring any files:

```bash
heelonbackup backup --dry-run
```

This is useful for:

- Testing your configuration
- Checking what files will be included
- Estimating backup size and time
- Detecting unreadable files (see below): a `fix-permissions.sh` script is
  written next to the local history when some files cannot be read

### Incremental Backups

Reuse the unchanged files of the previous backup instead of re-transferring them:

```bash
heelonbackup backup --incremental
```

Or set `"incremental": true` in the `backup` section of the configuration. Only
new and changed files are transferred; unchanged files stay in the backup that
holds their bytes, and `restore`/`verify` resolve them automatically. Retention
never deletes the base of a kept backup: run `heelonbackup backup --full`
periodically (for example weekly) so older chains can be reclaimed.

Before reusing files, the backup checks that they are still on the NAS with the
right size; missing or truncated files are uploaded again. This does not read
their content: run `heelonbackup verify --deep` from time to time.

Backups of specific paths are always full. A dry run shows the full scan (the
delta needs the NAS).

### Backing Up Root-Owned Files (VMs)

Files your user cannot read (root-owned VM disk images, for example) fail the
transfer. The dry run detects them and writes a `fix-permissions.sh` script
(next to the local history, `~/.local/share/heelonbackup/` in production):

```bash
heelonbackup backup --dry-run
# review the generated script, then:
sudo bash ~/.local/share/heelonbackup/fix-permissions.sh
heelonbackup backup
```

Shut down VMs before backing up their disk images so the copies are consistent.

### Shell Completions

Generate shell completions for easier command-line usage:

#### Bash

```bash
heelonbackup completions bash > ~/.local/share/bash-completion/completions/heelonbackup
```

#### Zsh

```bash
heelonbackup completions zsh > ~/.local/share/zsh/site-functions/_heelonbackup
```

#### Fish

```bash
heelonbackup completions fish > ~/.config/fish/completions/heelonbackup.fish
```

After adding the completions, restart your shell or run:

```bash
# For bash
source ~/.local/share/bash-completion/completions/heelonbackup

# For zsh
compinit
```

### Configuration Management

Manage your configuration interactively:

```bash
# Create default configuration
heelonbackup config init

# Edit configuration file
heelonbackup config edit

# Validate configuration
heelonbackup config check

# Show current configuration
heelonbackup config show
```

## 🔍 Troubleshooting

### Common Issues and Solutions

#### 1. smbclient not installed

**Error:**

```text
error: smbclient is not installed
```

**Solution:**

```bash
# Fedora/RHEL
sudo dnf install samba-client

# Debian/Ubuntu
sudo apt-get install smbclient

# Arch Linux
sudo pacman -S smbclient
```

#### 2. Cannot reach the NAS

**Error:**

```text
error: cannot reach the NAS: connection failed
```

**Solution:**

- Verify the NAS is powered on and connected to the network
- Check that the SMB service is running on the NAS
- Verify the IP address or hostname in your configuration
- Test connection manually:

```bash
smbclient //nas-ip/share -U your_username
```

#### 3. Authentication Failed

**Error:**

```text
error: smb authentication failed: session setup failed
```

**Solution:**

- Verify your username and password
- Check if the user has access to the share
- Without an enabled keyring entry, the password is asked masked in a terminal;
  for scripts/cron, use
  the environment variable:

```bash
export HEELONBACKUP_SMB_PASSWORD="your_password"   # non-interactive runs only
heelonbackup backup
```

- Ensure the workgroup/domain is correct in your configuration

#### 4. Access Denied

**Error:**

```text
error: smb operation failed: NT_STATUS_ACCESS_DENIED
```

**Solution:**

- Check that the user has write permissions on the SMB share
- Verify the share permissions on your Synology NAS
- Ensure the user has the correct access rights

#### 5. Configuration File Not Found

**Error:**

```text
error: configuration file not found at ~/.config/heelonbackup/config.json
```

**Solution:**

```bash
# Initialize configuration
heelonbackup config init

# Or specify a custom configuration file
heelonbackup --config /path/to/config.json backup
```

#### 6. File Already Exists

**Error:**

```text
error: smb operation failed: NT_STATUS_OBJECT_NAME_COLLISION
```

**Solution:**

- This is usually harmless and means the file already exists on the NAS
- HeelonBackup should handle this automatically
- If it persists, check for duplicate files in your backup sources

#### 7. Insufficient Space on NAS

**Error:**

```text
error: smb operation failed: NT_STATUS_DISK_FULL
```

**Solution:**

- Free up space on your NAS
- Check if the retention policy is working correctly
- Manually delete old backups if needed

#### 8. Files Differing Only by Letter Case

**Message (skipped entry):**

```text
same path as another file except for letter case (the NAS ignores case): …
```

**Cause:** the NAS share ignores letter case, so `terminfo/E/Eterm` and
`terminfo/e/eterm` would be the same file there. HeelonBackup backs up the first
one in sorted order and skips the others instead of letting them overwrite it.

**Solution:**

- These are usually reinstallable files (terminfo databases of a Python or
  other toolchain): exclude their folder, for example `.local/share/uv/python`
- For your own files, rename one of them

Backups made before this check may show such files as `verification failed`
(`missing on the NAS` or a wrong size).

#### 9. File Changed During Backup

**Message (failed entry):**

<!-- markdownlint-disable MD013 -->

```text
changed during backup (still being written? close the application or exclude the file)
```

<!-- markdownlint-enable MD013 -->

**Cause:** the file was modified between its checksum and the end of its upload,
so the copy on the NAS would not match the checksum and could not be restored.
HeelonBackup retries it once, then reports it as failed rather than keeping an
unrestorable copy.

**Solution:**

- Close the application that writes the file (browser, mail client, database)
  before the backup
- Exclude files that are always being written, such as logs or caches

### Debug Mode

For detailed troubleshooting, run HeelonBackup with debug logging:

```bash
export RUST_LOG=heelonbackup=debug
heelonbackup backup
```

This will output detailed information about:

- Configuration loading
- File scanning
- SMB connection
- Transfer operations
- Error details

### Checking SMB Connection

To manually test your SMB connection:

```bash
# Basic connection test
smbclient //nas-ip/share -U your_username

# With password from environment
PASSWD=your_password smbclient //nas-ip/share -U your_username

# List files in the share
smbclient //nas-ip/share -U your_username -c "ls"
```

## 🛡️ Security Considerations

### Password Security

**Best Practice**: use a masked prompt or the opt-in session keyring. For
non-interactive runs (scripts, cron), use the environment variable or an
available session keyring, never a hardcoded password:

```bash
export HEELONBACKUP_SMB_PASSWORD="your_password"   # non-interactive runs only
```

The password is passed to `smbclient` only through its `PASSWD` environment
variable: never on a command line, never in logs or error messages.

### Encryption

HeelonBackup supports SMB3 encryption. Enable it in your configuration:

```json
{
  "smb": {
    "encrypt": true
  }
}
```

This encrypts all data transmitted between your computer and the NAS.

### Network Security

- Use a secure network for backups
- Consider using a VPN if backing up over the internet
- Keep your NAS firmware updated
- Use strong passwords for SMB access

### Data Integrity

HeelonBackup uses SHA-256 checksums to ensure data integrity:

- Each file is hashed before transfer; a file modified between its checksum and
  the end of its upload is retried, then reported as failed
- Checksums are stored in the backup manifest
- The manifest is uploaded under a temporary name and only then renamed: an
  interrupted upload never leaves a truncated manifest
- Files can be verified after transfer
- Deep verification downloads and re-hashes files

### Permissions

- Files are backed up with their original Unix permissions
- The backup manifest stores permission information
- Restored files retain their original permissions

## 📈 Performance Tips

### Optimizing Backup Speed

1. **Increase Workers**: More parallel workers can improve transfer speed:

   ```json
   "backup": {
     "workers": 8
   }
   ```

2. **Use Wired Connection**: Wi-Fi can be slower and less reliable than Ethernet

3. **Schedule During Off-Peak**: Run backups when network usage is low

4. **Exclude Large Temporary Files**: Use `max_file_size` to skip very large
   files that change often

### Reducing Backup Size

1. **Add Exclusion Patterns**: Exclude directories you don't need:

   ```json
   "backup": {
     "excludes": ["*.cache*", "*.thumbnails*", "node_modules", ".git"]
   }
   ```

   Toolchains reinstalled by their managers are good candidates
   (`.local/share/uv/python`, `.rustup/toolchains`, `.nvm/versions`): see the
   default exclusions in [the configuration guide](configuration.md#default-exclusions).
   A new configuration includes them; an existing one keeps its own list.

2. **Use max_file_size**: Skip files larger than a certain size:

   ```json
   "backup": {
     "max_file_size": 1073741824  // 1 GB
   }
   ```

### Monitoring Performance

Use the status command to see performance metrics:

```bash
heelonbackup status
```

Look for the "Rate" field, which shows the transfer speed in MB/s.

## 📊 Command Reference

For complete command documentation, see [CLI Reference](cli_reference.md).

## 🤝 Getting Help

If you encounter issues or have questions:

1. **Check the Troubleshooting Section**: Most common issues are covered above
2. **Review Logs**: Run with `RUST_LOG=heelonbackup=debug` for detailed output
3. **Consult Documentation**: See other files in the `docs/` directory
4. **Open an Issue**: If it's a bug or feature request, open an issue on GitHub

## 📚 Additional Resources

- [CLI Reference](cli_reference.md) - Complete command-line reference
- [Configuration Reference](configuration.md) - Detailed configuration options
- [Contributing Guide](../CONTRIBUTING.md) - How to contribute to the project
- [Security Policy](../SECURITY.md) - Security policies and vulnerability
  reporting
