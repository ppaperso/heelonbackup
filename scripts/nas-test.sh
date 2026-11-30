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
backup_output=""
stage=""
if [[ "${1:-}" == full ]]; then
    stage="configuration"
fi
cleanup() {
    local status=$?
    rm -f -- "$config"
    if [[ -n "$backup_output" ]]; then
        rm -f -- "$backup_output"
    fi
    if [[ -n "$stage" && "$status" -ne 0 ]]; then
        echo "NAS test FAILED during: $stage (exit $status)." >&2
    fi
}
trap cleanup EXIT
jq --arg source "$source_dir" \
    'del(.sealed, .smb.password) |
     .backup.sources = [$source] |
     .backup.excludes = [] |
     .backup.max_file_size = 0' \
    "$config_source" > "$config"

run_heelonbackup() {
    if [[ -n "${HEELONBACKUP_NAS_TEST_BINARY:-}" ]]; then
        "$HEELONBACKUP_NAS_TEST_BINARY" --config "$config" "$@"
    else
        cargo run --release -- --config "$config" "$@"
    fi
}

restore_backup() {
    local backup="$1" target
    stage="preparing the restore"
    if [[ ! "$backup" =~ ^[0-9]{8}_[0-9]{6}$ ]]; then
        echo "Provide the backup name shown by nas-test-backup (YYYYMMDD_HHMMSS)." >&2
        return 1
    fi
    if [[ -L "$restore_root" ]]; then
        echo "Restore directory must not be a symbolic link: $restore_root" >&2
        return 1
    fi
    mkdir -p -- "$restore_root"
    target="$restore_root/$backup"
    if ! mkdir -- "$target"; then
        echo "Restore destination already exists or cannot be created: $target" >&2
        return 1
    fi
    stage="deep verification"
    run_heelonbackup verify "$backup" --deep
    stage="restore preview"
    run_heelonbackup restore "$backup" --target "$target" --dry-run
    stage="restore"
    run_heelonbackup restore "$backup" --target "$target"
    stage="file comparison"
    diff -r -- "$source_dir" "$target$source_dir"
    echo "NAS test passed: restored files match $source_dir"
}

cd "$root"
case "${1:-}" in
    preview)
        run_heelonbackup backup "$source_dir" --dry-run --list
        ;;
    backup)
        run_heelonbackup backup "$source_dir"
        ;;
    restore)
        restore_backup "${2:-}"
        stage=""
        ;;
    full)
        stage="backup preview"
        run_heelonbackup backup "$source_dir" --dry-run --list
        stage="backup"
        backup_output="$(mktemp)"
        run_heelonbackup backup "$source_dir" | tee "$backup_output"
        stage="identifying the backup"
        backup_names="$(awk '/^  Backup: / {print $2}' "$backup_output")"
        mapfile -t names <<< "$backup_names"
        if [[ -z "$backup_names" || ${#names[@]} -ne 1 ]]; then
            echo "Could not uniquely identify the completed backup in its output." >&2
            exit 1
        fi
        restore_backup "${names[0]}"
        echo "NAS test PASSED: preview, backup, verification, restore and comparison (${names[0]})."
        stage=""
        ;;
    *)
        echo "Usage: $0 {preview|backup|restore BACKUP|full}" >&2
        exit 1
        ;;
esac
