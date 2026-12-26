#!/usr/bin/env bash
set -euo pipefail

# Check, with the built Flatpak and Flatpak's own portal, that a running Canto
# learns of a newer version, installs it when asked and comes back as that
# version: the whole path of src/app/components/app_update.rs, with nothing
# published anywhere.
#
# Usage: check-flatpak-update.sh BUNDLE.flatpak [OUT_DIR]
#
# Everything happens in a throwaway home, a private D-Bus session and an X
# display of its own:
# 1. The bundle becomes a Flatpak repository in a temporary folder and Canto
#    is installed FROM it: a bundle installed directly has nowhere to update
#    from.
# 2. Flatpak's portal starts with a 5 s poll (it is 30 min on a desktop), and
#    the permission store gets "yes" for Canto's updates: the answer a user
#    gives once in the system's "Update Canto?" dialog, which needs a desktop.
# 3. Canto opens on an empty local music folder (the source that needs no
#    login). With no update, `app.update` (the banner's button) stays off.
# 4. A second commit of the same app goes into the repository. Canto must
#    enable `app.update` by itself.
# 5. `app.update` is activated over D-Bus, as the banner's button does. A
#    Canto running the second commit must be up, and the first one gone.
# 6. A third commit is installed from outside, as the system's own tools do
#    while Canto runs. Canto must offer the restart, and the same action must
#    bring up the third commit without installing anything.
#
# OUT_DIR, when given (new or empty), keeps the logs and three screenshots
# (before, with the banner, after the restart) when a screenshot tool is there.
#
# Needs flatpak with its portal, ostree, the runtime the bundle asks for,
# xdg-permission-store (part of xdg-desktop-portal), Xvfb, dbus-run-session
# and gdbus. The canto-tests workflow's "update" job has them.
# Exit code: 1 when any step fails; the logs are printed then.

APP_ID="io.github.gusthanks.Canto"
APP_PATH="/io/github/gusthanks/Canto"
PORTAL_NAME="org.freedesktop.portal.Flatpak"
POLL_SECONDS=5

fail() {
    echo "UPDATE-FAIL: $*" >&2
    exit 1
}

# ---------------------------------------------------------------------------
# Inside the private D-Bus session
# ---------------------------------------------------------------------------

# Whether `app.update` is enabled in the running Canto: true, false, or
# nothing when no Canto answers
update_action() {
    gdbus call --session --timeout 5 --dest "$APP_ID" --object-path "$APP_PATH" \
        --method org.gtk.Actions.Describe update 2> /dev/null \
        | sed -nE 's/^\(\((true|false),.*/\1/p'
}

app_action() {
    gdbus call --session --timeout 5 --dest "$APP_ID" --object-path "$APP_PATH" \
        --method org.gtk.Actions.Activate "$1" '[]' '{}' > /dev/null
}

# The commits of the running Cantos, one per line
running_commits() {
    flatpak ps --columns=application,commit 2> /dev/null \
        | awk -v app="$APP_ID" '$1 == app { print $2 }'
}

installed_commit() {
    flatpak --user info --show-commit "$APP_ID"
}

# wait_for SECONDS WHAT COMMAND...: until the command succeeds
wait_for() {
    local seconds="$1" what="$2" waited=0
    shift 2
    until "$@"; do
        sleep 1
        waited=$((waited + 1))
        [[ "$waited" -lt "$seconds" ]] || fail "after $seconds s: $what"
    done
    echo "OK: $what (${waited} s)"
}

action_is() {
    [[ "$(update_action)" == "$1" ]]
}

# One Canto runs, and it runs this commit (flatpak ps shows the first 12
# characters)
only_running() {
    local commits
    commits="$(running_commits)"
    [[ -n "$commits" && "$commits" == "${1:0:${#commits}}" ]]
}

installed_is() {
    [[ "$(installed_commit)" == "$1" ]]
}

none_running() {
    [[ -z "$(running_commits)" ]]
}

process_gone() {
    ! kill -0 "$1" 2> /dev/null
}

portal_log_has() {
    grep -qF "$1" "$OUT/portal.log"
}

