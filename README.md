# HeelonBackup

[![Rust 2024](https://img.shields.io/badge/rust-2024_edition-orange.svg)](https://www.rust-lang.org/)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache_2.0-blue.svg)](LICENSE)
[![Code of Conduct](https://img.shields.io/badge/contributor-covenant-v2.1-blue.svg)](CODE_OF_CONDUCT.md)
[![GitHub release](https://img.shields.io/github/v/release/ppaperso/heelonbackup?display_name=tag)](https://github.com/ppaperso/heelonbackup/releases)
[![CI/CD](https://github.com/ppaperso/heelonbackup/actions/workflows/ci.yml/badge.svg)](https://github.com/ppaperso/heelonbackup/actions/workflows/ci.yml)
[![dependencies](https://img.shields.io/badge/dependencies-up%20to%20date-green)](https://github.com/ppaperso/heelonbackup/blob/main/Cargo.toml)
[![Maintenance](https://img.shields.io/badge/maintenance-actively%20developed-brightgreen)](https://github.com/ppaperso/heelonbackup)

**HeelonBackup** is an open-source, reliable, and optimized backup tool written
in Rust for backing up Linux laptops (Fedora 44+) to Synology NAS (BeeStation)
via SMB.

## ⭐ Features

- ✅ **Reliable Backups**: Every file is verified using SHA-256 checksums
- ✅ **Parallel Transfers**: Uses multiple smbclient sessions for maximum
  performance
- ✅ **Clear Status**: Displays date, time, size, and status of each backup
- ✅ **Restore Capability**: Can restore files from backups
- ✅ **Verification**: Full integrity verification with optional deep mode
- ✅ **Error Handling**: Robust error management with clear messages
- ✅ **Flexible Configuration**: JSON configuration with sources, exclusions,
  authentication
- ✅ **Progress Tracking**: Real-time progress bars with ETA
- ✅ **Local History**: Backup history stored on your machine
- ✅ **Sealed Sources**: Optional authenticated age archives of sensitive files,
  created automatically before backup (CLI `seal`, console `e`). See
  [setup and recovery](docs/user_guide.md#sealing-sensitive-sources).
- ✅ **Incremental Backups**: Optional reuse of unchanged files from the
  previous backup — only new and changed files are transferred
  (`backup.incremental`, `--incremental`). See
  [incremental backups](docs/user_guide.md#incremental-backups).

### Release notes — 0.4.2

- `config check` and `backup` warn when well-known secrets, such as `~/.ssh`,
  would be stored unencrypted on the NAS. The backup is not blocked: seal or
  exclude the reported paths.
- `just install` builds and installs the command, then checks that the shell
  runs the expected version.
- The repository links and install commands point to the right repository.

### Release notes — 0.4.1

Includes the changes made since 0.4.0, which was not tagged.

**Before upgrading**: a configuration file that contains `smb.password` is now
rejected. Remove the field and use the masked prompt, the session keyring, or
`HEELONBACKUP_SMB_PASSWORD` for non-interactive runs.

Backups that are kept and can be restored:

- Retention deletes a backup without a readable summary only once the NAS
  confirms that it is incomplete, and nothing when an incremental chain cannot
  be followed. A network failure can no longer make it remove good backups.
- Incremental backups check that the reused files are still on the NAS, and
  upload the missing or truncated ones again.
- Manifests can describe close to 2 million files; a backup whose manifest would
  exceed the limit now fails.

New features:

- Optional incremental backups: only new and changed files are transferred
  (`backup.incremental`, `--incremental`, `--full`).
- The dry run lists the files that cannot be read and writes a script granting
  access to them.

Security:

- Manifests downloaded from the NAS are validated, and a restore never writes
  outside its target folder.
- The size of the files loaded into memory from the NAS is limited.

Dependencies: Rust 1.101.0 and `rpassword` 8.0.

### Release notes — 0.4.0

Includes the changes prepared for 0.3.2 and 0.3.3, which were not released.

Backups you can restore:

- Symbolic links are recorded with their target and recreated on restore,
  instead of being skipped. They no longer make every full backup incomplete,
  so retention removes old backups again.
- A file modified between its checksum and the end of its upload is retried,
  then reported as failed, instead of being kept as a copy that restore would
  refuse.
- Manifests are uploaded under a temporary name, then renamed: an interrupted
  upload never leaves a truncated manifest.
- The NAS share ignores letter case: paths that differ only by case are
  reported as skipped instead of overwriting each other, and verification no
  longer reports their folder as missing.

Clearer reports and configuration:

- The backup report groups skipped entries by reason, and failed files by
  reason and folder. When retention is not applied, it says why and how much
  the backups take on the NAS.
- New configurations exclude reinstallable toolchains (`uv`, `rustup`, `nvm`,
  npm cache) and volatile GNOME metadata. Existing configurations keep their
  own list: see the [default exclusions](docs/configuration.md#default-exclusions).
- Edit common NAS, backup and storage settings in the interactive console,
  with validation and confirmation before saving.
- Check configuration fields and show the status of each sealed source and
  archive, without accessing the NAS or keyring.
- Report skipped files and missing configured sources as warnings; retain older
  backups when the new backup is incomplete.

Dependencies: fixes RustSec advisories in `serde_json` and `p521`; uses the
published `age` 0.13.0 instead of a pinned revision (the i18n crates stay
pinned until their TOML migration is released).

Manifests gain optional `links` and `link_count` fields; older manifests and
summaries still load.

### Release notes — 0.3.1

Includes the changes prepared for 0.3.0, which was not released:

- Static Linux x86-64 release binary and runtime development paths.
- One-command NAS backup, verification and restoration test workflow.
- Opt in to retrieving the SMB password from the Linux session keyring.
- Rust 1.100.1 and updated dependencies; backup timestamps are stored in UTC
  and displayed in the local time zone.
- Uses pinned, unreleased age and i18n revisions until their updated
  dependencies are published.
- Adds a synthetic NAS backup, verification and restoration test workflow.

### Release notes — 0.2.0

- Optional `sealed` configuration, local `seal --dry-run`, and automatic
  pre-backup sealing shared by CLI and console.
- Plaintext exclusion of sensitive paths, private atomic archives, and a staging
  lock held through transfer. Existing configurations behave as before.
- Guided console setup of sealed sources and masked keyring passphrases,
  sealed-only backups with mandatory preview, and confirmed local history
  cleanup. CLI equivalents: `backup --sealed-only`, `seal --set-passphrase`,
  `history clear --yes`.

## 📋 Requirements

### System

- Linux Fedora 44+ (or any recent distribution with glibc 2.34+)
- Rust 1.101.0+ (MSRV, edition 2024; `rustup` selects 1.101.0 for this project)
- `smbclient` installed: `sudo dnf install samba-client`
- `cifs-utils` for CIFS mounts (optional)

### Synology NAS

- SMB share configured and accessible
- Write access for the backup user
- SMB3 recommended (encryption support)

## 🚀 Installation

### From Source

```bash
# Clone the repository
git clone https://github.com/ppaperso/heelonbackup.git
cd heelonbackup

# Build, install into ~/.cargo/bin and check the active version
just install          # or: bash scripts/install.sh
```

Run it again after each `git pull`: `just build-release` alone does not update
the installed command.

### With Cargo

```bash
cargo install --git https://github.com/ppaperso/heelonbackup.git
```

## 📖 Configuration

### Quick Setup

```bash
# Create default configuration
heelonbackup config init

# Or edit manually
heelonbackup config edit
```

### Manual Configuration

Create the file `~/.config/heelonbackup/config.json`:

```json
{
  "smb": {
    "url": "smb://192.168.1.100/backup",
    "username": "your_username",
    "workgroup": "WORKGROUP",
    "timeout": 60,
    "encrypt": true
  },
  "backup": {
    "sources": ["/home/user"],
    "excludes": [
      "*.cache*",
      "*.thumbnails*",
      ".Trash*",
      ".local/share/Trash*",
      "node_modules",
      ".git",
      "target",
      "__pycache__",
      ".vscode",
      ".idea"
    ],
    "max_file_size": 0,
    "workers": 4
  },
  "storage": {
    "base_dir": "heelonbackup",
    "retention": 5
  }
}
```

### SMB Options

| Option | Description | Default |
| --- | --- | --- |
| `url` | SMB share URL (e.g., `smb://nas-ip/share[/folder]`) | **Required** |
| `username` | Username for SMB connection | **Required** |
| `keyring` | Opt in to the session keyring for the SMB password | `false` |
| `workgroup` | Workgroup/domain | `null` |
| `timeout` | Timeout in seconds for each operation | `30` |
| `encrypt` | Require SMB3 encryption | `true` |

### Backup Options

| Option | Description | Default |
| --- | --- | --- |
| `sources` | Source directories to backup | `["/home"]` |
| `excludes` | Exclusion patterns (glob patterns) | see below |
| `max_file_size` | Maximum file size (0 = unlimited) | `0` |
| `workers` | Number of parallel workers | CPU count |

Folders containing a valid [`CACHEDIR.TAG`](https://bford.info/cachedir/) (Cargo
`target/`, many caches) are always skipped, as are Python virtual environments
(folders containing `pyvenv.cfg`, whatever their name): recreate them from the
project requirements. Patterns without `/` match a name at any depth in
**every** source; anchor project-only patterns on their folder, e.g.
`/data/projects/**/dist`. For Firefox site caches, use an anchored pattern such
as `/home/user/.config/mozilla/firefox/*/storage/default/*/cache`. Keep the rest
of `storage`: it can contain site data, not just caches. Close Firefox before
backing up its profile to avoid inconsistent databases.

A new configuration also excludes toolchains that their managers reinstall
(`.local/share/uv/python`, `.rustup/toolchains`, `.nvm/versions`, …) and the
volatile `.local/share/gvfs-metadata`; see
[docs/configuration.md](docs/configuration.md#exclusion-patterns). An existing
configuration keeps its own list: add these patterns to it if needed.

The NAS share ignores letter case: when two paths differ only by case (for
example `terminfo/E/Eterm` and `terminfo/e/eterm`), only the first one in sorted
order is backed up and the others are reported as skipped.

### Environment Variables

```bash
# SMB password for NON-interactive runs only (scripts, cron); in a terminal
# it is asked masked at launch unless the optional keyring is enabled
export HEELONBACKUP_SMB_PASSWORD="your_password"

# Log level (debug, info, warn, error)
export RUST_LOG=heelonbackup=debug

# Development environment (set by the justfile): see Development below
export HEELONBACKUP_ENV=dev
```

## 🎯 Commands

### 🖥️ Interactive Mode

Run `heelonbackup` **without a subcommand** to open the interactive console: a
full-screen dashboard (bilingual EN/FR) showing the version, environment, live
date/time, NAS state (online/offline), the last backup, and a terminal pane that
follows the running operation live:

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

Guided flows: backup (a dry run is always proposed before any real transfer),
status, backups on the NAS, verify, restore (dry run first) and configuration.
Every subcommand below keeps the classic CLI behavior. Details in the
[user guide](docs/user_guide.md) and [guide utilisateur](docs/user_guide_fr.md).

### 💾 Backup

```bash
# Full backup of configured sources
heelonbackup backup

# Backup with specific sources
heelonbackup backup /home/user/Documents /home/user/Pictures

# Backup with temporary exclusions
heelonbackup backup --exclude "*.tmp" --exclude "*.log"

# Dry run - shows what would be backed up (no NAS connection)
heelonbackup backup --dry-run
```

### 📊 Status

```bash
# Status of the last backup
heelonbackup status

# Detailed status with failed/skipped files
heelonbackup status --detailed

# Show all backups
heelonbackup status --all
```

Example output:

```text
✅ heelonbackup/20261007_143022
   Started:   2026-10-07 14:30:22
   Finished:  2026-10-07 14:35:12 (4m 50s)
   Files:     12487 (12487 new, 0 updated)
   Size:      45.67 GB
   Rate:      158.2 MB/s
   Status:    completed
   Sources:   /home/user
```

### 📋 List

```bash
# List all backups on the NAS
heelonbackup list

# Check that the NAS answers on its SMB port (no password needed;
# exit 0 online, 1 offline)
heelonbackup ping
```

Example output:

<!-- markdownlint-disable MD013 -->

```text
heelonbackup/20261007_143022  ✅ completed     45.67 GB  12487 files  2026-10-07 14:30:22
heelonbackup/20261006_180000  ✅ completed     45.23 GB  12345 files  2026-10-06 18:00:00
heelonbackup/20261005_101530  ⚠️  completed w/errors  45.10 GB  12200 files  2026-10-05 10:15:30
```

<!-- markdownlint-enable MD013 -->

### ✅ Verify

```bash
# Verify the last backup
heelonbackup verify

# Verify a specific backup
heelonbackup verify 20261007_143022

# Deep verification (downloads and checks every file)
heelonbackup verify --deep
```

### 🔄 Restore

```bash
# Dry run: plan only, nothing is written
heelonbackup restore 20261007_143022 --target /home/user/restored --dry-run

# Actual restore under a target folder (without --dry-run, files are written)
heelonbackup restore 20261007_143022 --target /home/user/restored

# Restore only specific original paths (repeatable)
heelonbackup restore 20261007_143022 --target /home/user/restored --path /home/user/Documents

# Overwrite differing files / list every planned action
heelonbackup restore 20261007_143022 --target /home/user/restored --overwrite --list
```

### ⚙️ Configuration

```bash
# Initialize configuration
heelonbackup config init

# Edit configuration
heelonbackup config edit

# Validate configuration
heelonbackup config check

# Show current configuration
heelonbackup config show
```

### 🎯 Shell Completions

```bash
# Generate completions for bash
heelonbackup completions bash > ~/.local/share/bash-completion/completions/heelonbackup

# For zsh
heelonbackup completions zsh > ~/.local/share/zsh/site-functions/_heelonbackup

# For fish
heelonbackup completions fish > ~/.config/fish/completions/heelonbackup.fish
```

## 🛡️ Security

- **Encryption**: Support for SMB3 traffic encryption
- **Password Security**: No password storage in logs or command line
- **Password prompt or keyring**: the SMB password is requested in a masked
  prompt, or retrieved from the session keyring when explicitly enabled. The
  console retains it only for the session; `HEELONBACKUP_SMB_PASSWORD` is used
  only for non-interactive runs. Passwords never appear on command lines.
- **Verification**: SHA-256 checksums for every backed up file
- **Permissions**: Preserves original Unix permissions

## 📊 Technical Architecture

```text
src/
├── main.rs              # Entry point with panic handling
├── lib.rs               # Main library exports
├── config.rs            # Configuration management
├── error.rs             # Error types with thiserror
├── ui.rs                # User interface (progress bars, formatting)
├── backup/              # Local side (discovery & hashing)
│   ├── mod.rs           # Exports: scan, hash_file, Excludes, ScanReport
│   ├── scanner.rs       # File scanning with exclusion handling
│   └── hasher.rs        # SHA-256 checksums (files and memory)
└── storage/             # Remote side (SMB, manifests, transfers)
    ├── mod.rs           # Exports: SmbClient, BackupManifest, Transfer, LocalHistory
    ├── smb_client.rs    # smbclient wrapper with session management
    ├── backup_manifest.rs # Backup manifest with local history
    └── transfer.rs      # Parallel transfer with batching
└── cli/                 # CLI commands
    ├── mod.rs           # Main CLI with routing
    ├── common.rs        # Common code (config loading, exit codes)
    ├── backup.rs        # Backup command
    ├── status.rs        # Status command
    ├── list.rs          # List command
    ├── verify.rs        # Verify command
    ├── restore.rs       # Restore command
    └── config_cmd.rs    # Configuration management
```

### Internal Workflow

1. **Scan**: `backup::scanner` discovers all files in source directories
2. **Hashing**: `backup::hasher` computes SHA-256 checksums
3. **Transfer**: `storage::transfer` handles parallel transfer via smbclient
4. **Manifest**: `storage::backup_manifest` stores metadata for each backup
5. **History**: Local history storage in `~/.local/share/heelonbackup/history/`

### Parallel Transfer

- Files are grouped in batches (200 files or 256MB per batch)
- Each batch is processed by a separate smbclient session
- Multiple workers run concurrently (configurable)
- smbclient confirms each transferred file on stderr
- Progress bar uses these confirmations

## 📈 Performance

- **Parallel Transfer**: Up to N concurrent smbclient sessions (N = worker
  count)
- **Optimized Batches**: 200 files or 256MB per session for maximum throughput
- **Efficient Hashing**: SHA-256 computed during transfer to minimize total time
- **Low Memory**: Minimal memory footprint through streaming

## 🔧 Troubleshooting

### smbclient not installed

```text
error: smbclient is not installed
```

**Solution**: `sudo dnf install samba-client`

### SMB connection problem

```text
error: cannot reach the NAS: connection failed
```

**Solution**:

```bash
# Test connection manually
smbclient //nas-ip/share -U your_username
```

### Authentication problem

```text
error: SMB authentication failed: session setup failed
```

**Solution**:

- Verify username and password
- Without an enabled keyring entry, the password is asked masked in a terminal;
  for scripts/cron use `HEELONBACKUP_SMB_PASSWORD`.

### Missing configuration

```text
error: configuration file not found at ~/.config/heelonbackup/config.json
```

**Solution**: `heelonbackup config init`

### Permission problem

```text
error: SMB operation failed: NT_STATUS_ACCESS_DENIED
```

**Solution**: Check permissions on the SMB share

## 🧪 Development

### Prerequisites

- Rust 2024 edition
- Linux with glibc 2.34+
- smbclient installed

### Setup

```bash
git clone https://github.com/ppaperso/heelonbackup.git
cd heelonbackup
cargo build
```

### Development environment

With `HEELONBACKUP_ENV=dev` (exported by every `just` recipe), HeelonBackup
keeps tests apart from production:

<!-- markdownlint-disable MD013 -->

| | Production (default) | Development |
| --- | --- | --- |
| Configuration | `~/.config/heelonbackup/config.json` | `<project>/.heelonbackup/config.json` |
| History | `~/.local/share/heelonbackup/history/` | `<project>/.heelonbackup/history/` |
| `storage.base_dir` | must **not** start with `dev_` | must start with `dev_` |

<!-- markdownlint-enable MD013 -->

A red banner is printed on stderr in development. `.heelonbackup/` is ignored by
git. The recipes set `HEELONBACKUP_DEV_ROOT` to the project directory; outside
`just`, development files default to `.heelonbackup/` in the current directory.

### Tests

```bash
# Run all tests
cargo test

# Specific tests
cargo test scanner
cargo test hasher
cargo test transfer
```

### Checks

```bash
# Code formatting
cargo fmt --check

# Static analysis
cargo clippy

# Security audit
cargo audit
```

## 📚 Documentation

- [User Guide (English)](docs/user_guide.md)
- [Guide Utilisateur (Français)](docs/user_guide_fr.md)
- [Configuration Reference](docs/configuration.md)
- [CLI Reference](docs/cli_reference.md)

## 📜 License

Apache License 2.0 - see [LICENSE](LICENSE) for details.

## 🤝 Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for contribution guidelines.

## 👤 Code of Conduct

This project follows the [Contributor Covenant](CODE_OF_CONDUCT.md). By
participating, you are expected to uphold this code.

## 🛡️ Security Policy

See [SECURITY.md](SECURITY.md) for security policies and vulnerability reporting
procedures.

## 🙏 Acknowledgments

- [Rust Language](https://www.rust-lang.org/) for the amazing language
- [Synology](https://www.synology.com/) for reliable NAS solutions
- [Fedora Project](https://fedoraproject.org/) for the operating system
- [clap-rs](https://github.com/clap-rs/clap) for excellent CLI parsing
- [tokio-rs](https://github.com/tokio-rs/tokio) for async runtime

---

**HeelonBackup** - Your reliable and performant backup solution to Synology NAS

Made with ❤️ and Rust

> **Note**: This project uses system `smbclient` for SMB operations. Ensure it
> is installed and available in your PATH.
