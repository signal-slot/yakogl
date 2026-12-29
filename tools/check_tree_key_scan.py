#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Every path a literal in the test code names is under the test tree key.

usage: tools/check_tree_key_scan.py --keyed <path>... --scan <dir>... [--root <dir>]

tools/check.sh runs it (the row "tree key: every path a test names is under
TEST_TREE_PATHS", and `tools/check.sh --tree-key-scan`) with its own lists:
--keyed is TEST_TREE_PATHS, the files the test binaries read at run time and
the test cache keys on; --scan is TREE_KEY_SCAN_DIRS, the directories whose
.rs files are read here. A <dir> may hold a `*`.

A file a test reads that is not under the key leaves the cache blind to it:
a binary that passed is not run again when that file changes. So every
string literal in the scanned code that names a path under the tree (src/,
tests/, tools/, driver/, ... also "/src/.." after env!("CARGO_MANIFEST_DIR"),
"{ROOT}/src/.." in format!, and .join("tools").join("x") chains) must be under a keyed path, or be in a file
listed in NOT_READ. Comments and the arguments of include_str!,
include_bytes!, include! and #[path] are left out: the compiler reads those,
and the binary's bytes already hold them.

Prints each literal outside the key as `<file>:<line> <literal>`, under one
line that says so, and exits 1; prints nothing and exits 0 when there is
none. tools/check_testcache_selftest.sh checks that a probe test reading a
file outside the key is named.
"""
import argparse
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# Keyed outside git: the glmark2 corpus a glmark2 row generates
# (test_tree_key in tools/check.sh hashes it by content).
KEYED_OUTSIDE_GIT = ["build/glmark2-host/shaders"]
# Literals that tests never read, by file: yakogl-tools commands (their
# tests do not run them: strace of the test binary, 2026-10-12) and the
# coverage documents the round trips write under YAKOGL_WRITE_ISA_COVERAGE.
# And a build script under a scanned directory: cargo runs it before the
# test binary exists, and what it compiles is in the binary's bytes (its
# literals are paths inside the vendored Mesa tree and the driver's C).
NOT_READ = {
    "src/pvr/build.rs",
    "src/shaderc/build.rs",
    "src/vivante/build.rs",
    "tools/yakogl-tools/src/abilayout.rs",
    "tools/yakogl-tools/src/glconsts.rs",
    "tools/yakogl-tools/src/csbgen.rs",
    "src/shaderc/online/powervr/roundtrip.rs",
    "src/shaderc/online/vivante/roundtrip.rs",
}
TOP = r"(?:src|tests|tools|driver|third_party|include|capi|build|docs|zephyr)"
# "src/x", "../src/x", "/src/x" (concat!(env!("CARGO_MANIFEST_DIR"), "/src/x"))
# and "{ROOT}/src/x" (format!("{ROOT}/src/x")).
LITERAL = re.compile(
    r'"((?:/|\{[^{}"\s]*\}/)?(?:\.\./)*' + TOP + r'/[^"\s]*)"'
)
# .join("tools").join("x").join("y"): a chain that starts at a top-level
# directory; its segments make the path (a line break may stand between).
JOIN_CHAIN = re.compile(
    r'\.join\(\s*"(' + TOP + r')"\s*\)((?:\s*\.join\(\s*"[^"]*"\s*\))*)'
)
JOIN_SEG = re.compile(r'\.join\(\s*"([^"]*)"')
# include_str!("..") and include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
COMPILER_READS = re.compile(
    r'(include_str!|include_bytes!|include!)\(\s*(concat!\(\s*env!\("[A-Z_]+"\)\s*,\s*)?$|#\[path\s*=\s*$'
)
# a "/..." right after env!("CARGO_MANIFEST_DIR"), in a concat!: the crate's
# directory; any other "/..." (repo_root!(), a root variable) is the checkout's.
MANIFEST = re.compile(r'CARGO_MANIFEST_DIR"\)\s*,\s*$')
# {name}/ placeholders that hold another tree (Mesa's, a driver subdirectory),
# not the checkout: the path behind them is not one of ours.
OTHER_TREE = {"mesa", "src", "drv", "mesa_src", "mesa_dir"}
# Scratch the tests write and read back themselves (an untracked directory,
# not an input): tools/gate/tests.sh says why it is not keyed.
# And the output a tool run writes (tools/precompile: build/precompiled).
SCRATCH = ("build/test-tmp", "build/precompiled")


def scanned_files(dirs, root=None):
    root = root or ROOT  # not a default argument: a caller sets ROOT after loading
    # Tracked and untracked (not ignored) files: a new test file is scanned
    # before it is added. With `:(glob)`, `*` stays inside one path component
    # and `**/` is any number of directories.
    specs = [":(glob)%s/**/*.rs" % d for d in dirs]
    out = subprocess.run(
        ["git", "ls-files", "-co", "--exclude-standard", "--"] + specs,
        cwd=root, capture_output=True, text=True, check=True,
    ).stdout
    return sorted(set(f for f in out.split() if f.endswith(".rs") and f not in NOT_READ))


def blank_comments(text):
    # Comment lines become empty lines, so line numbers stay.
    return "".join(
        "\n" if l.strip().startswith(("//", "*", "/*")) else l
        for l in text.splitlines(True)
    )


def sites(text):
    """(offset, path, in the crate dir) of each path the code names."""
    for m in LITERAL.finditer(text):
        if COMPILER_READS.search(text[max(0, m.start() - 80): m.start()]):
            continue
        yield m.start(), m.group(1), bool(MANIFEST.search(text[max(0, m.start() - 80): m.start()]))
    for m in JOIN_CHAIN.finditer(text):
        yield m.start(), "/".join([m.group(1)] + JOIN_SEG.findall(m.group(2))), False


def under(p, keyed, open_end=False):
    # A key accepts its own path and what is below it. A key below the path
    # (the path names a parent directory) does not accept it.
    if open_end and any(k.startswith(p + "/") for k in keyed):
        return True
    return any(p == k or p.startswith(k + "/") for k in keyed) or any(
        p == k or p.startswith(k + "/") for k in SCRATCH
    )


def crate_dir(f, root):
    # The directory CARGO_MANIFEST_DIR names for a file: the nearest one
    # above it with a Cargo.toml ("" is the checkout's own).
    d = os.path.dirname(f)
    while d and not os.path.exists(os.path.join(root, d, "Cargo.toml")):
        d = os.path.dirname(d)
    return d


def resolve(f, lit, manifest, root):
    """The checkout-relative path a literal names, or None when it names
    none (another tree's file, a prefix test, text)."""
    m = re.match(r"(/|\{([^{}]*)\}/)", lit)
    rest = lit[m.end():] if m else lit
    if m and m.group(2) in OTHER_TREE:
        return None, False
    if lit.endswith("\\") or re.fullmatch(TOP + "/", rest):
        return None, False
    base = ""
    if m and rest.startswith("../"):
        base = crate_dir(f, root)  # env!("CARGO_MANIFEST_DIR") + "/../x"
    elif manifest:
        base = crate_dir(f, root)
    p = rest if not base else os.path.normpath(os.path.join(base, rest))
    p = re.sub(r"^(\.\./)+", "", p)
    # A placeholder hides the rest of the name: the path up to it is what
    # the literal names, and a key anywhere below it is what it can reach.
    if "{" in p:
        p = p.split("{")[0].rstrip("/")
        return p, True
    return p.rstrip("/"), False


def outside(keyed, files, root=None):
    root = root or ROOT
    for f in files:
        with open(os.path.join(root, f), errors="replace") as src:
            text = blank_comments(src.read())
        for off, lit, manifest in sites(text):
            p, open_end = resolve(f, lit, manifest, root)
            if p is not None and not under(p, keyed, open_end):
                yield "%s:%d %s" % (f, text.count("\n", 0, off) + 1, lit)


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--keyed", nargs="+", required=True, help="TEST_TREE_PATHS")
    ap.add_argument("--scan", nargs="+", required=True, help="TREE_KEY_SCAN_DIRS")
    ap.add_argument("--root", default=ROOT, help="the checkout to scan (a git work tree; for fixtures)")
    args = ap.parse_args()
    found = list(outside(args.keyed + KEYED_OUTSIDE_GIT, scanned_files(args.scan, args.root), args.root))
    if found:
        print("a test names a path outside the tree key (TEST_TREE_PATHS in tools/gate/tests.sh):")
        for line in found:
            print("    " + line)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
