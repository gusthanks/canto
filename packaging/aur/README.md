# AUR Packaging Templates (Not Published Yet)

These PKGBUILD templates prepare Canto for publishing to the Arch User Repository after a tagged GitHub release. `pkgver` in both follows the app version: `scripts/release.py bump` writes it with the other version files, and `scripts/release.py check` fails when it lags behind.

## Package naming

The AUR already has an unrelated EPUB reader (`canto-git`) providing `/usr/bin/canto`, and the Arch extra repository ships an RSS reader (`canto-curses` / `canto-daemon`). To avoid confusion while still installing `/usr/bin/canto`, the AUR packages are named:

- `canto-player`: builds from the release source tarball (`conflicts=('canto-git')`).
- `canto-player-bin`: installs a prebuilt `x86_64` release archive (`provides=('canto-player')`, `conflicts=('canto-player' 'canto-git')`).
  Not usable yet: the release workflow publishes only the Flatpak bundles, not the `canto-<ver>-x86_64.tar.gz` archive this package downloads. Publish `canto-player` first.

## Before publishing a release to the AUR

1. Merge work into `main`, tag the release commit cleanly (`git tag <ver> && git push origin <ver>` — never push legacy tags).
2. Set the maintainer email in `PKGBUILD` (it is a placeholder; `pkgver` is already set by the release script), then update checksums:
   ```sh
   updpkgsums
   ```
3. Regenerate `.SRCINFO`:
   ```sh
   makepkg --printsrcinfo > .SRCINFO
   ```
4. Verify inside a clean Arch chroot before pushing:
   ```sh
   pkgctl build
   namcap *.pkg.tar.zst
   ```
