#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Which integration test targets hold any code in one feature set.

usage: tools/check_live_tests.py --split [--no-default-features] <features>
       tools/check_live_tests.py --count [--no-default-features] <features>...
       tools/check_live_tests.py --same [<feature>...]
       tools/check_live_tests.py --alone <name>...
       tools/check_live_tests.py --prove <dir> <name>...   (cargo's JSON messages on stdin)

<features> is one cargo feature list ("host-test,gpu-vivante"; "" for none).
--split prints one line per root target (tests/<name>.rs, or tests/<name>/main.rs
for a target of several modules), `live <name>` or `empty <name>`: empty are
the targets whose root file starts with a crate-level `#![cfg(...)]` that is
false for the feature set, live every other one. A
whole-suite test row builds the live ones (tools/check.sh,
live_test_targets). --count prints one line per feature set.

Why (docs/ci.md, section 6): a test file is its own crate, and most of them
open with `#![cfg(all(feature = "gpu-v3d", ...))]`. In a feature set where
that is false the crate is empty: rustc strips every item, the binary holds
no test, and running it proves nothing. A whole-suite row still compiled,
linked, hashed and ran one such binary per file (on 2026-11-27, 615 of the
967 in `host-test,gpu-vivante,shaderc-online`).

The reading can only err towards building a target:

- Only the file's head is read: blank lines, comments and inner attributes
  (`#![...]`) up to the first other line. A `cfg` further down, in a
  module or in a string, is never seen.
- A predicate is `all`, `any`, `not` and `feature = "..."` over the feature
  set, closed over Cargo.toml's [features] (a feature that names others
  turns them on; a `dep:` entry turns on a dependency, no feature; an
  `x/y` entry on a dependency that is not optional turns on a feature of
  that dependency, none of this package; an `x?/y` entry turns on a feature
  of a dependency when the build has it, and never the dependency).
  Anything else (`target_os`, `unix`, `debug_assertions`, a `cfg_attr`, a
  name this tool has never seen, an `x/y` entry on an optional dependency,
  an `x/y` or `x?/y` entry on a name [dependencies] does not have) is unknown,
  and a target is left out only when its predicate is false whatever the
  unknowns are.
- A file that cannot be read or parsed is built.

A file with a syntax error is still named by `cargo fmt --check`, which
parses every target's file whatever its cfg.

--same prints `same <name>` for each root target whose code is the same in
every feature set: a crate that never names the library or a dependency
and whose text no feature can change. Each whole-suite row of the host-test
feature sets (CONFIGS in tools/check.sh) compiled and ran such a target
again, to the same result (docs/ci.md, section 6.4). A pull request's run builds and runs it in
the first of those rows that runs at all; the run on main
(YAKOGL_CHECK_EMPTY_TARGETS=prove) still runs it in every row. The reading
can only err towards "not the same". The target's file and every file it
takes in with `#[path = "..."] mod <name>;` (followed, relative to the
directory of the file that names it) are read whole, comments and strings
included but for the lines that are a `//` comment, and the target is not
the same when any of them:

- names a feature (`feature =`) or the build script's cfg (`mesa_reference`).
  A <feature> given after --same is one that every one of those rows turns
  on (tools/check.sh gives the features every CONFIGS entry has), so
  `feature = "<feature>"`, written so, reads the same in each of them and
  is not counted;
