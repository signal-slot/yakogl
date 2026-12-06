#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The gate rows declared beside what they check (issue #25328).

usage: tools/check_rows.py
       tools/check_rows.py --scopes <path>...

A root integration test file, tests/<t>.rs, declares the rows of the gate
that run it in its header, one line per feature set:

    //! gate: test <feature>,<feature>,...
    //! gate: test <feature>,<feature>,... every-declared
    //! gate: test <feature>,<feature>,... also <scope>...

tools/check.sh gives each declared row the row it had when it was written
there by hand: the label `test    <features> (tests/<t>.rs)` and the command
`cargo_test --no-fail-fast --no-default-features --features <features>
--test <t>`. With `every-declared`, every #[test] of the file must run and
pass (none ignored, none compiled out): the label is `test    <features>
(tests/<t>.rs, every declared test)` and the command `every_declared_test
<t> <features>` (tests_as_declared). The row's scopes are those of its
feature set (config_scopes in check.sh: the GPU, and precompile), and a
change that reaches the target reaches the row (tools/check_tests_reach.py).
`also` names more scopes, for a row that reads more than its own files and
its GPU's (`v3d71`: the V3D 7.1 files) or that is in the local set
(`local`). So adding, changing or removing such a row edits only the test
file.

Prints one line per row, the fields separated by a tab, sorted by path and
then in the order of the file:

    test<TAB><features><TAB><t><TAB><form><TAB><also scopes, space-separated>

<form> is `plain` or `every-declared`: never empty, as a tab is a blank to
the shell's `read` and two tabs in a row would join two fields.

Refuses the tree (exit 1, every reason on stderr, nothing on stdout) when a
`gate:` line would not make the row it says:

- it is in a .rs file that is not a root tests/<t>.rs (no row reads it);
- its kind is not `test`, or it is not `test`, one feature set, an optional
  `every-declared` and an optional `also` with one or more scope names;
- a feature is not one of Cargo.toml's [features];
- the set has no `host-test`, or not exactly one GPU: one `gpu-*` feature,
  or none and one feature that turns one on (`vivante-st` turns on
  `gpu-vivante`); the row's scope is its GPU's;
- the same file declares the same feature set twice.

--scopes <path>...: the scopes a change of each path reaches, one line per
path: `<path> <scope>...`. A directory claims the paths under it with a
tracked `check.rows` file of blocks (blank-line separated `key: value`
lines; `#` starts a comment line):

    scope: v3d v3d71

    paths: v3d_abi.rs tests/v3d_*
    scope: v3d

