#!/usr/bin/env bash
# Opens the installed Canto on a headless X display, with a folder of generated music
# as its source (the mode in which the window opens with no login), leaves it idle,
# measures it, takes screenshots of a few pages and quits it.
#
# Usage: scripts/perf/open-idle.sh OUT_DIR
#   OUT_DIR  a new or empty folder. It gets numbers.json, idle.md (the report of
#            measure-resources.py), the screenshots, sheet.jpg (all of them, small)
#            and the app's logs.
#
# Needs canto installed (ninja install: the app loads its resources and its settings
# schema from the install prefix), and Xvfb, xdotool, ImageMagick, sox with FLAC,
# metaflac, dbus-run-session and python3.
# Nothing here touches a desktop session: the app gets its own HOME and XDG folders,
# settings file, X display and D-Bus session. It draws with GTK's cairo renderer, so
# the numbers do not depend on a graphics driver; they compare runs of this script,
# not Canto with another app.
# Exit code: 1 when the app does not open, dies on the way, or does not quit when asked.
set -euo pipefail

APP_ID="io.github.gusthanks.Canto"
SETTLE_SECONDS="${CANTO_SETTLE_SECONDS:-50}"
IDLE_SECONDS="${CANTO_IDLE_SECONDS:-60}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

fail() {
    echo "OPEN-FAIL: $*" >&2
    exit 1
}

# Six artists with two albums of eight short tones each, tagged, with a cover per album
make_music() {
    local root="$1" artist album track dir file n=0
    local colors=("#c0392b-#2c3e50" "#2980b9-#6dd5fa" "#16a085-#f4d03f" "#8e44ad-#3498db"
        "#d35400-#f39c12" "#27ae60-#2c3e50" "#e74c3c-#f1c40f" "#34495e-#95a5a6"
        "#1abc9c-#2980b9" "#9b59b6-#e74c3c" "#f39c12-#c0392b" "#2c3e50-#4ca1af")
    for artist in 1 2 3 4 5 6; do
        for album in 1 2; do
            dir="$root/Sample Artist $artist/Sample Album $artist.$album"
            mkdir -p "$dir"
            magick -size 300x300 "gradient:${colors[$n]}" "$dir/cover.png"
            n=$((n + 1))
            for track in 1 2 3 4 5 6 7 8; do
                file="$dir/$(printf '%02d' "$track").flac"
                sox -q -n -r 44100 -c 2 "$file" synth 2 sine $((180 + 40 * track))
                metaflac \
                    --set-tag="TITLE=Sample Track $track" \
                    --set-tag="ARTIST=Sample Artist $artist" \
                    --set-tag="ALBUM=Sample Album $artist.$album" \
                    --set-tag="TRACKNUMBER=$track" \
                    --set-tag="DATE=$((2010 + n))" \
                    "$file"
            done
        done
    done
}

# The first 16 hex digits of a SHA-256: how the local library names its entries
short_hash() {
    printf '%s' "$1" | sha256sum | cut -c1-16
}

