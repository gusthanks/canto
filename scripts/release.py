#!/usr/bin/env python3
"""The one place that knows where Canto's version is written.

Canto's version lives in six files, and a release needs all of them to agree:

  meson.build                                   version: in project()
  Cargo.toml                                    version of the canto package
  Cargo.lock                                    the canto entry
  data/io.github.gusthanks.Canto.metainfo.xml   the first <release>
  packaging/aur/canto-player/PKGBUILD           pkgver
  packaging/aur/canto-player-bin/PKGBUILD       pkgver

Usage:
  scripts/release.py check [--tag TAG]
      Exit 1 unless the six files carry the same version. Also checks that the
      first <release> in the metainfo is the newest one, has a valid date and a
      description, and that every screenshot URL pinned to a version names a
      listed release. With --tag, the tag must be exactly that version (the
      release workflow can pass its tag name).

  scripts/release.py bump VERSION --notes TEXT [--notes TEXT ...] [--date YYYY-MM-DD]
  scripts/release.py bump VERSION --notes-file FILE [--date YYYY-MM-DD]
      Write VERSION (X.Y.Z, higher than the current one) into the six files
      and add a <release> at the top of the metainfo. One note becomes a
      paragraph, several become a list; a notes file has one note per line.
      --dry-run prints the diff and writes nothing.

bump only edits files. It never commits, tags or pushes: it ends by printing
those steps for the maintainer (see doc/Release.md).

Needs only Python 3. Run it from anywhere; it finds the repo from its own path.
"""

import argparse
import datetime
import difflib
import os
import re
import subprocess
import sys
from xml.sax.saxutils import escape

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

MESON = "meson.build"
CARGO_TOML = "Cargo.toml"
CARGO_LOCK = "Cargo.lock"
METAINFO = "data/io.github.gusthanks.Canto.metainfo.xml"
PKGBUILDS = (
    "packaging/aur/canto-player/PKGBUILD",
    "packaging/aur/canto-player-bin/PKGBUILD",
)
FILES = (MESON, CARGO_TOML, CARGO_LOCK, METAINFO) + PKGBUILDS

RE_VERSION = re.compile(r"^\d+\.\d+\.\d+$")

# One pattern per file. Group 1 is what comes before the version, group 2 the
# version itself: check reads group 2, bump replaces it.
PATTERNS = {
    MESON: re.compile(r"(project\(\s*'canto',\s*version:\s*')([^']*)"),
    # The first version key after [package], before any other table
    CARGO_TOML: re.compile(r'(^\[package\]\n(?:(?!\[)[^\n]*\n)*?version\s*=\s*")([^"]*)', re.M),
    CARGO_LOCK: re.compile(r'(^\[\[package\]\]\nname = "canto"\nversion = ")([^"]*)', re.M),
    METAINFO: re.compile(r'(<releases>\s*<release\s+version=")([^"]*)'),
}
for _pkgbuild in PKGBUILDS:
    PATTERNS[_pkgbuild] = re.compile(r"(^pkgver=)(\S*)", re.M)

RE_RELEASE = re.compile(r'<release\s+version="([^"]*)"\s+date="([^"]*)"\s*(/?)>')
RE_FIRST_RELEASE_BODY = re.compile(r"<releases>\s*<release\b[^>]*>(.*?)</release>", re.S)
RE_PINNED_SCREENSHOT = re.compile(
    r"<image>https://raw\.githubusercontent\.com/gusthanks/canto/([^/]+)/"
)
RE_PKGREL = re.compile(r"^pkgrel=\S*", re.M)


class Problem(Exception):
    pass


def read(rel):
    try:
        with open(os.path.join(ROOT, rel), encoding="utf-8") as handle:
            return handle.read()
    except OSError as error:
        raise Problem(f"{rel}: cannot read ({error.strerror})")


def version_in(rel, text):
    found = PATTERNS[rel].findall(text)
    if len(found) != 1:
        raise Problem(f"{rel}: expected one version, found {len(found)}")
    return found[0][1]


