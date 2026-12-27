#!/usr/bin/env bash
set -euo pipefail

# Check, from inside the built Flatpak, that the sandbox reaches what Canto
# shares with the desktop: the Visual Bridge folder, the theme palettes
# "Follow System" reads, the tools the Soloist download runs, and a program
# that opens the login page in the browser. And that it does not reach the
# desktop's keyring.
#
# Usage: check-flatpak-sandbox.sh BUNDLE.flatpak
#
# Installs the bundle into a throwaway home folder (never the real user
# installation), plants a fake palette in every folder the manifests share,
# runs a shell inside the sandbox and compares what it saw. The app itself is
# not started: this proves the manifests, not the UI.
#
# Needs flatpak and the runtime the bundle asks for (the canto-flatpak
# workflow's container has both), and a session where Canto's bridge folder
# does not exist yet: the check uses the real one, /run/user/UID/canto, because
# Flatpak shares a runtime folder at its host path and the sandbox always looks
# under /run/user/UID. The paths below mirror
# `SystemThemePaths::default_system` in src/app/theme.rs and the
# `--filesystem` entries of the two manifests in flatpak/: change the three
# together.

APP_ID="io.github.gusthanks.Canto"
BUNDLE="${1:?usage: check-flatpak-sandbox.sh BUNDLE.flatpak}"
[[ -f "$BUNDLE" ]] || { echo "ERROR: $BUNDLE not found" >&2; exit 1; }
command -v flatpak >/dev/null || { echo "ERROR: flatpak not found" >&2; exit 1; }
BUNDLE="$(cd "$(dirname "$BUNDLE")" && pwd)/$(basename "$BUNDLE")"

# The runtime folder a login session has. A container has none: make it.
RUNTIME="/run/user/$(id -u)"
BRIDGE="$RUNTIME/canto"
if [[ -e "$BRIDGE" ]]; then
    echo "ERROR: $BRIDGE exists: a Canto with the Visual Bridge on ran in this session." >&2
    echo "Run this check in a container or a fresh session; it will not touch a live bridge." >&2
    exit 1
fi
if [[ ! -d "$RUNTIME" ]]; then
    mkdir -p "$RUNTIME" || { echo "ERROR: no $RUNTIME and it cannot be created" >&2; exit 1; }
    chmod 700 "$RUNTIME"
fi

WORK="$(mktemp -d)"
cleanup() {
    rm -rf "$WORK"
    rm -f "$BRIDGE/ready" "$BRIDGE/go" "$BRIDGE/state.json"
    rmdir "$BRIDGE" 2>/dev/null || true
}
trap cleanup EXIT
export HOME="$WORK/home"
export XDG_RUNTIME_DIR="$RUNTIME"
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME
mkdir -p "$HOME"

FAILED=0
fail() {
    echo "FAIL: $*"
    FAILED=1
}

# The palettes, each with its own marker, before the sandbox starts: Flatpak
# only shares the folders that exist by then.
PALETTES=(
    ".local/state/omarchy/current/theme/colors.toml"
    ".cache/matugen/colors.json"
    ".config/matugen/colors.json"
    ".cache/wal/colors.json"
    ".cache/wallust/colors.json"
    ".config/wallust/colors.json"
)
for palette in "${PALETTES[@]}"; do
    mkdir -p "$HOME/$(dirname "$palette")"
    echo "marker-one $palette" > "$HOME/$palette"
done

echo "== Installing $(basename "$BUNDLE") into a throwaway home"
flatpak install --user --noninteractive --assumeyes "$BUNDLE"
echo "== Permissions of the installed app"
PERMISSIONS="$(flatpak info --user --show-permissions "$APP_ID")"
echo "$PERMISSIONS"
# The login is kept in the app's own keyring file, opened with a key from the
# Secret portal. With the desktop's keyring in reach as well, a Flatpak Canto
# could take the login a Canto installed outside the sandbox filed there.
if grep -q '^org\.freedesktop\.secrets=' <<<"$PERMISSIONS"; then
    fail "the sandbox can talk to the desktop's keyring (org.freedesktop.secrets): the login of a Canto installed outside it is in reach"
else
    echo "OK: the sandbox cannot talk to the desktop's keyring"
fi

# What runs inside the sandbox. It reports one KEY=VALUE per line, tells the
# host it is up through the shared bridge folder, waits for the host to swap
# Omarchy's theme folder, then reads that palette again.
# shellcheck disable=SC2016  # expanded inside the sandbox, not here
PROBE='
bridge="$XDG_RUNTIME_DIR/canto"
[ -e /.flatpak-info ] && echo "sandboxed=yes" || echo "sandboxed=no"
echo "runtime_dir=$XDG_RUNTIME_DIR"
for palette in "$@"; do
    echo "first $palette=$(cat "$HOME/$palette" 2>/dev/null || echo unreadable)"
