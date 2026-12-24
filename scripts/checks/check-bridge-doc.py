#!/usr/bin/env python3
"""Check that doc/VisualBridge.md still describes what Canto writes and serves.

Bar widgets (Canto Now Playing for Omarchy and others) are built from that
document: its JSON example and its D-Bus block are the contract. This check
fails when the code and the document drift apart:

  fields   the keys of the JSON example (the frame, `track`, `audio`, `theme`)
           are exactly the keys `VisualBridgeState::to_json_value` writes in
           src/app/components/visual_bridge.rs, and the Fields table has one
           row per top-level key
  version  the example's `app` and `version` are the ones the code sets
  D-Bus    the bus name, object path, interface and method of the "Liking the
           playing track" block exist in src/dbus/

It reads the Rust source as text (no build needed), so it follows the way
that function is written today: `serde_json::json!({ "key": value, ... })`
literals. If the function is rewritten in another style, update this check
in the same commit.

Renaming or removing a field breaks every widget in use: add fields instead,
or raise `version` and say so in the document.

Usage: check-bridge-doc.py [--root DIR]   exits 1 on any difference.
Needs only Python 3.
"""

import argparse
import json
import os
import re
import sys

DOC = "doc/VisualBridge.md"
SOURCE = "src/app/components/visual_bridge.rs"
DBUS_MOD = "src/dbus/mod.rs"
DBUS_MPRIS = "src/dbus/mpris.rs"


class Problem(Exception):
    pass


def read(root, rel):
    try:
        with open(os.path.join(root, rel), encoding="utf-8") as handle:
            return handle.read()
    except OSError as error:
        raise Problem(f"{rel}: cannot read ({error.strerror})")


def key_tree(value):
    """A JSON value as nested dicts of keys; anything but an object is a leaf."""
    if isinstance(value, dict):
        return {key: key_tree(inner) for key, inner in value.items()}
    return None


def skip_space(text, pos):
    while pos < len(text) and text[pos].isspace():
        pos += 1
    return pos


def parse_object(text, pos):
    """Parse a json!-style object that starts at text[pos] == '{'.

    Returns (keys, end): keys maps each key to a nested dict, or to the
    source text of its value expression; end is the index after the '}'."""
    assert text[pos] == "{"
    pos += 1
    keys = {}
    while True:
        pos = skip_space(text, pos)
        if text[pos] == "}":
            return keys, pos + 1
        match = re.compile(r'"([^"\\]+)"\s*:').match(text, pos)
        if not match:
            raise Problem(f"{SOURCE}: cannot read the json! literal near: {text[pos:pos + 40]!r}")
        key = match.group(1)
        pos = skip_space(text, match.end())
        if text[pos] == "{":
            keys[key], pos = parse_object(text, pos)
        else:
            start = pos
            depth = 0
            while True:
                char = text[pos]
                if char == '"':
                    pos = re.compile(r'"(?:[^"\\]|\\.)*"').match(text, pos).end()
                    continue
                if char in "([{":
                    depth += 1
                elif char in ")]}":
                    if depth == 0:
                        break
                    depth -= 1
                elif char == "," and depth == 0:
                    break
                pos += 1
            keys[key] = text[start:pos].strip()
        pos = skip_space(text, pos)
        if text[pos] == ",":
            pos += 1


def code_tree(source):
    start = source.find("fn to_json_value")
    if start < 0:
        raise Problem(f"{SOURCE}: to_json_value not found")
    # The function ends at the first line that closes a 4-space block
    end = source.find("\n    }\n", start)
    body = source[start:end if end > 0 else len(source)]

    named = {}
    frame = None
    last_end = 0
    for match in re.finditer(r"json!\(\s*\{", body):
        if match.start() < last_end:
            continue
        # A literal bound with `let` since the previous one (the track) is a
        # part; the one with no binding is the frame the function returns
        lets = re.findall(r"\blet\s+(\w+)\s*=", body[last_end:match.start()])
        keys, last_end = parse_object(body, match.end() - 1)
        if lets:
            named[lets[-1]] = keys
        else:
            frame = keys
    if frame is None:
        raise Problem(f"{SOURCE}: no json! literal is returned from to_json_value")

    def resolve(keys):
        tree = {}
        for key, value in keys.items():
            if isinstance(value, dict):
                tree[key] = resolve(value)
            elif value in named:
                tree[key] = resolve(named[value])
            else:
                tree[key] = None
        return tree

    return resolve(frame)