# An action of the application, with its parameter as GVariant text if it takes one.
# Over D-Bus: gapplication refuses the names with an underscore.
app_action() {
    local parameter="[]"
    [[ $# -gt 1 ]] && parameter="[<$2>]"
    gdbus call --session --dest "$APP_ID" --object-path "/io/github/gusthanks/Canto" \
        --method org.gtk.Actions.Activate "$1" "$parameter" '{}' > /dev/null
}

# A window action, over D-Bus. A page the app no longer has is a note, not a failure.
window_action() {
    gdbus call --session --dest "$APP_ID" --object-path "/io/github/gusthanks/Canto/window/1" \
        --method org.gtk.Actions.Activate "$1" '[]' '{}' > /dev/null \
        || echo "note: window action $1 did not run"
}

main_thread_wakeups() {
    awk '{ print $3 }' "/proc/$1/task/$1/schedstat"
}

written_bytes() {
    awk '/^write_bytes/ { print $2 }' "/proc/$1/io"
}

# Runs inside the private D-Bus session
inside() {
    local out="$1" music="$2"
    local pid window="" started shown wake_before wake_after idle_from idle_to

    started=$(date +%s.%N)
    canto > "$out/canto-output.log" 2>&1 &
    pid=$!
    for _ in $(seq 1 180); do
        kill -0 "$pid" 2> /dev/null || fail "canto ended before it showed a window (see canto-output.log)"
        window=$(xdotool search --onlyvisible --pid "$pid" 2> /dev/null | head -1 || true)
        [[ -n "$window" ]] && break
        sleep 0.5
    done
    [[ -n "$window" ]] || fail "no window after 90 s"
    shown=$(date +%s.%N)
    echo "Window $window shown"

    shoot() {
        sleep "${2:-3}"
        kill -0 "$pid" 2> /dev/null || fail "canto died before the screenshot $1"
        import -window root "$out/$1.png"
    }

    # At rest: let the start-up work end, then measure
    sleep "$SETTLE_SECONDS"
    kill -0 "$pid" 2> /dev/null || fail "canto died while idle"
    wake_before=$(main_thread_wakeups "$pid")
    idle_from=$(date +%s.%N)
    python3 -I "$HERE/measure-resources.py" --compare none -d "$IDLE_SECONDS" \
        -o "$out/idle.md" --json "$out/idle.json" 2> /dev/null
    [[ -s "$out/idle.json" ]] || fail "measure-resources.py gave no numbers"
    idle_to=$(date +%s.%N)
    wake_after=$(main_thread_wakeups "$pid")
    shoot 01-albums 0

    # A short walk through the app, for the screenshots and for what it writes
    app_action nav_artists
    shoot 02-artists
    # A second canto hands the link to the one that runs, and ends
    timeout 20 canto "spotify:album:loc_a_$(short_hash "sample artist 1::sample album 1.1")" \
        || echo "note: the album link was not taken"
    shoot 03-album
    window_action show-queue
    shoot 04-side-panel
    app_action resize_window "(700, 720)"
    shoot 05-narrow
    app_action resize_window "(1200, 720)"
    window_action show-queue
    app_action nav_albums
    app_action search
    # No window manager here: the keys go to the window that has the X focus
    xdotool windowfocus "$window" || echo "note: could not focus the window"
    sleep 1
    xdotool type --delay 80 "sample album" || echo "note: could not type the search"
    shoot 06-search 5
    window_action preferences
    shoot 07-preferences

    local log="$XDG_STATE_HOME/canto/canto.log" log_bytes=0 written
    [[ -f "$log" ]] && log_bytes=$(stat -c %s "$log")
    written=$(written_bytes "$pid")

    app_action quit
    for _ in $(seq 1 40); do
        kill -0 "$pid" 2> /dev/null || break
        sleep 0.5
    done
    if kill -0 "$pid" 2> /dev/null; then
        kill "$pid"
        fail "canto did not quit when asked"
    fi
    cp "$log" "$out/canto.log" 2> /dev/null || true

    python3 -I - "$out" "$started" "$shown" "$idle_from" "$idle_to" "$wake_before" "$wake_after" \
        "$log_bytes" "$written" "$(find "$music" -name '*.flac' | wc -l)" << 'PY'
import json
import sys

out, started, shown, idle_from, idle_to, wake_before, wake_after, log_bytes, written, tracks = sys.argv[1:]
with open(f"{out}/idle.json") as f:
    idle = json.load(f)
numbers = {
    "tracks_in_library": int(tracks),
    "seconds_to_window": round(float(shown) - float(started), 2),
    "idle_seconds": round(float(idle_to) - float(idle_from), 1),
    "idle_cpu_percent": idle["cpu_avg"],
    "idle_wakeups_per_second": idle["wakeups_avg"],
    "idle_main_thread_wakeups_per_second": round(
        (int(wake_after) - int(wake_before)) / (float(idle_to) - float(idle_from)), 1
    ),
    "idle_memory_mb": idle["mem_avg"],
    "threads": idle["threads"],
    "session_log_bytes_after_walk": int(log_bytes),
    "disk_written_bytes_after_walk": int(written),
}
with open(f"{out}/numbers.json", "w") as f:
    json.dump(numbers, f, indent=2)
    f.write("\n")
print(json.dumps(numbers, indent=2))
PY
}

if [[ "${1:-}" == --inside ]]; then
    inside "$2" "$3"
    exit 0
fi

[[ $# -eq 1 ]] || { sed -n '2,/^set /{ /^set /d; s/^# \{0,1\}//; p }' "$0"; exit 2; }
mkdir -p "$1"
[[ -z "$(ls -A "$1")" ]] || fail "$1 is not empty"
out="$(cd "$1" && pwd)"
command -v canto > /dev/null || fail "canto is not installed (ninja install)"

work="$(mktemp -d "${TMPDIR:-/tmp}/canto-open.XXXXXX")"
xvfb_pid=""
cleanup() {
    [[ -n "$xvfb_pid" ]] && kill "$xvfb_pid" 2> /dev/null
    rm -rf "$work"
    return 0
}
trap cleanup EXIT

echo "Making the sample music"
make_music "$work/music"

export HOME="$work/home"
export XDG_CONFIG_HOME="$HOME/.config" XDG_DATA_HOME="$HOME/.local/share"
export XDG_CACHE_HOME="$HOME/.cache" XDG_STATE_HOME="$HOME/.local/state"
export XDG_RUNTIME_DIR="$work/runtime"
mkdir -p "$XDG_CONFIG_HOME/glib-2.0/settings" "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$XDG_STATE_HOME"
mkdir -m 700 "$XDG_RUNTIME_DIR"
cat > "$XDG_CONFIG_HOME/glib-2.0/settings/keyfile" << SETTINGS
[io/github/gusthanks/Canto]
music-source='local'
local-music-folders=['$work/music']
migrated-from-riff=true
SETTINGS

display=""
for n in $(seq 90 99); do
    Xvfb ":$n" -screen 0 1280x800x24 -nolisten tcp > "$out/xvfb.log" 2>&1 &
    xvfb_pid=$!
    sleep 2
    if kill -0 "$xvfb_pid" 2> /dev/null; then
        display=":$n"
        break
    fi
    xvfb_pid=""
done
[[ -n "$display" ]] || fail "no free X display between :90 and :99"

env -u WAYLAND_DISPLAY DISPLAY="$display" GDK_BACKEND=x11 GSK_RENDERER=cairo \
    GDK_DEBUG=no-portals GIO_USE_VFS=local GSETTINGS_BACKEND=keyfile \
    XDG_DATA_DIRS="/usr/local/share:/usr/share" \
    dbus-run-session -- "$0" --inside "$out" "$work/music"

# Every screenshot on one small sheet, for a quick look
magick montage "$out"/0*.png -tile 3x -geometry 640x+6+6 -background "#222222" \
    -quality 70 "$out/sheet.jpg"
echo "OPEN-OK: $(find "$out" -name '0*.png' | wc -l) screenshots, numbers in $out/numbers.json"