- reads the environment (the word `env`: `env!`, `std::env`): the rows run
  in environments of their own (the tier rows' table). The one exception
  is `env!("CARGO_MANIFEST_DIR")`, the package's directory in every row;
- names the package or a dependency (Cargo.toml's `dependencies` and
  `dev-dependencies` tables, `-` read as `_`; a build dependency is the
  build script's alone, no target can name it), takes code in with
  `include!` or `extern crate`, or names `OUT_DIR`;
- declares `mod <name>;` with no `#[path]` outside the target's own file
  (where it is <name>.rs or <name>/mod.rs beside that file, one of the
  two), or
  a `#[path]` that is indented
  (inside an inline module, where the path reads otherwise), or one whose
  file cannot be read.

Without Cargo.toml's tables, nothing is the same.

--prove checks that the targets named, which --split calls empty, hold no
test, all of them in one compile (the run on main,
YAKOGL_CHECK_EMPTY_TARGETS=prove in tools/gate/tests.sh; docs/ci.md, section
6.3). It writes <dir>/lib.rs, a crate that takes each target's root file in as
a module (`#[path = "<file>"] mod m<n>;`), compiles it as a test binary and
lists its tests. rustc evaluates each file's own `#![cfg(...)]`, not this
tool: a module whose cfg is false is dropped with everything in it, so a
crate of empty targets compiles and lists no test. A target wrongly called
empty has its tests listed, or fails to compile (the crate is given no
library to link: code that names one is an error in its file). Either way
it is one line `wrong <name> <why>`, and the exit is 1. When rustc's errors
name none of the files (an error in a helper file), the targets are halved until
one is left. The exit is 2 when the proof could not be made: never a pass.

The features, the build script's cfgs, the edition and the debug assertions
are those cargo itself resolved for the package's test units, read from the
messages of the row's own build (`cargo test --no-run
--message-format=json`), not from the row's words: a feature turns on others.
The compile leaves <dir>/empty.d, its dep-info, which names every file it read
(tools/check_reads.py).

--alone prints `alone <name>` for each of the targets named that is not put in
that crate, and is built as a target of its own instead: its head has an inner
attribute that means something only at a crate's root (any but cfg, the lint
levels, doc, and a cfg_attr of those), or it has a `fn main` of its own. A
`mod <name>;` line is no reason: rustc looks for the modules of a file taken
in with #[path] where it looks for a crate root's, beside the file. A
`harness = false` target is a [[test]] table, with which --split calls
nothing empty.
"""
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|[A-Za-z_][A-Za-z0-9_]*|[(),=]|\S')


def manifest_tables(root):
    """Cargo.toml's [features] (name -> the features it turns on), the
    names of its [dependencies] that are not optional and the names of all
    of them; (None, None, None) when the manifest cannot be read."""
    try:
        import tomllib
        with open(os.path.join(root, "Cargo.toml"), "rb") as f:
            manifest = tomllib.load(f)
    except (ImportError, OSError, ValueError):
        return None, None, None
    table = manifest.get("features", {})
    deps = manifest.get("dependencies", {})
    if not isinstance(table, dict) or not isinstance(deps, dict):
        return None, None, None
    always = set()
    for name, spec in deps.items():
        # a renamed dependency (`package = ...`) keeps the name of its key
        if isinstance(spec, str) or (isinstance(spec, dict) and spec.get("optional", False) is False):
            always.add(name)
    return {k: [x for x in v if isinstance(x, str)] for k, v in table.items()}, always, set(deps)


def features_table(root):
    """Cargo.toml's [features]: name -> the features it turns on."""
    return manifest_tables(root)[0]


def closure(names, table, always=frozenset(), deps=frozenset()):
    """The feature set cargo builds for `names`; None when it cannot be told.
    `always` are the dependencies that are not optional, `deps` all of them."""
    out, todo = set(), list(names)
    while todo:
        n = todo.pop()
        if n in out:
            continue
        # `dep:x` turns on the optional dependency x and no feature of this
        # crate: a dependency a `dep:` names has no feature of its name
        # (cargo's rule), so no `cfg(feature = ...)` of a test file reads it
        if n.startswith("dep:"):
            continue
        # `x/y` on a dependency that is in every build turns on y in x and
        # nothing here: x is not optional, so the package has no feature of
        # its name (cargo's rule), and y is a feature of another crate
        if "/" in n and "?" not in n and n.split("/", 1)[0] in always:
            continue
        # `x?/y` turns on y in x when something else has turned x on, and
        # never x itself (cargo's rule), so no feature of this package,
        # whether x is optional or not
        if "?/" in n and n.split("?/", 1)[0] in deps:
            continue
        # `x/y` on an optional dependency turns x on, and with it x's implicit
        # feature if it has one; a name [dependencies] lacks: cannot be told
        if "/" in n:
            return None
        if n not in table:
            return None
        out.add(n)
        todo.extend(table[n])
    return out


def head_attributes(text):
    """The inner attributes (`#![...]`, their text between the brackets) of
    the file's head: what comes before the first line that is neither blank,
    a comment nor an inner attribute."""
    out, i, n = [], 0, len(text)
    while i < n:
        c = text[i]
        if c in " \t\r\n﻿":
            i += 1
        elif text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
        elif text.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif text.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
            if depth:
                break
        elif text.startswith("#!", i) and not text.startswith("#!/", i):
            j = i + 2
            while j < n and text[j] in " \t\r\n":
                j += 1
            if j >= n or text[j] != "[":
                break
            depth, k, in_str = 0, j, False
            while k < n:
                ch = text[k]
                if in_str:
                    if ch == "\\":
                        k += 1
                    elif ch == '"':
                        in_str = False
                elif ch == '"':
                    in_str = True
                elif ch == "[":
                    depth += 1
                elif ch == "]":
                    depth -= 1
                    if depth == 0:
                        break
                k += 1
            if k >= n:
                break
            out.append(text[j + 1:k])
            i = k + 1
        else:
            break
    return out


class Unreadable(Exception):
    pass


class CommentInCfg(Exception):
    pass


def parse(tokens, i):
    """One cfg predicate from tokens[i:]: (tree, next index)."""
    if i >= len(tokens):
        raise Unreadable
    t = tokens[i]
    if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", t):
        raise Unreadable
    if i + 1 < len(tokens) and tokens[i + 1] == "(":
        args, i = [], i + 2
        while True:
            if i >= len(tokens):
                raise Unreadable
            if tokens[i] == ")":
                return (t, args), i + 1
            a, i = parse(tokens, i)
            args.append(a)
            if i < len(tokens) and tokens[i] == ",":
                i += 1
            elif i >= len(tokens) or tokens[i] != ")":
                raise Unreadable
    if i + 1 < len(tokens) and tokens[i + 1] == "=":
        if i + 2 >= len(tokens) or not tokens[i + 2].startswith('"'):
            raise Unreadable
        return ("=", t, tokens[i + 2][1:-1]), i + 3
    return ("name", t), i + 1


def value(tree, feats):
    """True, False, or None for "not decided by the features"."""
    op = tree[0]
    if op == "=":
        return (tree[2] in feats) if tree[1] == "feature" and "\\" not in tree[2] else None
    if op == "all":
        vals = [value(a, feats) for a in tree[1]]
        return False if False in vals else (None if None in vals else True)
    if op == "any":
        vals = [value(a, feats) for a in tree[1]]
        return True if True in vals else (None if None in vals else False)
    if op == "not" and len(tree[1]) == 1:
        v = value(tree[1][0], feats)
        return None if v is None else not v
    return None


def dead(path, feats):
    """True only when a crate-level cfg of the file is false for `feats`."""
    try:
        with open(path, encoding="utf-8") as f:
            text = f.read()
    except (OSError, ValueError):
        return False
    for attr in head_attributes(text):
        tokens = TOKEN.findall(attr)
        if not tokens or tokens[0] != "cfg":
            continue
        # a comment inside the attribute is misread, never guessed at
        if re.search(r"//|/\*", re.sub(r'"(?:[^"\\]|\\.)*"', '""', attr)):
            raise CommentInCfg("%s: a comment inside #![cfg(...)]: move the comment outside the attribute" % path)
        try:
            tree, end = parse(tokens, 0)
        except Unreadable:
            continue
        if end != len(tokens) or len(tree[1]) != 1:
            continue
        if value(tree[1][0], feats) is False:
            return True
    return False


def targets(root):
    """The names of the targets cargo finds in tests/: each tests/<name>.rs
    and each directory with a main.rs (a target of several modules)."""
    d = os.path.join(root, "tests")
    return sorted({f[:-3] for f in os.listdir(d) if f.endswith(".rs") and os.path.isfile(os.path.join(d, f))} |
                  {f for f in os.listdir(d) if os.path.isfile(os.path.join(d, f, "main.rs"))})


def root_file(root, name):
    """The file a target's crate starts at: tests/<name>.rs, or
    tests/<name>/main.rs."""
    f = os.path.join(root, "tests", name + ".rs")
    return f if os.path.isfile(f) else os.path.join(root, "tests", name, "main.rs")


def other_targets(root):
    """True when the package may have targets besides its library and
    those of tests/ (targets()), or names its tests itself: `--lib --test
    ...` would then not be what a bare `cargo test` builds."""
    try:
        import tomllib
        with open(os.path.join(root, "Cargo.toml"), "rb") as f:
            manifest = tomllib.load(f)
    except (ImportError, OSError, ValueError):
        return True
    if any(k in manifest for k in ("bin", "example", "test", "bench")):
        return True
    package = manifest.get("package", {})
    if any(k in package for k in ("autobins", "autoexamples", "autotests", "autobenches")):
        return True
    if os.path.exists(os.path.join(root, "src", "main.rs")) or os.path.isdir(os.path.join(root, "src", "bin")):
        return True
    ex = os.path.join(root, "examples")
    if os.path.isdir(ex):
        for e in os.listdir(ex):
            if e.endswith(".rs") or os.path.isfile(os.path.join(ex, e, "main.rs")):
                return True
    # a target both as tests/<name>.rs and tests/<name>/main.rs: cargo
    # refuses the package, and which file is the root cannot be told
    d = os.path.join(root, "tests")
    return any(os.path.isfile(os.path.join(d, e, "main.rs")) and os.path.isfile(os.path.join(d, e + ".rs"))
               for e in os.listdir(d))


def split(root, features, default):
    """(live, empty) target names for one feature list."""
    names = targets(root)
    table, always, deps = manifest_tables(root)
    asked = [f for f in re.split(r"[,\s]+", features) if f]
    if default:
        asked.append("default")
    feats = None if table is None else closure(asked, table if "default" in table else dict(table, default=[]), always, deps)
    if feats is None or other_targets(root):
        return names, []
    gone = {t for t in names if dead(root_file(root, t), feats)}
    return [t for t in names if t not in gone], sorted(gone)


def crate_names(root):
    """The package's name and its dependencies' as code names them (`-` as
    `_`), or None when Cargo.toml cannot be read."""
    try:
        import tomllib
        with open(os.path.join(root, "Cargo.toml"), "rb") as f:
            manifest = tomllib.load(f)
    except (ImportError, OSError, ValueError):
        return None
    names = set()
    pkg = manifest.get("package", {}).get("name")
    if isinstance(pkg, str):
        names.add(pkg)
    tables = [manifest]
    for t in manifest.get("target", {}).values():
        if isinstance(t, dict):
            tables.append(t)
    for t in tables:
        for key in ("dependencies", "dev-dependencies"):
            deps = t.get(key, {})
            if isinstance(deps, dict):
                for name, spec in deps.items():
                    names.add(name)
                    if isinstance(spec, dict) and isinstance(spec.get("package"), str):
                        names.add(spec["package"])
    return {n.replace("-", "_") for n in names}


SAME_BAD = re.compile(r'\bfeature\s*=|\bmesa_reference\b|\benv\b|\binclude\s*!|\bextern\s+crate\b|\bOUT_DIR\b')
PATH_ATTR = re.compile(r'^(\s*)#\[path\s*=\s*"((?:[^"\\]|\\.)*)"\s*\]\s*$')
# a line that is a `//` comment, and the one environment variable every row
# has the same value of (cargo's, the package's directory)
COMMENT_LINE = re.compile(r'^[ \t]*//.*$', re.M)
SAME_FREE = re.compile(r'\benv!\(\s*"CARGO_MANIFEST_DIR"\s*\)')
OUTER_ATTR = re.compile(r'^\s*#\[.*\]\s*$')
MOD_DECL = re.compile(r'^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+[A-Za-z_][A-Za-z0-9_]*\s*;')


def same_code(root, name, crates, always=()):
    """True when target <name> (root_file) compiles to the same code in every feature
    set that turns the features of `always` on (the reading of --same,
    above)."""
    on = re.compile(r'\bfeature\s*=\s*"(?:%s)"' % "|".join(sorted(re.escape(f) for f in always))) if always else None
    word = re.compile(r'\b(?:%s)\b' % "|".join(sorted(re.escape(c) for c in crates))) if crates else None
    real_root = os.path.realpath(root)
    first = root_file(root, name)
    todo, seen = [first], set()
    while todo:
        named = todo.pop()
        path = os.path.realpath(named)
        if path in seen:
            continue
        seen.add(path)
        if not (path + os.sep).startswith(real_root + os.sep):
            return False
        try:
            with open(path, encoding="utf-8") as f:
                text = f.read()
        except (OSError, ValueError):
            return False
        code = SAME_FREE.sub("", COMMENT_LINE.sub("", text))
        if on:
            code = on.sub("", code)
        if SAME_BAD.search(code) or (word and word.search(code)):
            return False
        pending = None
        for line in text.split("\n"):
            m = PATH_ATTR.match(line)
            if m:
                if m.group(1) or "\\" in m.group(2):
                    return False
                pending = m.group(2)
            elif MOD_DECL.match(line):
                if pending is not None:
                    todo.append(os.path.join(os.path.dirname(path), pending))
                elif named == first:
                    # the crate root's own: <mod>.rs or <mod>/mod.rs beside it
                    mod = re.search(r'mod\s+([A-Za-z_][A-Za-z0-9_]*)', line).group(1)
                    here = os.path.dirname(first)
                    files = [f for f in (os.path.join(here, mod + ".rs"),
                                         os.path.join(here, mod, "mod.rs")) if os.path.isfile(f)]
                    if len(files) != 1:
                        return False
                    todo.append(files[0])
                else:
                    return False
                pending = None
            elif not OUTER_ATTR.match(line):
                pending = None
    return True


def same(root, always=()):
    """The root targets whose code is the same in every feature set that
    turns the features of `always` on."""
    crates = crate_names(root)
    if crates is None or other_targets(root):
        return []
    return [t for t in targets(root) if same_code(root, t, crates, always)]


# the inner attributes that mean the same at the head of a module as at a crate's
MODULE_ATTRS = {"cfg", "allow", "expect", "warn", "deny", "forbid", "doc"}
FN_MAIN = re.compile(r"^(?:pub\s+)?fn\s+main\b", re.M)


def module_attr(attr):
    """True when the inner attribute may stand at the head of a module."""
    tokens = TOKEN.findall(attr)
    if not tokens:
        return False
    if tokens[0] != "cfg_attr":
        return tokens[0] in MODULE_ATTRS
    try:
        tree, end = parse(tokens, 0)
    except Unreadable:
        return False
    return end == len(tokens) and tree[0] == "cfg_attr" and len(tree[1]) > 1 and \
        all(a[0] in MODULE_ATTRS for a in tree[1][1:])


def alone(path):
    """True when the target's root file is not taken in as a module (--alone)."""
    try:
        with open(path, encoding="utf-8") as f:
            text = f.read()
    except (OSError, ValueError):
        return True
    return not all(module_attr(a) for a in head_attributes(text)) or bool(FN_MAIN.search(text))


class NoProof(Exception):
    pass


def rustc_flags(root, messages):
    """The rustc arguments that give the package's test units their cfgs,
    from cargo's JSON messages: the features cargo resolved, the build
    script's cfgs, the edition, the debug assertions."""
    manifest = os.path.realpath(os.path.join(root, "Cargo.toml"))
    units, scripts, package = set(), {}, None
    for line in messages:
        try:
            m = json.loads(line)
        except ValueError:
            continue
        if not isinstance(m, dict):
            continue
        if m.get("reason") == "build-script-executed":
            scripts[m["package_id"]] = m["cfgs"]
        elif m.get("reason") == "compiler-artifact" and m["profile"]["test"] and \
                os.path.realpath(m["manifest_path"]) == manifest:
            package = m["package_id"]
            units.add((tuple(sorted(m["features"])), m["target"]["edition"], m["profile"]["debug_assertions"]))
    if len(units) != 1:
        raise NoProof("cargo's messages name %d feature sets for the test units of %s, not one" % (len(units), manifest))
    features, edition, assertions = units.pop()
    flags = ["--edition", edition, "-C", "debug-assertions=%s" % ("on" if assertions else "off")]
    for cfg in ['feature="%s"' % f for f in features] + scripts.get(package, []):
        flags += ["--cfg", cfg]
    # the flags cargo adds to every unit, which may hold a --cfg
    encoded = os.environ.get("CARGO_ENCODED_RUSTFLAGS")
    return flags + ([f for f in encoded.split("\x1f") if f] if encoded is not None
                    else os.environ.get("RUSTFLAGS", "").split())


def error_files(span):
    """The files an error's span names, those of the macro uses it came
    through included."""
    while span:
        yield os.path.realpath(span["file_name"])
        span = (span.get("expansion") or {}).get("span")


def compile_modules(out, files, flags):
    """Compiles the crate that has each of `files` (name -> root file) as a
    module: (what is wrong with a target, by name; the first error when the
    crate did not compile, or None)."""
    names = sorted(files)
    lib, exe = os.path.join(out, "lib.rs"), os.path.join(out, "empty")
    with open(lib, "w", encoding="utf-8") as f:
        f.write("// Made by tools/check_live_tests.py --prove: the test targets it calls empty.\n")
        for i, n in enumerate(names):
            f.write("#[path = %s]\nmod m%d;\n" % (json.dumps(os.path.realpath(files[n]), ensure_ascii=False), i))
    cmd = [os.environ.get("RUSTC") or "rustc", "--test", "--crate-name", "empty_targets", *flags, "--cap-lints", "allow",
           "--error-format=json", "-C", "debuginfo=0", "--emit=dep-info=%s.d,link=%s" % (exe, exe), lib]
    try:
        build = subprocess.run(cmd, capture_output=True, text=True, errors="replace")
    except OSError as e:
        raise NoProof("%s: %s" % (cmd[0], e))
    wrong, first = {}, None
    if build.returncode != 0:
        by_file = {os.path.realpath(files[n]): n for n in names}
        for line in build.stderr.split("\n"):
            try:
                m = json.loads(line)
            except ValueError:
                continue
            if m.get("level", "").startswith("error"):
                first = first or m["message"]
                for span in m["spans"]:
                    for path in error_files(span) if span["is_primary"] else ():
                        if path in by_file:
                            wrong.setdefault(by_file[path], "it holds code that is compiled here: error: %s" % m["message"])
        return wrong, first or "rustc exited %d: %s" % (build.returncode, build.stderr.strip()[-500:])
    listed = subprocess.run([exe, "--list", "--format", "terse"], capture_output=True, text=True, errors="replace")
    os.remove(exe)
    if listed.returncode != 0:
        raise NoProof("%s --list exited %d: %s" % (exe, listed.returncode, listed.stderr.strip()[-500:]))
    tests = {}
    for line in listed.stdout.split("\n"):
        m = re.fullmatch(r"m(\d+)::(.*): (?:test|benchmark)", line)
        if m:
            tests.setdefault(names[int(m.group(1))], []).append(m.group(2))
        elif line.strip():
            raise NoProof("%s --list printed %r" % (exe, line))
    return {n: "it holds %d test(s): %s" % (len(t), ", ".join(t[:3]) + (", ..." if len(t) > 3 else ""))
            for n, t in tests.items()}, None


def prove(out, files, flags):
    """What is wrong with each target of `files` that is not empty, by name;
    empty when each of them is."""
    wrong, error = compile_modules(out, files, flags)
    if wrong or error is None:
        return wrong
    # an error in none of the root files: whose it is, by halves; first
    # that the compiler builds the crate with no module at all
    if not files or compile_modules(out, {}, flags)[1] is not None:
        raise NoProof("the crate does not compile: %s" % error)
    names = sorted(files)
    if len(names) == 1:
        return {names[0]: "it holds code that is compiled here: error: %s" % error}
    half = len(names) // 2
    for part in (names[:half], names[half:]):
        wrong.update(prove(out, {n: files[n] for n in part}, flags))
    if not wrong:
        raise NoProof("the crate does not compile, and each half of it does: %s" % error)
    return wrong


def prove_main(root, out, names):
    try:
        flags = rustc_flags(root, sys.stdin)
        os.makedirs(out, exist_ok=True)
        wrong = prove(out, {n: root_file(root, n) for n in names}, flags)
    except NoProof as e:
        sys.stderr.write("check_live_tests.py: --prove: %s\n" % e)
        return 2
    for n in sorted(wrong):
        print("wrong %s %s" % (n, " ".join(wrong[n].split())))
    return 1 if wrong else 0


def main(argv):
    args = argv[1:]
    if args[:1] in (["--alone"], ["--prove"]):
        names = args[1:] if args[0] == "--alone" else args[2:]
        if names and not any(a.startswith("-") for a in args[1:]):
            root = os.environ.get("YAKOGL_LIVE_TESTS_ROOT", ROOT)
            if args[0] == "--prove":
                return prove_main(root, args[1], names)
            for t in names:
                if alone(root_file(root, t)):
                    print("alone %s" % t)
            return 0
    if args[:1] == ["--same"] and all(re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_-]*", a) for a in args[1:]):
        for t in same(os.environ.get("YAKOGL_LIVE_TESTS_ROOT", ROOT), args[1:]):
            print("same %s" % t)
        return 0
    default = "--no-default-features" not in args
    count = "--count" in args
    sets = [a for a in args if not a.startswith("--")]
    if any(a.startswith("--") and a not in ("--no-default-features", "--split", "--count") for a in args) or \
            ("--split" in args) == count or (not count and len(sets) != 1) or not sets:
        sys.stderr.write(__doc__)
        return 2
    root = os.environ.get("YAKOGL_LIVE_TESTS_ROOT", ROOT)
    for s in sets:
        try:
            live, gone = split(root, s, default)
        except CommentInCfg as e:
            sys.stderr.write("check_live_tests.py: %s\n" % e)
            return 2
        if count:
            print("%s: %d live, %d empty" % (s, len(live), len(gone)))
        else:
            for t in sorted(live + gone):
                print("%s %s" % ("empty" if t in gone else "live", t))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
