#!/usr/bin/env bash
# Build the current checkout and install it as the user's `heelonbackup` command,
# then check that this is really the version the shell will run.
# Local only: never contacts the NAS and never reads the backup configuration.
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
cd -- "$root"

if [[ "$(id -u)" -eq 0 ]]; then
    echo "Run this without sudo: the command is installed for the current user." >&2
    exit 1
fi

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
bin_dir="${CARGO_INSTALL_ROOT:-${CARGO_HOME:-$HOME/.cargo}}/bin"
installed="$bin_dir/heelonbackup"

before="not installed"
if [[ -x "$installed" ]]; then
    before="$("$installed" --version 2>/dev/null || echo "unreadable version")"
fi
echo "Installed: $before"
echo "To install: heelonbackup $version ($(git describe --tags --always --dirty 2>/dev/null || echo "no git information"))"

# --locked: the exact dependencies tested by the CI.
# --force: also replace a copy installed from another folder or from git.
# Cargo replaces the file only after a successful build.
cargo install --path . --locked --force

after="$("$installed" --version)"
if [[ "$after" != "heelonbackup $version" ]]; then
    echo "Installation FAILED: $installed reports '$after', expected $version." >&2
    exit 1
fi

# An older copy earlier in PATH would silently keep being used
active="$(type -P heelonbackup || true)"
if [[ -z "$active" ]]; then
    echo "Installed, but $bin_dir is not in PATH: add it to your shell profile." >&2
    exit 1
fi
if [[ ! "$active" -ef "$installed" ]]; then
    echo "Installed, but the shell runs another copy: $active ($("$active" --version 2>/dev/null || echo "unknown version"))." >&2
    echo "Remove that copy or put $bin_dir first in PATH." >&2
    exit 1
fi

echo "OK: $after is now the active command ($installed)."
echo "Next: run 'heelonbackup config check' to validate your configuration with this version."