def compare(doc, code, where, found):
    for key in doc:
        if key not in code:
            found.append(f"{where}`{key}` is in the document's example, but the code does not write it")
    for key in code:
        if key not in doc:
            found.append(f"{where}`{key}` is written by the code, but the document's example lacks it")
    for key in doc:
        if key in code and (doc[key] is None) != (code[key] is None):
            found.append(f"{where}`{key}` is an object on one side and a plain value on the other")
        elif key in code and doc[key] is not None:
            compare(doc[key], code[key], f"{where}{key}.", found)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
    root = os.path.abspath(parser.parse_args().root)

    found = []
    try:
        doc = read(root, DOC)
        source = read(root, SOURCE)
        dbus_mod = read(root, DBUS_MOD)
        dbus_mpris = read(root, DBUS_MPRIS)

        block = re.search(r"```json\n(.*?)\n```", doc, re.S)
        if not block:
            raise Problem(f"{DOC}: no ```json example found")
        try:
            example = json.loads(block.group(1))
        except ValueError as error:
            raise Problem(f"{DOC}: the JSON example does not parse ({error})")

        compare(key_tree(example), code_tree(source), "", found)

        rows = set(re.findall(r"^\| `([a-z_]+)` \|", doc, re.M))
        for key in example:
            if key not in rows:
                found.append(f"{DOC}: the Fields table has no row for `{key}`")
        for key in sorted(rows - set(example)):
            found.append(f"{DOC}: the Fields table has a row for `{key}`, which the example lacks")

        shipped = source.split("#[cfg(test)]")[0]
        versions = set(re.findall(r"\bversion:\s*(\d+)\s*,", shipped))
        if versions != {str(example.get("version"))}:
            found.append(
                f"the document's example says version {example.get('version')}, "
                f"the code sets {', '.join(sorted(versions)) or 'none'}"
            )
        apps = set(re.findall(r'\bapp:\s*"([^"]*)"\s*,', shipped))
        if apps != {example.get("app")}:
            found.append(f"the document's example says app {example.get('app')!r}, the code sets {sorted(apps)}")

        def dbus_value(label):
            match = re.search(r"^" + label + r"\s+(\S+)\s*$", doc, re.M)
            if not match:
                raise Problem(f"{DOC}: the D-Bus block has no '{label}' line")
            return match.group(1)

        bus = dbus_value("bus name")
        path = dbus_value("object")
        interface = dbus_value("interface")
        method = dbus_value("method").rstrip("()")
        if f'request_name("{bus}")' not in dbus_mod:
            found.append(f"{DBUS_MOD} does not request the bus name {bus}")
        if f'.at("{path}"' not in dbus_mod:
            found.append(f"{DBUS_MOD} serves nothing at {path}")
        marker = f'#[interface(interface = "{interface}")]'
        if marker not in dbus_mpris:
            found.append(f"{DBUS_MPRIS} has no interface {interface}")
        else:
            snake = re.sub(r"(?<!^)([A-Z])", r"_\1", method).lower()
            impl = dbus_mpris.split(marker, 1)[1].split("#[interface(", 1)[0]
            if not re.search(r"\bfn\s+" + re.escape(snake) + r"\s*\(", impl):
                found.append(f"{DBUS_MPRIS}: {interface} has no method {method} (fn {snake})")
    except Problem as problem:
        found.append(str(problem))

    if found:
        for line in found:
            print(f"bridge contract: {line}", file=sys.stderr)
        print(f"{DOC} and the code must describe the same Visual Bridge (see this script's header).", file=sys.stderr)
        return 1
    print(f"Visual Bridge: {DOC} matches the code (version {example['version']}, {len(example)} fields, D-Bus {interface}.{method}).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