shoot() {
    if command -v import > /dev/null; then
        import -window root "$OUT/$1.png" 2> /dev/null || echo "note: no screenshot $1"
    elif command -v xwd > /dev/null; then
        xwd -root -silent > "$OUT/$1.xwd" || echo "note: no screenshot $1"
    fi
}

# A new commit of the app in the repository, with the same files
publish_commit() {
    flatpak build-commit-from --force --no-update-summary --subject="$1" \
        --src-ref="$REF" "$REPO" "$REF" > /dev/null
    flatpak build-update-repo "$REPO" > /dev/null
    ostree rev-parse --repo="$REPO" "$REF"
}

inside() {
    local first second third canto_pid portal portal_pid

    echo "== A repository with the bundle's Canto, and Canto installed from it"
    ostree init --mode=archive-z2 --repo="$REPO"
    flatpak build-import-bundle "$REPO" "$BUNDLE"
    REF="$(ostree refs --repo="$REPO" | grep "^app/$APP_ID/" | head -1)"
    [[ -n "$REF" ]] || fail "the bundle carries no $APP_ID"
    flatpak build-update-repo "$REPO" > /dev/null
    first="$(ostree rev-parse --repo="$REPO" "$REF")"
    flatpak --user remote-add --no-gpg-verify canto-check "file://$REPO"
    flatpak --user install --noninteractive --assumeyes canto-check "$APP_ID"
    [[ "$(installed_commit)" == "$first" ]] || fail "installed $(installed_commit), not $first"
    echo "OK: installed commit ${first:0:12} from the repository"

    echo "== Flatpak's portal, polling every $POLL_SECONDS s, with updates allowed for Canto"
    portal="$(sed -n 's/^Exec=\([^ ]*\).*/\1/p' \
        "/usr/share/dbus-1/services/$PORTAL_NAME.service" 2> /dev/null || true)"
    [[ -x "$portal" ]] || fail "Flatpak's portal is not installed ($PORTAL_NAME.service)"
    "$portal" --replace --no-idle-exit --verbose --poll-timeout="$POLL_SECONDS" \
        --poll-when-metered > "$OUT/portal.log" 2>&1 &
    portal_pid=$!
    gdbus wait --session --timeout 30 "$PORTAL_NAME" || fail "the portal did not start"
    # What a click on "Update" in the system's dialog stores
    flatpak permission-set flatpak updates "$APP_ID" yes \
        || fail "no permission store (xdg-permission-store, from xdg-desktop-portal)"
    flatpak permission-show "$APP_ID"

    echo "== Canto opens, with no login"
    local data="$HOME/.var/app/$APP_ID"
    mkdir -p "$data/config/glib-2.0/settings" "$data/data/music"
    cat > "$data/config/glib-2.0/settings/keyfile" << SETTINGS
[io/github/gusthanks/Canto]
music-source='local'
local-music-folders=['$data/data/music']
migrated-from-riff=true
SETTINGS
    flatpak run "$APP_ID" > "$OUT/canto-first.log" 2>&1 &
    canto_pid=$!
    wait_for 120 "Canto is on the session bus" action_is false
    wait_for 30 "the portal made an update monitor for Canto" \
        portal_log_has "created UpdateMonitor for $APP_ID"
    only_running "$first" || fail "running: $(running_commits), expected ${first:0:12}"
    sleep 3
    shoot 1-before

    echo "== No update: nothing is offered"
    wait_for 60 "the portal looked for an update" portal_log_has "Checking for updates for $APP_ID"
    sleep $((POLL_SECONDS * 2))
    action_is false || fail "app.update is enabled although nothing was published"
    echo "OK: app.update stays off"

    echo "== A second commit appears in the repository"
    second="$(publish_commit "second version")"
    [[ "$second" != "$first" ]] || fail "the second commit is the first one"
    wait_for 90 "Canto offers the update by itself (app.update is enabled)" action_is true
    sleep 2
    shoot 2-banner

    echo "== The banner's button: update and restart"
    app_action update
    wait_for 180 "the installed commit is the second one" installed_is "$second"
    wait_for 120 "one Canto runs, on the second commit ${second:0:12}" only_running "$second"
    wait_for 60 "the first Canto's process ended" process_gone "$canto_pid"
    wait_for 120 "the new Canto is on the session bus, with nothing to install" action_is false
    sleep 3
    shoot 3-after

    echo "== A third commit, installed from outside while Canto runs"
    third="$(publish_commit "third version")"
    flatpak --user update --noninteractive --assumeyes "$APP_ID" > "$OUT/outside-update.log" 2>&1 \
        || fail "flatpak update from outside failed (see outside-update.log)"
    [[ "$(installed_commit)" == "$third" ]] || fail "the outside update did not install $third"
    only_running "$second" || fail "running: $(running_commits), expected ${second:0:12}"
    wait_for 90 "Canto offers the restart (app.update is enabled)" action_is true
    app_action update
    wait_for 120 "one Canto runs, on the third commit ${third:0:12}" only_running "$third"
    wait_for 120 "the new Canto is on the session bus, with nothing to install" action_is false

    echo "== Canto quits when asked"
    app_action quit
    wait_for 30 "no Canto is left" none_running
    kill "$portal_pid" 2> /dev/null || true
}

