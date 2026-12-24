# Cutting a Release

A release is a version tag on `main`. Pushing the tag starts the
`canto-releases` workflow (`.github/workflows/canto-releases.yml`), which builds
the Flatpak bundles for x86_64 and aarch64 and publishes a GitHub release with
them. The tag is the bare version (`0.2.0`, never `v0.2.0`): the workflow only
starts on tags that begin with digits.

The workflow first checks that the tag is the version the files carry, and
builds nothing when it is not.

Nothing else publishes a release:

- A push to `main` or to a working branch, and a pull request, run
  `canto-quality` and `canto-tests` (which also builds a Flatpak) and publish
  nothing. See "On GitHub" in [`Testing.md`](Testing.md).
- Running `canto-releases` by hand builds both Flatpaks and the update
  repository of section 6, and publishes nothing.
- Running `canto-snapshots` by hand publishes a pre-release named
  `snapshot-N`, never a release.

## 1. Bump the version

The version lives in six files. One command writes all of them and adds the
release notes to the metainfo:

```sh
scripts/release.py bump 0.2.0 --notes "What changed, in one sentence."
```

Repeat `--notes` for a list of changes, or pass `--notes-file FILE` with one
note per line. `--date YYYY-MM-DD` sets a date other than today, and
`--dry-run` prints the diff without writing. The script edits files only: it
never commits, tags or pushes.

The six files, if you ever need to fix one by hand:

- `meson.build`: `version:` in `project()`.
- `Cargo.toml`: `version` of the `canto` package.
- `Cargo.lock`: the `canto` entry.
- `data/io.github.gusthanks.Canto.metainfo.xml`: a new `<release>` at the top
  of `<releases>`, with the version, the date and a short description of
  what changed.
- `packaging/aur/canto-player/PKGBUILD` and
  `packaging/aur/canto-player-bin/PKGBUILD`: `pkgver`, with `pkgrel` back
  at 1.

`scripts/release.py check` fails when they disagree. It is the `version` gate
of `scripts/checks/check-quality.sh`, so every `scripts/dev/round.sh` and
every push (the canto-quality workflow) runs it.

Some screenshot URLs in the metainfo are pinned to a release tag instead of
`main`. They keep working while that tag exists and need no bump; change them
only when those pictures are replaced.

## 2. Validate the metainfo

```sh
appstreamcli validate --no-net --pedantic data/io.github.gusthanks.Canto.metainfo.xml
```

`meson test` runs the same check when `appstreamcli` is installed.

## 3. Dependencies

If any dependency changed since the last release, regenerate the Flatpak cargo
sources and commit them, or the offline Flatpak build fails:

```sh
./scripts/build.sh cargo-src   # writes flatpak/cargo-sources.json
```

It needs a configured build folder (`./scripts/build.sh dev` once) and the
Python modules `aiohttp` and `toml`.

## 4. Check, commit, then tag

- Run the full check loop (`scripts/dev/round.sh`) and a full build
  (`meson compile -C build`) on the release commit.
- Commit the six files (and `flatpak/cargo-sources.json` if it changed) as
  `chore(release): 0.2.0`.
- With that commit on `main`, tag it with the version and push the tag:
  `git tag 0.2.0 && git push origin 0.2.0`. Releases come only from version
  tags. `scripts/release.py check --tag 0.2.0` confirms that the tag and the
  files agree; the release workflow runs the same check before it builds.

## 5. The AUR packages

They are not published yet. When they are, `pkgver` is already set by step 1;
the checksums and `.SRCINFO` are updated as `packaging/aur/README.md` says.

## 6. Canto's own Flatpak repository (prepared, switched off)

A bundle from a GitHub release installs once and never updates. A Flatpak
repository does: a user who installs from it gets every later release with
the rest of their apps (`flatpak update`, GNOME Software, KDE Discover).
Everything for one is in place and nothing is published:

- `scripts/flatpak-repo.sh` turns the bundles of a release into the folder a
  web server serves: the OSTree repository, a `canto.flatpakref` users install
  from, a `canto.flatpakrepo` and a small page. It holds the newest release
  only, so it stays the size of one release.
- `scripts/checks/check-flatpak-repo.sh` runs that script on stand-in bundles
  and asks Flatpak what a user's machine would see, unsigned and signed.
- The canto-releases workflow builds the repository on every run, by hand
  too, and keeps it as the artifact `flatpak-repo-site` of the run. Its last
  job would publish it to GitHub Pages and is off.

To switch it on, on GitHub, in this order:

1. Settings > Pages > Build and deployment > Source: **GitHub Actions**.
2. Settings > Secrets and variables > Actions > Variables: a repository
   variable named CANTO_FLATPAK_REPO with the value **on**.
3. Optional, recommended: a signing key (below).
4. Push the next version tag. The release is created as always, then the
   repository goes to `https://gusthanks.github.io/canto/`.

Users then install with one command, or by opening the same file in their app
store:

```sh
flatpak install --user https://gusthanks.github.io/canto/canto.flatpakref
```

To switch it off again, delete the variable: the next tag publishes the
release alone. What is already on GitHub Pages stays until it is unpublished
in Settings > Pages.

### The signing key

Unsigned, the repository is protected by HTTPS alone, like the bundles of a
release. Signed, Flatpak also refuses anything not made with the project's
key. Whoever installs while it is unsigned keeps getting updates after a key
is added, but unverified, until they add the remote again. Decide before the
first publication.

The key is made once, on a trusted machine, and its secret half goes only
into a GitHub secret named CANTO_REPO_GPG_PRIVATE_KEY (never into the
repository, an issue or a chat):

```sh
gpg --quick-generate-key "Canto Flatpak repository" ed25519 sign never
gpg --armor --export-secret-keys "Canto Flatpak repository" | gh secret set CANTO_REPO_GPG_PRIVATE_KEY --repo gusthanks/canto
```

Keep a copy of the secret key somewhere safe: without it, a new key means
every user adds the remote again.

### Not seen yet

The publishing job has never run: it cannot be tried without publishing. The
first tag with the variable on is its first run. If it fails, the release
itself is already out and unaffected; fix the job and run it again from the
tag. Nobody has installed from the published address either.
