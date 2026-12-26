#!/usr/bin/env bash
set -euo pipefail

# See Canto update itself on this desktop, with nothing published: the banner,
# the system's "Update Canto?" dialog, and Canto closing and coming back.
# scripts/checks/check-flatpak-update.sh proves the same path on a hidden
# display; this one is for looking at it.
#
# Usage: scripts/dev/try-update.sh BUNDLE.flatpak
#        scripts/dev/try-update.sh --undo
#
# With a bundle (a canto-x86_64.flatpak from a run of canto-tests or from a
# release that has the update banner):
# 1. the bundle becomes a Flatpak repository under the cache folder, and Canto
#    is installed from it for this user. A Canto already installed for this
#    user is replaced; its settings, login and data stay;
# 2. Flatpak's portal is restarted to look for updates every 10 seconds (it
#    is 30 minutes otherwise) until this script ends;
# 3. Canto opens, and a second commit of the same app is put in the
#    repository: the banner shows within about half a minute. What happens next
#    is yours to click.
# Press Enter in the terminal when done: the portal goes back to normal.
#
# --undo removes the repository and its remote. Canto stays installed; install
# it again from wherever it should come from (a release, the real repository).
#
# Needs flatpak, ostree and gdbus. Nothing here needs root or a network.

APP_ID="io.github.gusthanks.Canto"
REMOTE="canto-try-update"
PORTAL_NAME="org.freedesktop.portal.Flatpak"
STATE="${XDG_CACHE_HOME:-$HOME/.cache}/canto-try-update"
REPO="$STATE/repo"
POLL_SECONDS=10

die() {
    echo "try-update: $*" >&2
    exit 1
}

canto_running() {
    gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
        --method org.freedesktop.DBus.NameHasOwner "$APP_ID" 2> /dev/null | grep -q true
}

for tool in flatpak ostree gdbus; do
    command -v "$tool" > /dev/null || die "$tool not found"
done

if [[ "${1:-}" == --undo ]]; then
    flatpak --user remote-delete --force "$REMOTE" 2> /dev/null \
        && echo "Removed the remote $REMOTE." || echo "No remote $REMOTE."
    rm -rf "$STATE"
    echo "Canto itself was left installed. Install it again from a release or from its repository."
    exit 0
fi

[[ $# -eq 1 ]] || { sed -n '4,/^$/{ s/^# \{0,1\}//; p }' "$0"; exit 2; }
BUNDLE="$1"
[[ -f "$BUNDLE" ]] || die "$BUNDLE not found"
canto_running && die "Canto is running: quit it first (Ctrl+Q)"
portal="$(sed -n 's/^Exec=\([^ ]*\).*/\1/p' \
    "/usr/share/dbus-1/services/$PORTAL_NAME.service" 2> /dev/null || true)"
[[ -x "$portal" ]] || die "Flatpak's portal is not installed ($PORTAL_NAME.service)"

echo "== A repository with the bundle's Canto, in $REPO"
rm -rf "$STATE"
mkdir -p "$STATE"
ostree init --mode=archive-z2 --repo="$REPO"
flatpak build-import-bundle "$REPO" "$BUNDLE"
ref="$(ostree refs --repo="$REPO" | grep "^app/$APP_ID/" | head -1)"
[[ -n "$ref" ]] || die "the bundle carries no $APP_ID"
flatpak build-update-repo "$REPO" > /dev/null
flatpak --user remote-delete --force "$REMOTE" > /dev/null 2>&1 || true
flatpak --user remote-add --no-gpg-verify "$REMOTE" "file://$REPO"
echo "== Installing Canto from it (replaces this user's Canto, keeps its data)"
flatpak --user install --noninteractive --assumeyes --reinstall "$REMOTE" "$APP_ID"

echo "== Flatpak's portal, looking for updates every $POLL_SECONDS s while this runs"
"$portal" --replace --poll-timeout="$POLL_SECONDS" > "$STATE/portal.log" 2>&1 &
portal_pid=$!
canto_pid=""
cleanup() {
    # The next request starts the normal portal again
    kill "$portal_pid" 2> /dev/null || true
}
trap cleanup EXIT
gdbus wait --session --timeout 30 "$PORTAL_NAME" || die "the portal did not start (see $STATE/portal.log)"

echo "== Opening Canto"
flatpak run "$APP_ID" > "$STATE/canto.log" 2>&1 &
canto_pid=$!
for _ in $(seq 1 120); do
    canto_running && break
    kill -0 "$canto_pid" 2> /dev/null || die "Canto ended (see $STATE/canto.log)"
    sleep 1
done
canto_running || die "Canto did not come up (see $STATE/canto.log)"
# Its update monitor is asked for as the window starts
sleep 3

echo "== Publishing a second commit of the same Canto in the repository"
flatpak build-commit-from --force --no-update-summary --subject="try-update" \
    --src-ref="$ref" "$REPO" "$ref" > /dev/null
flatpak build-update-repo "$REPO" > /dev/null

cat << TEXT

Within about half a minute Canto shows a banner under its top bar:
"A new version of Canto is available." with "Update and Restart".
Press the button. The first time, the system asks whether Canto may update
itself. Canto then closes and opens again, with the track that was open
paused where it was.

Press Enter here when you are done.
TEXT
read -r _ || true
echo "Done. To remove the test repository: scripts/dev/try-update.sh --undo"