if [[ "${1:-}" == --inside ]]; then
    BUNDLE="$2" OUT="$3" REPO="$4"
    inside
    exit 0
fi

# ---------------------------------------------------------------------------
# Outside: the throwaway home, the display and the session
# ---------------------------------------------------------------------------

[[ $# -ge 1 && $# -le 2 ]] || { sed -n '4,/^$/{ s/^# \{0,1\}//; p }' "$0"; exit 2; }
BUNDLE="$1"
[[ -f "$BUNDLE" ]] || fail "$BUNDLE not found"
BUNDLE="$(cd "$(dirname "$BUNDLE")" && pwd)/$(basename "$BUNDLE")"
for tool in flatpak ostree Xvfb dbus-run-session gdbus; do
    command -v "$tool" > /dev/null || fail "$tool not found"
done

WORK="$(mktemp -d "${TMPDIR:-/tmp}/canto-update.XXXXXX")"
if [[ $# -eq 2 ]]; then
    mkdir -p "$2"
    [[ -z "$(ls -A "$2")" ]] || fail "$2 is not empty"
    OUT="$(cd "$2" && pwd)"
else
    OUT="$WORK/out"
    mkdir -p "$OUT"
fi

# The runtime folder a login session has, where Flatpak keeps track of what
# runs. A container has none: make it.
RUNTIME="/run/user/$(id -u)"
if [[ ! -d "$RUNTIME" ]]; then
    mkdir -p "$RUNTIME" || fail "no $RUNTIME and it cannot be created"
    chmod 700 "$RUNTIME"
fi

xvfb_pid=""
cleanup() {
    local status=$?
    # Whatever is left of this run's Cantos and its portal
    flatpak kill "$APP_ID" 2> /dev/null || true
    [[ -n "$xvfb_pid" ]] && kill "$xvfb_pid" 2> /dev/null
    if [[ "$status" -ne 0 ]]; then
        for log in "$OUT"/*.log "$WORK/home/.var/app/$APP_ID/.local/state/canto/canto.log"; do
            [[ -f "$log" ]] || continue
            echo "---- $(basename "$log") (last 150 lines)"
            tail -n 150 "$log"
        done
    else
        cp "$WORK/home/.var/app/$APP_ID/.local/state/canto/canto.log" "$OUT/canto-session.log" \
            2> /dev/null || true
    fi
    rm -rf "$WORK"
    return 0
}
trap cleanup EXIT

export HOME="$WORK/home"
export XDG_RUNTIME_DIR="$RUNTIME"
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME WAYLAND_DISPLAY
mkdir -p "$HOME"

display=""
for n in $(seq 80 89); do
    Xvfb ":$n" -screen 0 1280x800x24 -nolisten tcp > "$OUT/xvfb.log" 2>&1 &
    xvfb_pid=$!
    sleep 2
    if kill -0 "$xvfb_pid" 2> /dev/null; then
        display=":$n"
        break
    fi
    xvfb_pid=""
done
[[ -n "$display" ]] || fail "no free X display between :80 and :89"

# The portal starts the new Canto from its own environment: what the first
# Canto gets here, the portal gets too
DISPLAY="$display" GDK_BACKEND=x11 GSK_RENDERER=cairo \
    dbus-run-session -- "$0" --inside "$BUNDLE" "$OUT" "$WORK/repo"

echo "Flatpak update check OK"
