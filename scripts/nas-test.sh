#!/usr/bin/env bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
source_dir="$root/tests/backup_files"
restore_root="$root/tests/restore_folder"
config_source="${HEELONBACKUP_NAS_TEST_CONFIG:-$root/.heelonbackup/config.json}"

if [[ "${HEELONBACKUP_ENV:-}" != dev ]]; then
    echo "NAS test requires HEELONBACKUP_ENV=dev; use the just recipes." >&2
    exit 1
fi
if [[ ! -d "$source_dir" ]]; then
    echo "NAS test source directory is missing: $source_dir" >&2
    exit 1
fi
if ! command -v jq >/dev/null; then
    echo "NAS test requires jq." >&2
    exit 1
fi

config="$(mktemp)"
trap 'rm -f -- "$config"' EXIT
jq --arg source "$source_dir" \
    'del(.sealed, .smb.password) |
     .backup.sources = [$source] |
     .backup.excludes = [] |
     .backup.max_file_size = 0' \
    "$config_source" > "$config"

cd "$root"
case "${1:-}" in
    preview)
        cargo run --release -- --config "$config" backup "$source_dir" --dry-run --list
        ;;
    backup)
        cargo run --release -- --config "$config" backup "$source_dir"
        ;;
    restore)
        backup="${2:-}"
        if [[ ! "$backup" =~ ^[0-9]{8}_[0-9]{6}$ ]]; then
            echo "Provide the backup name shown by nas-test-backup (YYYYMMDD_HHMMSS)." >&2
            exit 1
        fi
        if [[ -L "$restore_root" ]]; then
            echo "Restore directory must not be a symbolic link: $restore_root" >&2
            exit 1
        fi
        mkdir -p -- "$restore_root"
        target="$restore_root/$backup"
        if ! mkdir -- "$target"; then
            echo "Restore destination already exists or cannot be created: $target" >&2
            exit 1
        fi
        cargo run --release -- --config "$config" verify "$backup" --deep
        cargo run --release -- --config "$config" restore "$backup" --target "$target" --dry-run
        cargo run --release -- --config "$config" restore "$backup" --target "$target"
        diff -r -- "$source_dir" "$target$source_dir"
        echo "NAS test passed: restored files match $source_dir"
        ;;
    *)
        echo "Usage: $0 {preview|backup|restore BACKUP}" >&2
        exit 1
        ;;
esac
