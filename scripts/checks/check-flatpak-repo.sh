#!/usr/bin/env bash
set -euo pipefail

# Check scripts/flatpak-repo.sh from end to end, with no network and nothing
# published: build two stand-in bundles that carry Canto's id (one per
# architecture), turn them into a repository, and ask Flatpak itself what a
# user's machine would see there. Run twice: unsigned, then signed with a
# throwaway key made for this run only.
#
# Usage: check-flatpak-repo.sh
# Needs flatpak, ostree and gpg (the canto-flatpak workflow's container has
# them). Everything happens in a temporary folder and a throwaway home.

APP_ID="io.github.gusthanks.Canto"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="$HERE/../flatpak-repo.sh"
for tool in flatpak ostree gpg; do
    command -v "$tool" >/dev/null || { echo "ERROR: $tool not found" >&2; exit 1; }
done

WORK="$(mktemp -d)"
cleanup() {
    gpgconf --homedir "$WORK/gnupg" --kill all 2>/dev/null || true
    gpgconf --homedir "$WORK/other-gnupg" --kill all 2>/dev/null || true
    rm -rf "$WORK"
}
trap cleanup EXIT
export HOME="$WORK/home"
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME GNUPGHOME CANTO_REPO_GPG_KEY
mkdir -p "$HOME"

FAILED=0
ok() { echo "OK: $*"; }
fail() {
    echo "FAIL: $*"
    FAILED=1
}

# A stand-in bundle: Canto's id and a one-line program, enough for Flatpak to
# treat it as the app
make_bundle() {
    local arch="$1" dir="$WORK/app-$1"
    mkdir -p "$dir/files/bin" "$dir/export"
    printf '#!/bin/sh\necho stand-in for %s\n' "$arch" > "$dir/files/bin/canto"
    chmod 755 "$dir/files/bin/canto"
    cat > "$dir/metadata" <<EOF
[Application]
name=$APP_ID
runtime=org.gnome.Platform/$arch/50
sdk=org.gnome.Sdk/$arch/50
command=canto
EOF
    flatpak build-export --arch="$arch" "$WORK/source-repo" "$dir" >/dev/null
    flatpak build-bundle --arch="$arch" "$WORK/source-repo" "$WORK/canto-$arch.flatpak" "$APP_ID"
}
echo "== Building the stand-in bundles"
make_bundle x86_64
make_bundle aarch64

listed() {
    # The refs a user's Flatpak sees in a remote, one per line
    flatpak --user remote-ls --all --arch='*' --columns=ref "$1" 2>"$WORK/remote-ls.err" | sort
}

check_site() {
    local site="$1" remote="$2"
    local want="app/$APP_ID/aarch64/master
app/$APP_ID/x86_64/master"
    local got
    got="$(listed "$remote" | grep "^app/" || true)"
    if [[ "$got" == "$want" ]]; then
        ok "$remote: a user's Flatpak sees Canto for both architectures"
    else
        fail "$remote: expected both architectures, got: ${got:-nothing} ($(tr '\n' ' ' < "$WORK/remote-ls.err"))"
    fi
    for file in canto.flatpakref canto.flatpakrepo; do
        if grep -qxF "Url=file://$site/repo/" "$site/$file"; then
            ok "$remote: $file points at the repository"
        else
            fail "$remote: $file has no Url line for the repository"
        fi
    done
    if grep -qxF "Name=$APP_ID" "$site/canto.flatpakref" && grep -qxF "Branch=master" "$site/canto.flatpakref" \
        && grep -qx "RuntimeRepo=https://.*flathub.*" "$site/canto.flatpakref"; then
        ok "$remote: canto.flatpakref names the app, its branch and where the runtime comes from"
    else
        fail "$remote: canto.flatpakref lacks Name, Branch or RuntimeRepo"
    fi
    if [[ -e "$site/index.html" && -e "$site/.nojekyll" ]]; then
        ok "$remote: the page and the marker for GitHub Pages are there"
    else
        fail "$remote: index.html or .nojekyll is missing"
    fi
}

