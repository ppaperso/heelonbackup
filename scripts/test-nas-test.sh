#!/usr/bin/env bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
fixture="$(mktemp -d)"
trap 'rm -rf -- "$fixture"' EXIT
mkdir -p "$fixture/scripts" "$fixture/tests/backup_files/nested"
cp "$root/scripts/nas-test.sh" "$fixture/scripts/nas-test.sh"
printf 'test data\n' > "$fixture/tests/backup_files/nested/example.txt"
printf '{"smb": {}, "backup": {}}\n' > "$fixture/config.json"
cat > "$fixture/heelonbackup" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
shift 2
echo "$*" >> "$MOCK_ROOT/steps"
case "$1" in
    backup)
        if [[ " $* " != *" --dry-run "* ]]; then
            [[ "${MOCK_MODE:-}" != backup-fail ]] || exit 7
            [[ "${MOCK_MODE:-}" != missing ]] || exit 0
            echo "  Backup:      20990101_123456"
            if [[ "${MOCK_MODE:-}" == duplicate ]]; then
                echo "  Backup:      20990101_123457"
            fi
        fi
        ;;
    verify)
        [[ "${MOCK_MODE:-}" != verify-fail ]] || exit 8
        ;;
    restore)
        if [[ " $* " != *" --dry-run "* ]]; then
            target="$4"
            source="$MOCK_ROOT/tests/backup_files"
            mkdir -p "$target$source"
            cp -a "$source/." "$target$source/"
            if [[ "${MOCK_MODE:-}" == mismatch ]]; then
                echo changed >> "$target$source/nested/example.txt"
            fi
        fi
        ;;
esac
EOF
chmod +x "$fixture/heelonbackup"
export MOCK_ROOT="$fixture"
export HEELONBACKUP_NAS_TEST_CONFIG="$fixture/config.json"
export HEELONBACKUP_NAS_TEST_BINARY="$fixture/heelonbackup"

run_test() {
    bash "$fixture/scripts/nas-test.sh" full > "$fixture/output" 2>&1
}

run_test
grep -q 'NAS test PASSED:' "$fixture/output"
[[ "$(wc -l < "$fixture/steps")" -eq 5 ]]
grep -q '^verify 20990101_123456 --deep$' "$fixture/steps"

rm -rf -- "$fixture/tests/restore_folder/20990101_123456"
for mode in backup-fail missing duplicate verify-fail mismatch; do
    : > "$fixture/steps"
    if MOCK_MODE="$mode" run_test; then
        echo "Expected failure for $mode" >&2
        exit 1
    fi
    grep -q 'NAS test FAILED during:' "$fixture/output"
    if [[ "$mode" == backup-fail || "$mode" == missing || "$mode" == duplicate ]]; then
        if grep -q '^verify ' "$fixture/steps"; then
            echo "Unexpected verification for $mode" >&2
            exit 1
        fi
    fi
    rm -rf -- "$fixture/tests/restore_folder/20990101_123456"
done
echo "NAS script tests passed without contacting the NAS."
