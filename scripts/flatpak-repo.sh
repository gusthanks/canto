#!/usr/bin/env bash
set -euo pipefail

# Build the static site of Canto's own Flatpak repository from the bundles of
# a release: the folder a web server (GitHub Pages) serves so that an
# installed Canto updates by itself, like an app from Flathub.
#
# Usage: flatpak-repo.sh OUT_DIR BASE_URL BUNDLE.flatpak [BUNDLE.flatpak ...]
#
#   OUT_DIR   a new or empty folder; it gets repo/ (the OSTree repository),
#             canto.flatpakref (what a user installs from), canto.flatpakrepo
#             (the remote alone) and index.html
#   BASE_URL  where OUT_DIR will be served, such as
#             https://gusthanks.github.io/canto
#   BUNDLE    one bundle per architecture, as canto-releases builds them
#
# It publishes nothing: it only writes OUT_DIR. The repository holds the given
# bundles and no history, so it stays the size of one release; an installed
# Canto still updates, because Flatpak only needs the newest commit.
#
# Signing is optional. With CANTO_REPO_GPG_KEY set to the id of a secret key
# in the keyring (GNUPGHOME is honoured), every commit and the summary are
# signed and the public key goes into the two files users install from.
# Without it the repository is unsigned and those files say so: the download
# is then protected by HTTPS alone, as the bundles of a GitHub release are.
# The secret key never comes near this script's output or its log.

APP_ID="io.github.gusthanks.Canto"
TITLE="Canto"
HOMEPAGE="https://github.com/gusthanks/canto"
RUNTIME_REPO="https://dl.flathub.org/repo/flathub.flatpakrepo"

die() {
    echo "ERROR: $*" >&2
    exit 1
}

[[ $# -ge 3 ]] || die "usage: flatpak-repo.sh OUT_DIR BASE_URL BUNDLE.flatpak [BUNDLE.flatpak ...]"
OUT="$1"
BASE_URL="${2%/}"
shift 2
[[ "$BASE_URL" == https://* || "$BASE_URL" == file:///* ]] \
    || die "BASE_URL must start with https:// (or file:/// for a test): $BASE_URL"
for tool in flatpak ostree; do
    command -v "$tool" >/dev/null || die "$tool not found"
done
for bundle in "$@"; do
    [[ -f "$bundle" ]] || die "$bundle not found"
done
if [[ -e "$OUT" ]]; then
    [[ -d "$OUT" ]] || die "$OUT exists and is not a folder"
    [[ -z "$(ls -A "$OUT")" ]] || die "$OUT is not empty: give a new folder"
fi
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
REPO="$OUT/repo"

SIGN=()
KEY="${CANTO_REPO_GPG_KEY:-}"
if [[ -n "$KEY" ]]; then
    command -v gpg >/dev/null || die "CANTO_REPO_GPG_KEY is set and gpg is not found"
    gpg --batch --list-secret-keys "$KEY" >/dev/null 2>&1 \
        || die "no secret key $KEY in the keyring"
    SIGN=(--gpg-sign="$KEY")
    if [[ -n "${GNUPGHOME:-}" ]]; then
        SIGN+=(--gpg-homedir="$GNUPGHOME")
    fi
    echo "== Signing with key $KEY"
else
    echo "== No CANTO_REPO_GPG_KEY: the repository will be unsigned"
fi

ostree init --mode=archive-z2 --repo="$REPO"
for bundle in "$@"; do
    echo "== Importing $(basename "$bundle")"
    flatpak build-import-bundle "${SIGN[@]}" "$REPO" "$bundle"
done

# One branch for every architecture, read from what the bundles carried
mapfile -t REFS < <(ostree refs --repo="$REPO" | grep "^app/$APP_ID/" | sort)
[[ ${#REFS[@]} -ge 1 ]] || die "no bundle carried $APP_ID"
BRANCH="${REFS[0]##*/}"
for ref in "${REFS[@]}"; do
    [[ "${ref##*/}" == "$BRANCH" ]] || die "the bundles carry different branches: ${REFS[*]}"
done
[[ ${#REFS[@]} -eq $# ]] || die "$# bundles gave ${#REFS[@]} refs (two bundles of one architecture?): ${REFS[*]}"

echo "== Writing the summary, the app list and the first-install deltas"
flatpak build-update-repo \
    --title="$TITLE" \
    --comment="Canto, a native Spotify client with synced lyrics" \
    --homepage="$HOMEPAGE" \
    --default-branch="$BRANCH" \
    --generate-static-deltas \
    --prune \
    "${SIGN[@]}" \
    "$REPO"

GPG_LINE=""
if [[ -n "$KEY" ]]; then
    GPG_LINE="GPGKey=$(gpg --batch --export "$KEY" | base64 --wrap=0)"
fi

{
    echo "[Flatpak Ref]"
    echo "Name=$APP_ID"
    echo "Branch=$BRANCH"
    echo "Title=$TITLE"
    echo "Homepage=$HOMEPAGE"
    echo "Url=$BASE_URL/repo/"
    echo "IsRuntime=false"
    echo "SuggestRemoteName=canto"
    echo "RuntimeRepo=$RUNTIME_REPO"
    [[ -z "$GPG_LINE" ]] || echo "$GPG_LINE"
} > "$OUT/canto.flatpakref"

{
    echo "[Flatpak Repo]"
    echo "Title=$TITLE"
    echo "Homepage=$HOMEPAGE"
    echo "Url=$BASE_URL/repo/"
    echo "DefaultBranch=$BRANCH"
    [[ -z "$GPG_LINE" ]] || echo "$GPG_LINE"
} > "$OUT/canto.flatpakrepo"

cat > "$OUT/index.html" <<EOF
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Canto: Flatpak repository</title>
<body style="font-family: sans-serif; max-width: 40rem; margin: 3rem auto; padding: 0 1rem; line-height: 1.5">
<h1>Canto</h1>
<p>This is the Flatpak repository of <a href="$HOMEPAGE">Canto</a>. Installed from here, Canto updates with the rest of your apps.</p>
<p>Open <a href="canto.flatpakref">canto.flatpakref</a> with your app store, or run:</p>
<pre>flatpak install --user $BASE_URL/canto.flatpakref</pre>
<p lang="pt-BR">Este é o repositório Flatpak do Canto. Instalado daqui, o Canto se atualiza junto com os outros apps. Abra o arquivo acima com a loja de apps ou rode o comando.</p>
</body>
</html>
EOF
# GitHub Pages must serve the repository's files as they are
touch "$OUT/.nojekyll"

echo "== Done: $OUT"
for ref in "${REFS[@]}"; do
    echo "    $ref $(ostree rev-parse --repo="$REPO" "$ref")"
done
echo "    $(du -sh "$OUT" | cut -f1) in all, $([[ -n "$KEY" ]] && echo signed || echo unsigned)"