done
if touch "$HOME/.local/state/omarchy/current/written-from-sandbox" 2>/dev/null; then
    echo "omarchy_writable=yes"
else
    echo "omarchy_writable=no"
fi
for tool in curl tar gzip xdg-open gio; do
    command -v "$tool" >/dev/null 2>&1 && echo "tool $tool=yes" || echo "tool $tool=no"
done
if mkdir -p "$XDG_DATA_HOME/canto/soloist" 2>/dev/null && touch "$XDG_DATA_HOME/canto/soloist/probe" 2>/dev/null; then
    echo "data_writable=yes"
else
    echo "data_writable=no"
fi
[ -x /app/bin/canto ] && echo "binary=yes" || echo "binary=no"
if echo "{}" > "$bridge/state.json" 2>/dev/null; then
    echo "bridge_writable=yes"
else
    echo "bridge_writable=no"
fi
touch "$bridge/ready" 2>/dev/null
tries=0
while [ ! -e "$bridge/go" ] && [ "$tries" -lt 300 ]; do
    sleep 0.1
    tries=$((tries + 1))
done
[ -e "$bridge/go" ] && echo "host_signal=yes" || echo "host_signal=no"
echo "second=$(cat "$HOME/.local/state/omarchy/current/theme/colors.toml" 2>/dev/null || echo unreadable)"
'

echo "== Running the probe inside the sandbox"
REPORT="$WORK/report.txt"
flatpak run --user --command=sh "$APP_ID" -c "$PROBE" probe "${PALETTES[@]}" > "$REPORT" 2> "$WORK/stderr.txt" &
probe_pid=$!

# Flatpak made the bridge folder (the manifests' `:create`) and the sandbox
# wrote into it: seen from the host, like a bar widget would
for _ in $(seq 1 300); do
    [[ -e "$BRIDGE/ready" ]] && break
    kill -0 "$probe_pid" 2>/dev/null || break
    sleep 0.1
done
if [[ -d "$BRIDGE" ]]; then
    echo "OK: Flatpak created $BRIDGE"
else
    fail "Flatpak did not create $BRIDGE"
fi
if [[ -e "$BRIDGE/ready" && -e "$BRIDGE/state.json" ]]; then
    echo "OK: the host sees what the sandbox wrote in the bridge folder"
else
    fail "the host does not see the sandbox's files in $BRIDGE (the widget would stay empty)"
fi

# What omarchy-theme-set does on a theme switch: a new folder takes the place
# of theme/
current="$HOME/.local/state/omarchy/current"
mkdir -p "$current/next-theme"
echo "marker-two after the switch" > "$current/next-theme/colors.toml"
rm -rf "$current/theme"
mv "$current/next-theme" "$current/theme"
mkdir -p "$BRIDGE"
touch "$BRIDGE/go"

wait "$probe_pid" || fail "the probe exited with an error"
echo "== What the sandbox reported"
sed 's/^/    /' "$REPORT"
if [[ -s "$WORK/stderr.txt" ]]; then
    echo "== stderr"
    sed 's/^/    /' "$WORK/stderr.txt"
fi

expect() {
    if grep -qxF "$1" "$REPORT"; then
        echo "OK: $2"
    else
        fail "$2 (expected the line: $1)"
    fi
}

expect "sandboxed=yes" "the probe ran inside the Flatpak sandbox"
expect "runtime_dir=$RUNTIME" "the sandbox's runtime folder is $RUNTIME"
for palette in "${PALETTES[@]}"; do
    expect "first $palette=marker-one $palette" "the sandbox reads ~/$palette"
done
expect "omarchy_writable=no" "the Omarchy folder is read-only"
[[ ! -e "$current/written-from-sandbox" ]] || fail "the sandbox wrote into the Omarchy folder"
expect "bridge_writable=yes" "the sandbox writes the Visual Bridge file"
expect "host_signal=yes" "the sandbox sees what the host puts in the bridge folder"
expect "second=marker-two after the switch" "the sandbox reads the new palette after a theme switch"
expect "data_writable=yes" "the app's own data folder is writable (the Soloist download)"
expect "binary=yes" "the canto program is in the app"
for tool in curl tar gzip; do
    expect "tool $tool=yes" "the runtime has $tool (the Soloist download)"
done
# The login opens Spotify's page in the browser through the first launcher
# the `open` crate finds; inside a sandbox both of these go through the portal
if grep -qxE 'tool (xdg-open|gio)=yes' "$REPORT"; then
    echo "OK: the runtime has a program that opens links (the login page)"
else
    fail "the runtime has neither xdg-open nor gio: the login page would not open"
fi

if [[ "$FAILED" -ne 0 ]]; then
    echo "Flatpak sandbox check FAILED"
    exit 1
fi
echo "Flatpak sandbox check OK"
