#!/bin/sh
# Loads panel/shell.qml and every capitalised panel/*.qml component with
# quickshell under offscreen rendering, catching compile and resolution errors.
set -eu

if ! command -v quickshell >/dev/null 2>&1; then
    if [ -n "${CI:-}" ]; then
        echo "panel load test: FAIL: quickshell not found" >&2
        exit 1
    fi
    echo "panel load test: skipped (quickshell not found)"
    exit 0
fi

panel_dir=$(CDPATH='' cd -- "$(dirname -- "$0")/../panel" && pwd)
if [ ! -f "$panel_dir/shell.qml" ]; then
    echo "panel load test: FAIL: missing $panel_dir/shell.qml" >&2
    exit 1
fi

tmp=$(mktemp -d "${TMPDIR:-/tmp}/toren-assistant-panel.XXXXXX")
cleanup() {
    rm -rf "$tmp"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

mkdir -p \
    "$tmp/bin" \
    "$tmp/home" \
    "$tmp/run" \
    "$tmp/config" \
    "$tmp/cache" \
    "$tmp/state" \
    "$tmp/data"
chmod 700 "$tmp/run"

# Stand-in first in PATH so the test can never invoke the real binary.
cat >"$tmp/bin/toren-assistant" <<'EOF'
#!/bin/sh
exit 1
EOF
chmod 755 "$tmp/bin/toren-assistant"

sandbox_path="$tmp/bin:$PATH"
esc=$(printf '\033')
raw="$tmp/raw.log"
log="$tmp/clean.log"
fatal='is not installed|is not a type|unresolvable import|non-existent property|Cannot assign to|Syntax error|Expected token|ReferenceError'

fail_log() {
    printf 'panel load test: FAIL (%s): %s\n' "$1" "$2" >&2
    if [ -s "$3" ]; then
        cat "$3" >&2
    fi
    exit 1
}

run_check() {
    label=$1
    file=$2

    set +e
    env -i \
        PATH="$sandbox_path" \
        LANG=C.UTF-8 \
        HOME="$tmp/home" \
        XDG_RUNTIME_DIR="$tmp/run" \
        XDG_CONFIG_HOME="$tmp/config" \
        XDG_CACHE_HOME="$tmp/cache" \
        XDG_STATE_HOME="$tmp/state" \
        XDG_DATA_HOME="$tmp/data" \
        QT_QPA_PLATFORM=offscreen \
        timeout -k 2 10 quickshell -p "$file" >"$raw" 2>&1
    rc=$?
    set -e

    sed "s/${esc}\[[0-9;]*[A-Za-z]//g" "$raw" >"$log"

    if grep -Eiq "$fatal" "$log"; then
        fail_log "$label" "QML load error" "$log"
    fi

    has_backend_err=0
    if grep -Fq 'No PanelWindow backend loaded' "$log"; then
        has_backend_err=1
    fi

    has_loaded=0
    if grep -Fqi 'Configuration Loaded' "$log"; then
        has_loaded=1
    fi

    # Offscreen has no layer shell; only allow the cascade after that line.
    if [ "$has_backend_err" -eq 0 ] && grep -Eq 'Failed to load configuration|unavailable' "$log"; then
        fail_log "$label" "configuration failed to load" "$log"
    fi

    if [ "$has_loaded" -eq 0 ] && [ "$has_backend_err" -eq 0 ]; then
        fail_log "$label" "log showed neither Configuration Loaded nor No PanelWindow backend loaded" "$log"
    fi

    if [ "$has_backend_err" -eq 0 ] && [ "$rc" -ne 0 ] && [ "$rc" -ne 124 ] && [ "$rc" -ne 137 ]; then
        fail_log "$label" "quickshell exited with status $rc" "$log"
    fi
}

run_check "panel/shell.qml" "$panel_dir/shell.qml"

# shell.qml stops at PanelWindow offscreen, so load every other component too.
cp -R "$panel_dir" "$tmp/panel"
comp_shell="$tmp/panel/shell.qml"
rm -f "$comp_shell"

props="$tmp/props.qml"
comps="$tmp/comps.qml"
: >"$props"
: >"$comps"
count=0
singletons=0
for f in "$tmp/panel/"*.qml; do
    [ -f "$f" ] || continue
    base=$(basename -- "$f")
    case "$base" in
        [ABCDEFGHIJKLMNOPQRSTUVWXYZ]*.qml)
            name=${base%.qml}
            if grep -Eq '^[[:space:]]*pragma[[:space:]]+Singleton([[:space:];]|$)' "$f"; then
                # Singletons cannot be instantiated inside Component.
                printf '    property var ref%d: %s\n' "$singletons" "$name" >>"$props"
                singletons=$((singletons + 1))
            else
                printf '    Component { %s {} }\n' "$name" >>"$comps"
            fi
            count=$((count + 1))
            ;;
    esac
done

if [ "$count" -eq 0 ]; then
    echo "panel load test: FAIL: no component QML files found in $panel_dir" >&2
    exit 1
fi

{
    printf 'import QtQuick\nimport Quickshell\n'
    printf 'ShellRoot {\n'
    cat "$props"
    cat "$comps"
    printf '}\n'
} >"$comp_shell"

run_check "components" "$comp_shell"

echo "panel load test: ok (shell.qml and $count components)"