def key(version):
    return tuple(int(part) for part in version.split("."))


def valid_date(text):
    try:
        datetime.date.fromisoformat(text)
    except ValueError:
        return False
    return len(text) == 10


def problems(texts, tag=None):
    found = []
    versions = []
    for rel in FILES:
        try:
            versions.append((rel, version_in(rel, texts[rel])))
        except Problem as problem:
            found.append(str(problem))
    if found:
        return versions, found

    distinct = sorted({version for _, version in versions})
    if len(distinct) != 1:
        found.append("the files disagree: " + ", ".join(distinct))
    for rel, version in versions:
        if not RE_VERSION.match(version):
            found.append(f"{rel}: '{version}' is not X.Y.Z")

    meta = texts[METAINFO]
    releases = RE_RELEASE.findall(meta)
    listed = [version for version, _, _ in releases]
    for version, date, _ in releases:
        if not valid_date(date):
            found.append(f"{METAINFO}: release {version} has the date '{date}', not YYYY-MM-DD")
    ordered = [v for v in listed if RE_VERSION.match(v)]
    if ordered != sorted(ordered, key=key, reverse=True):
        found.append(f"{METAINFO}: the releases are not listed newest first")
    if len(set(listed)) != len(listed):
        found.append(f"{METAINFO}: a release is listed twice")
    body = RE_FIRST_RELEASE_BODY.search(meta)
    if not body or not re.search(r"<(p|li)>\s*\S", body.group(1)):
        found.append(f"{METAINFO}: the first release has no description")
    for ref in sorted(set(RE_PINNED_SCREENSHOT.findall(meta))):
        if ref != "main" and ref not in listed:
            found.append(f"{METAINFO}: a screenshot URL is pinned to '{ref}', which is not a listed release")

    if tag is not None and len(distinct) == 1 and tag != distinct[0]:
        found.append(f"the tag '{tag}' is not the version in the files ({distinct[0]})")
    return versions, found


def cmd_check(args):
    try:
        texts = {rel: read(rel) for rel in FILES}
    except Problem as problem:
        print(problem, file=sys.stderr)
        return 1
    versions, found = problems(texts, args.tag)
    width = max(len(rel) for rel in FILES)
    for rel, version in versions:
        print(f"  {rel:<{width}}  {version}")
    if found:
        for line in found:
            print(f"version check: {line}", file=sys.stderr)
        print("Fix the files by hand, or write one version everywhere with: scripts/release.py bump X.Y.Z --notes '...'", file=sys.stderr)
        return 1
    print(f"Version {versions[0][1]} in all {len(versions)} files" + (f", tag {args.tag} matches." if args.tag else "."))
    return 0


def release_entry(version, date, notes):
    lines = [f'    <release version="{version}" date="{date}">', "      <description>"]
    if len(notes) == 1:
        lines.append(f"        <p>{escape(notes[0])}</p>")
    else:
        lines.append("        <ul>")
        lines.extend(f"          <li>{escape(note)}</li>" for note in notes)
        lines.append("        </ul>")
    lines += ["      </description>", "    </release>"]
    return "\n".join(lines) + "\n"


def replace_once(rel, text, pattern, replacement):
    new, count = pattern.subn(replacement, text, count=1)
    if count != 1:
        raise Problem(f"{rel}: nothing to replace")
    return new


def tag_exists(version):
    try:
        out = subprocess.run(
            ["git", "-C", ROOT, "tag", "--list", version],
            capture_output=True, text=True, check=False,
        )
    except OSError:
        return False
    return out.returncode == 0 and out.stdout.strip() == version