A block with `paths:` claims the paths that match one of its globs,
relative to the file's directory (`*` matches `/` too, as in a shell
`case`); a block without claims every path under the directory. A path's
scopes are those of the first block that claims it in the nearest
`check.rows` above it; a file whose blocks do not claim it passes the
question to the next one up. A path no block claims reaches every row
(`all`). Refused (exit 1, the reasons on stderr): a key other than `scope`
and `paths`, a block without `scope`, a scope that is not a word.
"""
import fnmatch
import os
import re
import subprocess
import sys

DECL = re.compile(r"^\s*//!\s*gate:(.*)$")
ROOT_TEST = re.compile(r"^tests/([a-z0-9_]+)\.rs$")
FEATURE = re.compile(r"^[a-z0-9][a-z0-9_-]*$")


def cargo_features(text):
    """The features of Cargo.toml's [features] table: {name: the features it
    turns on}."""
    names = {}
    inside = False
    current = None
    for line in text.splitlines():
        s = line.strip()
        if s.startswith("["):
            inside = s == "[features]"
            current = None
            continue
        if not inside:
            continue
        m = re.match(r'^"?([A-Za-z0-9_-]+)"?\s*=(.*)$', s)
        if m:
            current = names.setdefault(m.group(1), set())
            s = m.group(2)
        if current is not None:
            current.update(re.findall(r'"([A-Za-z0-9_-]+)"', s))
    return names


def gpus(features, known):
    """The gpu-* features of a set: those named, or else those the named
    features turn on."""
    named = {x for x in features if x.startswith("gpu-")}
    if named:
        return named
    on, todo = set(), list(features)
    while todo:
        for y in known.get(todo.pop(), ()):
            if y not in on:
                on.add(y)
                todo.append(y)
    return {x for x in on if x.startswith("gpu-")}


def declarations():
    """(path, line number, text after `gate:`) of every tracked .rs file."""
    out = subprocess.run(["git", "grep", "-n", "-I", "-E", r"^\s*//!\s*gate:", "--", "*.rs"],
                         capture_output=True, text=True)
    if out.returncode not in (0, 1):
        sys.exit("check_rows.py: git grep failed: " + out.stderr.strip())
    for line in out.stdout.splitlines():
        path, n, text = line.split(":", 2)
        yield path, int(n), DECL.match(text).group(1)


def rows():
    """The rows, and the reasons the tree is refused."""
    with open("Cargo.toml", encoding="utf-8") as f:
        known = cargo_features(f.read())
    got, bad, seen = [], [], set()
    for path, n, text in sorted(declarations(), key=lambda d: (d[0], d[1])):
        where = "%s:%d" % (path, n)
        m = ROOT_TEST.match(path)
        if not m:
            bad.append("%s: a gate line outside a root tests/<name>.rs declares no row" % where)
            continue
        words = text.split()
        rest = words[2:]
        form = "plain"
        if rest[:1] == ["every-declared"]:
            form, rest = "every-declared", rest[1:]
        also = rest[1:] if len(rest) > 1 and rest[0] == "also" else []
        if len(words) < 2 or words[0] != "test" or (rest and not also) or \
                not all(re.fullmatch(r"[a-z0-9]+", w) for w in also):
            bad.append("%s: '%s' is not 'gate: test <features> [every-declared] [also <scope>...]'"
                       % (where, text.strip()))
            continue
        features = words[1].split(",")
        unknown = [x for x in features if not FEATURE.match(x) or x not in known]
        if unknown:
            bad.append("%s: not a feature of Cargo.toml: %s" % (where, " ".join(unknown)))
            continue
        if "host-test" not in features or len(gpus(features, known)) != 1:
            bad.append("%s: a test row's features need host-test and exactly one GPU (a gpu-* feature, "
                       "or a feature that turns one on)" % where)
            continue
        key = (m.group(1), words[1])
        if key in seen:
            bad.append("%s: %s declares the row of %s a second time" % (where, path, words[1]))
            continue
        seen.add(key)
        got.append("test\t%s\t%s\t%s\t%s" % (words[1], m.group(1), form, " ".join(also)))
    return got, bad


def owners():
    """{directory: [(globs or None, scopes)]} of the tracked check.rows files,
    and the reasons the files are refused."""
    out = subprocess.run(["git", "ls-files", "-z", "--", "check.rows", "*/check.rows"],
                         capture_output=True, text=True)
    if out.returncode != 0:
        sys.exit("check_rows.py: git ls-files failed: " + out.stderr.strip())
    claims, bad = {}, []
    for path in sorted(p for p in out.stdout.split("\0") if p):
        blocks, cur = [], {}
        with open(path, encoding="utf-8") as f:
            lines = f.read().split("\n")
        for n, line in enumerate(lines + [""], 1):
            s = line.strip()
            if s.startswith("#"):
                continue
            if not s:
                if cur:
                    blocks.append(cur)
                cur = {}
                continue
            key, sep, value = s.partition(":")
            if not sep or key not in ("scope", "paths") or key in cur:
                bad.append("%s:%d: '%s' is not 'scope: <words>' or 'paths: <globs>' (once each in a block)"
                           % (path, n, s))
                continue
            cur[key] = (n, value.split())
        for b in blocks:
            if "scope" not in b:
                bad.append("%s:%d: a block without 'scope:'" % (path, min(n for n, _ in b.values())))
                continue
            n, words = b["scope"]
            if not words or not all(re.fullmatch(r"[a-z0-9]+", w) for w in words):
                bad.append("%s:%d: a scope is one or more lower-case words" % (path, n))
                continue
            globs = b["paths"][1] if "paths" in b else None
            if globs is not None and not globs:
                bad.append("%s:%d: 'paths:' names no glob" % (path, b["paths"][0]))
                continue
            claims.setdefault(os.path.dirname(path), []).append((globs, words))
    return claims, bad


def scopes_of(path, claims):
    """The scopes of a change of path."""
    d = os.path.dirname(path)
    while True:
        for globs, words in claims.get(d, ()):
            rel = path[len(d) + 1:] if d else path
            if globs is None or any(fnmatch.fnmatchcase(rel, g) for g in globs):
                return words
        if not d:
            return ["all"]
        d = os.path.dirname(d)


def main():
    if sys.argv[1:2] == ["--scopes"]:
        claims, bad = owners()
        if bad:
            sys.stderr.write("check_rows.py: the tree's check.rows files are refused:\n")
            sys.stderr.write("".join("  %s\n" % b for b in bad))
            return 1
        for path in sys.argv[2:]:
            print("%s %s" % (path, " ".join(scopes_of(path, claims))))
        return 0
    if len(sys.argv) != 1:
        sys.exit(__doc__)
    got, bad = rows()
    if bad:
        sys.stderr.write("check_rows.py: the tree's gate lines are refused:\n")
        sys.stderr.write("".join("  %s\n" % b for b in bad))
        return 1
    if got:
        print("\n".join(got))
    return 0


if __name__ == "__main__":
    sys.exit(main())
