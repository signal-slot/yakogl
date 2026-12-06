#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The gate rows declared beside what they check (issue #25328).

usage: tools/check_rows.py

A root integration test file, tests/<t>.rs, declares the rows of the gate
that run it in its header, one line per feature set:

    //! gate: test <feature>,<feature>,...
    //! gate: test <feature>,<feature>,... also <scope>...

tools/check.sh gives each declared row the row it had when it was written
there by hand: the label `test    <features> (tests/<t>.rs)` and the command
`cargo_test --no-fail-fast --no-default-features --features <features>
--test <t>`. The row's scopes are those of its feature set (config_scopes in
check.sh: the GPU, and precompile), and a change that reaches the target
reaches the row (`--test <t>`, tools/check_tests_reach.py). `also` names
more scopes, for a row that reads more than its own files and its GPU's
(`v3d71`: the V3D 7.1 files) or that is in the local set (`local`). So
adding, changing or removing such a row edits only the test file.

Prints one line per row, the fields separated by a tab, sorted by path and
then in the order of the file:

    test<TAB><features><TAB><t><TAB><also scopes, space-separated>

Refuses the tree (exit 1, every reason on stderr, nothing on stdout) when a
`gate:` line would not make the row it says:

- it is in a .rs file that is not a root tests/<t>.rs (no row reads it);
- its kind is not `test`, or it is not `test`, one feature set and an
  optional `also` with one or more scope names;
- a feature is not one of Cargo.toml's [features];
- the set has no `host-test`, or not exactly one `gpu-*` feature (the row's
  scope is its GPU's);
- the same file declares the same feature set twice.
"""
import re
import subprocess
import sys

DECL = re.compile(r"^\s*//!\s*gate:(.*)$")
ROOT_TEST = re.compile(r"^tests/([a-z0-9_]+)\.rs$")
FEATURE = re.compile(r"^[a-z0-9][a-z0-9_-]*$")


def cargo_features(text):
    """The feature names of Cargo.toml's [features] table."""
    names = set()
    inside = False
    for line in text.splitlines():
        s = line.strip()
        if s.startswith("["):
            inside = s == "[features]"
            continue
        m = re.match(r'^"?([A-Za-z0-9_-]+)"?\s*=', s)
        if inside and m:
            names.add(m.group(1))
    return names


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
        also = words[3:] if len(words) > 3 and words[2] == "also" else []
        if len(words) < 2 or words[0] != "test" or (len(words) > 2 and not also) or \
                not all(re.fullmatch(r"[a-z0-9]+", w) for w in also):
            bad.append("%s: '%s' is not 'gate: test <features> [also <scope>...]'" % (where, text.strip()))
            continue
        features = words[1].split(",")
        unknown = [x for x in features if not FEATURE.match(x) or x not in known]
        if unknown:
            bad.append("%s: not a feature of Cargo.toml: %s" % (where, " ".join(unknown)))
            continue
        gpus = [x for x in features if x.startswith("gpu-")]
        if "host-test" not in features or len(gpus) != 1:
            bad.append("%s: a test row's features need host-test and exactly one gpu-* feature" % where)
            continue
        key = (m.group(1), words[1])
        if key in seen:
            bad.append("%s: %s declares the row of %s a second time" % (where, path, words[1]))
            continue
        seen.add(key)
        got.append("test\t%s\t%s\t%s" % (words[1], m.group(1), " ".join(also)))
    return got, bad


def main():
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