def cmd_bump(args):
    version = args.version
    if not RE_VERSION.match(version):
        print(f"'{version}' is not X.Y.Z (for example 0.2.0, with no 'v').", file=sys.stderr)
        return 2
    date = args.date or datetime.date.today().isoformat()
    if not valid_date(date):
        print(f"'{date}' is not a date as YYYY-MM-DD.", file=sys.stderr)
        return 2

    notes = [note.strip() for note in (args.notes or [])]
    if args.notes_file:
        try:
            with open(args.notes_file, encoding="utf-8") as handle:
                notes += [line.strip().lstrip("-*").strip() for line in handle]
        except OSError as error:
            print(f"{args.notes_file}: cannot read ({error.strerror})", file=sys.stderr)
            return 2
    notes = [note for note in notes if note]
    if not notes:
        print("A release needs its notes: --notes 'What changed' (repeat it for a list) or --notes-file FILE.", file=sys.stderr)
        return 2

    try:
        texts = {rel: read(rel) for rel in FILES}
        versions, found = problems(texts)
        if found:
            for line in found:
                print(f"version check: {line}", file=sys.stderr)
            print("The files must agree before a bump. Fix them by hand first.", file=sys.stderr)
            return 1
        current = versions[0][1]
        if key(version) <= key(current):
            print(f"{version} is not higher than the current version, {current}.", file=sys.stderr)
            return 1
        if tag_exists(version):
            print(f"The tag {version} already exists.", file=sys.stderr)
            return 1

        new = {}
        for rel in (MESON, CARGO_TOML, CARGO_LOCK) + PKGBUILDS:
            new[rel] = replace_once(rel, texts[rel], PATTERNS[rel], lambda m: m.group(1) + version)
        for rel in PKGBUILDS:
            new[rel] = replace_once(rel, new[rel], RE_PKGREL, "pkgrel=1")
        new[METAINFO] = replace_once(
            METAINFO, texts[METAINFO], re.compile(r"(<releases>[ \t]*\n)"),
            lambda m: m.group(1) + release_entry(version, date, notes),
        )
        _, found = problems(new)
        if found:
            raise Problem("the result would not pass the check: " + "; ".join(found))
    except Problem as problem:
        print(problem, file=sys.stderr)
        return 1

    if args.dry_run:
        for rel in FILES:
            sys.stdout.writelines(difflib.unified_diff(
                texts[rel].splitlines(keepends=True), new[rel].splitlines(keepends=True),
                "a/" + rel, "b/" + rel,
            ))
        print(f"Dry run: {current} -> {version}, nothing written.")
        return 0

    for rel in FILES:
        with open(os.path.join(ROOT, rel), "w", encoding="utf-8", newline="") as handle:
            handle.write(new[rel])
    print(f"{current} -> {version} in {len(FILES)} files. Nothing was committed, tagged or pushed.")
    print("Next, as doc/Release.md says:")
    print(f"  1. Review:   git diff   (read the new <release> in {METAINFO})")
    print("  2. Validate: appstreamcli validate --no-net --pedantic " + METAINFO)
    print("  3. Check:    scripts/dev/round.sh   and   meson compile -C build")
    print("  4. Commit:   git add " + " ".join(FILES))
    print(f"               git commit -m 'chore(release): {version}'")
    print(f"  5. Tag on main, with the maintainer's OK:   git tag {version} && git push origin main {version}")
    return 0


def main():
    parser = argparse.ArgumentParser(description="Check or bump Canto's version in the six files that carry it.")
    sub = parser.add_subparsers(dest="command", required=True)
    check = sub.add_parser("check", help="exit 1 unless the six files agree")
    check.add_argument("--tag", help="also require this tag name to be the version")
    check.set_defaults(run=cmd_check)
    bump = sub.add_parser("bump", help="write a new version into the six files")
    bump.add_argument("version", help="the new version, X.Y.Z")
    bump.add_argument("--notes", action="append", help="what changed; repeat for a list")
    bump.add_argument("--notes-file", help="a file with one note per line")
    bump.add_argument("--date", help="release date, YYYY-MM-DD (default: today)")
    bump.add_argument("--dry-run", action="store_true", help="print the diff, write nothing")
    bump.set_defaults(run=cmd_bump)
    args = parser.parse_args()
    return args.run(args)


if __name__ == "__main__":
    sys.exit(main())