echo "== Unsigned"
"$SCRIPT" "$WORK/site-plain" "file://$WORK/site-plain" "$WORK"/canto-*.flatpak
flatpak --user remote-add --no-gpg-verify plain "file://$WORK/site-plain/repo"
check_site "$WORK/site-plain" plain
if grep -q '^GPGKey=' "$WORK/site-plain/canto.flatpakref" "$WORK/site-plain/canto.flatpakrepo"; then
    fail "the unsigned site carries a GPGKey line"
else
    ok "the unsigned site carries no key"
fi

echo "== Signed with a throwaway key"
make_key() {
    # prints the fingerprint of a new key with no passphrase in homedir $1
    mkdir -p "$1"
    chmod 700 "$1"
    gpg --homedir "$1" --batch --quiet --passphrase '' --quick-generate-key "$2" ed25519 sign never
    gpg --homedir "$1" --batch --with-colons --list-secret-keys | awk -F: '$1 == "fpr" { print $10; exit }'
}
FPR="$(make_key "$WORK/gnupg" "Canto repo check (throwaway)")"
GNUPGHOME="$WORK/gnupg" CANTO_REPO_GPG_KEY="$FPR" \
    "$SCRIPT" "$WORK/site-signed" "file://$WORK/site-signed" "$WORK"/canto-*.flatpak
# The key a user gets is the one inside the file they install from
sed -n 's/^GPGKey=//p' "$WORK/site-signed/canto.flatpakrepo" | base64 --decode > "$WORK/public.gpg"
if [[ -s "$WORK/public.gpg" ]] && cmp -s <(sed -n 's/^GPGKey=//p' "$WORK/site-signed/canto.flatpakref") \
    <(sed -n 's/^GPGKey=//p' "$WORK/site-signed/canto.flatpakrepo"); then
    ok "both files carry the same public key"
else
    fail "the signed site's files carry no key, or different ones"
fi
PACKETS="$(gpg --batch --quiet --list-packets "$WORK/public.gpg" 2>/dev/null || true)"
if grep -q 'secret key packet' <<< "$PACKETS"; then
    fail "the published key file holds a SECRET key"
elif grep -q 'public key packet' <<< "$PACKETS"; then
    ok "the published key is public only"
else
    fail "the published key file is not a key"
fi
if flatpak --user remote-add --gpg-import="$WORK/public.gpg" signed "file://$WORK/site-signed/repo" \
    2>"$WORK/signed.err"; then
    check_site "$WORK/site-signed" signed
else
    fail "a remote that trusts the published key refuses the repository: $(tr '\n' ' ' < "$WORK/signed.err")"
fi

# The signature is really checked: a remote that trusts another key must refuse
OTHER="$(make_key "$WORK/other-gnupg" "Somebody else (throwaway)")"
gpg --homedir "$WORK/other-gnupg" --batch --export "$OTHER" > "$WORK/other.gpg"
# (Flatpak may refuse when the remote is added, or when it is read)
if flatpak --user remote-add --gpg-import="$WORK/other.gpg" wrongkey "file://$WORK/site-signed/repo" \
    2>"$WORK/wrongkey.err" && [[ -n "$(listed wrongkey | grep "^app/" || true)" ]]; then
    fail "a remote that trusts another key still lists the app: the signature is not checked"
else
    ok "a remote that trusts another key refuses the repository"
fi

# And the script refuses to write over something
if "$SCRIPT" "$WORK/site-plain" "file://$WORK/site-plain" "$WORK"/canto-*.flatpak >/dev/null 2>&1; then
    fail "the script wrote into a folder that was not empty"
else
    ok "the script refuses a folder that is not empty"
fi

if [[ "$FAILED" -ne 0 ]]; then
    echo "Flatpak repository check FAILED"
    exit 1
fi
echo "Flatpak repository check OK"
