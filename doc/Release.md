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
- Running `canto-releases` by hand builds both Flatpaks and publishes nothing.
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
