#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The gate rows declared beside what they check (issue #25328).

usage: tools/check_rows.py
       tools/check_rows.py --scopes <path>...
       tools/check_rows.py --blocks
       tools/check_rows.py --claims
       tools/check_rows.py --claim-changes <commit>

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

--blocks: the rows the check.rows files declare. A block with `row:` is a
row of the gate, not a claim; it lives in the directory of what it checks:

    row: tools   fault-record decoder self-test
    run: python3 tools/cts/fault-record.py --self-test

    row: run     pvr km_check (the Rust kernel side = the C it replaced)
    run: tools/pvr/km/km_check.sh
    scope: pvr drivers
    uses: w:rgx-target
    rowkey: key_python_row tools/pvr/km
    needs: build/x/y.bin (how to make it)

- `row:` is the label: the kind padded to eight columns (tools, run,
  gen, cc, sha256, host, test, clippy, check, build, zephyr) and the text, as
  check.sh labels its rows. A label is declared once in the tree.
- `run:` is the command, split as a POSIX shell splits words (quotes, no
  expansion), run from the top of the checkout. Its first word is a
  program on PATH, a tracked file (a path with a `/`), or one of check.sh's
  shared functions (no_board_env, selftest_row, cargo_test, cargo).
- `scope:` the scopes that reach the row (the words of check.sh's `scope`
  line). Without it, the scopes of the directory's claim: those a change of
  a file in the directory has (--scopes of the check.rows file's own path).
- `uses:` the lanes (check.sh's `uses`: w:NAME or r:NAME), `rowkey:` the
  input key (a key_* function of check.sh and its arguments).
- `needs:` an input the checkout does not carry. A block may have several
  `needs:` lines; the row runs only when every one is there. Two forms:
  - `needs: <file> <how to make it>`: a file the row reads (gitignored;
    `${NAME}` as below), looked at when the row is reached in a run; without
    it the row is a gap naming the file (`<label>: <file> is missing
    (<how>): not built`). A plan still lists the row. One such line per
    block.
  - `needs: <kind> <subject> [or <kind> <subject>]... <gap text>`: an input
    of the host, looked at when the plan is made. Without it (without each
    alternative) the row is not run and the plan says `gap   <gap text>`; a
    gap text that several rows give is one gap. The kinds:
      env NAME       the environment variable NAME is set and not empty
      dir PATH       a directory
      exec PATH      an executable file
      glob PATTERN   a file matches the pattern
      program NAME   a program on PATH
      target TRIPLE  an installed rustup target
      rust-src TOOLCHAIN  that toolchain (`rustc +TOOLCHAIN`) has rust-src
    `${NAME}` and `${NAME:-default}` in a subject and in the gap text are the
    environment's values (empty when unset), as the shell writes them; no
    other expansion.
- `quick: no`: the row is in the full gate only, not in --quick.
- A line that starts with a blank continues the line above it.

A row's command that exits 77 is a gap (an input it needs is missing), not
a failure and not a pass (check.sh's run_row): a check a row makes at run
time says so that way.

Prints one line per row, sorted by the path of the check.rows file and then
in the order of the file, the fields separated by the unit separator (0x1f,
not a blank to the shell's `read`, so an empty field stays a field):

    row US <check.rows path> US <label> US <scopes> US <uses> US <rowkey> US
    <needs file> US <needs how> US <host needs, as written, `; ` between>
    US <gap text of the first host need missing here, or empty> US
    <`no` for quick: no, or empty> US <command word> US ...

Refused (exit 1, every reason on stderr, nothing on stdout): a key other
than those, a row without `run:`, a label that is not a kind and a text, a
label declared twice, a command the shell cannot split, a first word with a
`/` that is not a tracked file, a lane that is not w:NAME or r:NAME, a
rowkey that does not start with a key_* function, a file `needs:` without
its how or given twice, a host need without its subject or its gap text, a
`quick:` other than `no`, and every reason --scopes refuses the claims for.

--claims: the claims, one line per block in the order --scopes reads them
(`<directory> TAB <globs, or *> TAB <scopes>`).

--claim-changes <commit>: the paths whose scopes the claims of <commit> and
those of the work tree give differently, one line per path, sorted:
`<path> TAB <scopes at commit> TAB <scopes now>`. The paths are those
tracked at either; a check.rows file itself is left out (check.sh compares
its rows by their definitions). check.sh --changed reaches with them what a
change of each would reach, so a claim added, removed or narrowed reaches
the rows of the paths it moved and nothing else. Refused (exit 1, the
reasons on stderr) when the files of either side are refused: their rows or
their claims (a syntax error included), so such a change reaches every row.

YAKOGL_CHECK_ROWS_AT=<commit>: read the tree of <commit> instead of the work
tree (the files, the gate lines, Cargo.toml). check.sh lists the row
definitions of its merge base with the merge base's check.rows files, so a
change of a row block runs that row, as a change of a row in check.sh does.
"""
import fnmatch
import glob
import os
import re
import shlex
import shutil
import subprocess
import sys

DECL = re.compile(r"^\s*//!\s*gate:(.*)$")
ROOT_TEST = re.compile(r"^tests/([a-z0-9_]+)\.rs$")
FEATURE = re.compile(r"^[a-z0-9][a-z0-9_-]*$")
SCOPE = re.compile(r"[a-z0-9]+")
LABEL = re.compile(r"^(tools|run|gen|cc|sha256|host|test|clippy|check|build|zephyr) +\S")
LANE = re.compile(r"[rw]:[A-Za-z0-9_-]+")
KEY_FN = re.compile(r"key_[a-z0-9_]+")
CLAIM_KEYS = ("scope", "paths")
ROW_KEYS = ("row", "run", "scope", "uses", "rowkey", "needs", "quick")
# the keys a block may give more than once
MANY_KEYS = ("needs",)
# the kinds of a need of the host (looked at when the plan is made)
HOST_KINDS = ("env", "dir", "exec", "glob", "program", "target", "rust-src")
ENV_NAME = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
VAR = re.compile(r"\$\{([A-Za-z_][A-Za-z0-9_]*)(?::-([^{}]*))?\}")
US = "\x1f"
# YAKOGL_CHECK_ROWS_AT: the commit whose tree is read (None: the work tree)
AT = os.environ.get("YAKOGL_CHECK_ROWS_AT") or None


def git(*args):
    out = subprocess.run(["git"] + list(args), capture_output=True, text=True)
    if out.returncode != 0:
        sys.exit("check_rows.py: git %s failed: %s" % (args[0], out.stderr.strip()))
    return out.stdout


def tracked():
    """Every tracked path, of the work tree or of AT."""
    if AT:
        return [p for p in git("ls-tree", "-r", "-z", "--name-only", AT).split("\0") if p]
    return [p for p in git("ls-files", "-z").split("\0") if p]


def text_of(path):
    if AT:
        return git("show", "%s:%s" % (AT, path))
    with open(path, encoding="utf-8") as f:
        return f.read()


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
    args = ["grep", "-n", "-I", "-E", r"^\s*//!\s*gate:"] + ([AT] if AT else []) + ["--", "*.rs"]
    out = subprocess.run(["git"] + args, capture_output=True, text=True)
    if out.returncode not in (0, 1):
        sys.exit("check_rows.py: git grep failed: " + out.stderr.strip())
    for line in out.stdout.splitlines():
        if AT:
            line = line[len(AT) + 1:]
        path, n, text = line.split(":", 2)
        yield path, int(n), DECL.match(text).group(1)


def rows():
    """The rows, and the reasons the tree is refused."""
    known = cargo_features(text_of("Cargo.toml"))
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
                not all(SCOPE.fullmatch(w) for w in also):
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


def blocks_of(path, bad):
    """The blocks of one check.rows file: [{key: (line number, value)}], and
    for a key of MANY_KEYS a list of them. A line that starts with a blank
    continues the line above it."""
    blocks, cur, last = [], {}, None
    for n, line in enumerate(text_of(path).split("\n") + [""], 1):
        s = line.strip()
        if s.startswith("#"):
            continue
        if not s:
            if cur:
                blocks.append(cur)
            cur, last = {}, None
            continue
        if line[:1] in (" ", "\t"):
            if last is None:
                bad.append("%s:%d: a continued line with no line above it in its block" % (path, n))
            elif last in MANY_KEYS:
                ln, value = cur[last][-1]
                cur[last][-1] = (ln, (value + " " + s).strip())
            else:
                ln, value = cur[last]
                cur[last] = (ln, (value + " " + s).strip())
            continue
        key, sep, value = s.partition(":")
        if not sep or key not in CLAIM_KEYS + ROW_KEYS or (key in cur and key not in MANY_KEYS):
            bad.append("%s:%d: '%s' is not a key of a claim (scope, paths) or a row (%s), once each in a block "
                       "(needs: as often as it has inputs)" % (path, n, s, ", ".join(ROW_KEYS)))
            last = None
            continue
        if key in MANY_KEYS:
            cur.setdefault(key, []).append((n, value.strip()))
        else:
            cur[key] = (n, value.strip())
        last = key
    return blocks


def line_of(b, key):
    """The line number of a block's key (the first, for a key of MANY_KEYS)."""
    v = b[key]
    return v[0][0] if isinstance(v, list) else v[0]


def expand(text):
    """${NAME} and ${NAME:-default} of text, with the environment's values
    (empty when unset; the default when unset or empty)."""
    while True:
        new = VAR.sub(lambda m: os.environ.get(m.group(1)) or (m.group(2) or ""), text)
        if new == text:
            return text
        text = new


TARGETS = []


def installed_targets():
    """The installed rustup targets of the toolchain in effect, read once."""
    if not TARGETS:
        try:
            out = subprocess.run(["rustup", "target", "list", "--installed"], capture_output=True, text=True)
            TARGETS.append(set(out.stdout.split()) if out.returncode == 0 else set())
        except OSError:
            TARGETS.append(set())
    return TARGETS[0]


def has_rust_src(toolchain):
    try:
        out = subprocess.run(["rustc", "+" + toolchain, "--print", "sysroot"], capture_output=True, text=True)
    except OSError:
        return False
    root = out.stdout.strip()
    return out.returncode == 0 and bool(root) and \
        os.path.isdir(os.path.join(root, "lib/rustlib/src/rust/library/core"))


def host_has(kind, subject):
    """Whether the host has the input of one host need."""
    if kind == "env":
        return bool(os.environ.get(subject))
    value = expand(subject)
    if kind == "dir":
        return os.path.isdir(value)
    if kind == "exec":
        return os.path.isfile(value) and os.access(value, os.X_OK)
    if kind == "glob":
        return bool(glob.glob(value))
    if kind == "program":
        return shutil.which(value) is not None
    if kind == "target":
        return value in installed_targets()
    return has_rust_src(value)


def parse_need(value):
    """A needs: value: ("file", path, how), or ("host", [(kind, subject)...],
    gap text), or None when it is neither."""
    spans = list(re.finditer(r"\S+", value))
    words = [m.group(0) for m in spans]
    if not words:
        return None
    if words[0] not in HOST_KINDS:
        how = value[len(words[0]):].strip()
        return ("file", words[0], how) if how else None
    alts, i = [], 0
    while True:
        if i + 1 >= len(words) or words[i] not in HOST_KINDS:
            return None
        kind, subject = words[i], words[i + 1]
        if kind == "env" and not ENV_NAME.fullmatch(subject):
            return None
        alts.append((kind, subject))
        i += 2
        if i < len(words) and words[i] == "or":
            i += 1
            continue
        break
    # the gap text as written (a label in it keeps its padding)
    text = value[spans[i].start():] if i < len(words) else ""
    return ("host", alts, text) if text else None


def read_files():
    """{check.rows path: its blocks}, and the reasons the files are refused."""
    bad = []
    files = {}
    for path in sorted(p for p in tracked() if p == "check.rows" or p.endswith("/check.rows")):
        # a tracked file the work tree has deleted claims nothing
        if AT or os.path.exists(path):
            files[path] = blocks_of(path, bad)
    return files, bad


def owners(files, bad):
    """{directory: [(globs or None, scopes)]} of the claims (the blocks
    without `row:`)."""
    claims = {}
    for path, blocks in files.items():
        for b in blocks:
            if "row" in b:
                continue
            if "scope" not in b:
                bad.append("%s:%d: a block without 'scope:'" % (path, min(line_of(b, k) for k in b)))
                continue
            other = [k for k in b if k not in CLAIM_KEYS]
            if other:
                bad.append("%s:%d: '%s:' in a claim; a row's block starts with 'row:'"
                           % (path, line_of(b, other[0]), other[0]))
                continue
            n, value = b["scope"]
            words = value.split()
            if not words or not all(SCOPE.fullmatch(w) for w in words):
                bad.append("%s:%d: a scope is one or more lower-case words" % (path, n))
                continue
            globs = b["paths"][1].split() if "paths" in b else None
            if globs is not None and not globs:
                bad.append("%s:%d: 'paths:' names no glob" % (path, b["paths"][0]))
                continue
            claims.setdefault(os.path.dirname(path), []).append((globs, words))
    return claims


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


def row_blocks(files, claims, bad):
    """The rows of the blocks with `row:`, as --blocks prints them."""
    paths = None
    got, labels = [], {}
    for path, blocks in files.items():
        for b in blocks:
            if "row" not in b:
                continue
            n, label = b["row"]
            where = "%s:%d" % (path, n)
            if "paths" in b:
                bad.append("%s: 'paths:' in a row; a row's reach is its scope" % where)
                continue
            m = LABEL.match(label)
            if not m or len(label) - len(label[m.end() - 1:]) != 8 or US in label or "\t" in label:
                bad.append("%s: '%s' is not a kind padded to eight columns and a text" % (where, label))
                continue
            if label in labels:
                bad.append("%s: the row '%s' is declared a second time (first at %s)" % (where, label, labels[label]))
                continue
            labels[label] = where
            if "run" not in b:
                bad.append("%s: a row without 'run:'" % where)
                continue
            rn, run = b["run"]
            try:
                words = shlex.split(run)
            except ValueError as e:
                bad.append("%s:%d: the command does not split into words: %s" % (path, rn, e))
                continue
            if not words or any(US in w or "\n" in w for w in words):
                bad.append("%s:%d: no command, or a word with a newline or a unit separator" % (path, rn))
                continue
            if "/" in words[0]:
                if paths is None:
                    paths = set(tracked())
                if words[0] not in paths:
                    bad.append("%s:%d: '%s' is not a tracked file" % (path, rn, words[0]))
                    continue
            if "scope" in b:
                scopes = b["scope"][1].split()
                if not scopes or not all(SCOPE.fullmatch(w) for w in scopes):
                    bad.append("%s:%d: a scope is one or more lower-case words" % (path, b["scope"][0]))
                    continue
            else:
                scopes = scopes_of(path, claims)
            uses = b["uses"][1].split() if "uses" in b else []
            if "uses" in b and (not uses or not all(LANE.fullmatch(u) for u in uses)):
                bad.append("%s:%d: a lane is w:NAME or r:NAME" % (path, b["uses"][0]))
                continue
            key = b["rowkey"][1].split() if "rowkey" in b else []
            if "rowkey" in b and (not key or not KEY_FN.fullmatch(key[0])):
                bad.append("%s:%d: a rowkey starts with a key_* function of check.sh" % (path, b["rowkey"][0]))
                continue
            needs, how, host, gap, wrong = "", "", [], "", None
            for ln, value in b.get("needs", []):
                need = parse_need(value)
                if need is None:
                    wrong = "%s:%d: 'needs:' is a file and how to make it, or <kind> <subject> " \
                        "[or <kind> <subject>]... and the gap text (kinds: %s)" % (path, ln, ", ".join(HOST_KINDS))
                    break
                if need[0] == "file":
                    if needs:
                        wrong = "%s:%d: a second file 'needs:' (one file per row)" % (path, ln)
                        break
                    needs, how = expand(need[1]), expand(need[2])
                    continue
                host.append(" ".join(value.split()))
                # the first missing input names the gap
                if not gap and not any(host_has(k, x) for k, x in need[1]):
                    gap = expand(need[2])
            if wrong:
                bad.append(wrong)
                continue
            quick = b["quick"][1] if "quick" in b else ""
            if "quick" in b and quick != "no":
                bad.append("%s:%d: 'quick:' is 'no' (the row is in the full gate only)" % (path, b["quick"][0]))
                continue
            got.append(US.join(["row", path, label, " ".join(scopes), " ".join(uses), " ".join(key), needs, how,
                                "; ".join(host), gap, quick] + words))
    return got


def claims_at(at):
    """The claims of the tree of <at> (None: the work tree), its tracked
    paths, and the reasons its check.rows files are refused (rows included)."""
    global AT
    saved, AT = AT, at
    try:
        files, bad = read_files()
        claims = owners(files, bad)
        row_blocks(files, claims, bad)
        return claims, tracked(), bad
    finally:
        AT = saved


def claim_changes(commit):
    base, base_paths, bad_base = claims_at(commit)
    head, head_paths, bad_head = claims_at(None)
    bad = ["%s: %s" % (commit, b) for b in bad_base] + bad_head
    if bad:
        return refused("check.rows files", bad)
    for path in sorted(set(base_paths) | set(head_paths)):
        if path == "check.rows" or path.endswith("/check.rows"):
            continue
        was, now = scopes_of(path, base), scopes_of(path, head)
        if was != now:
            print("%s\t%s\t%s" % (path, " ".join(was), " ".join(now)))
    return 0


def refused(what, bad):
    sys.stderr.write("check_rows.py: the tree's %s are refused:\n" % what)
    sys.stderr.write("".join("  %s\n" % b for b in bad))
    return 1


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else None
    if mode == "--claim-changes":
        if len(sys.argv) != 3 or AT:
            sys.exit(__doc__)
        if subprocess.run(["git", "rev-parse", "-q", "--verify", sys.argv[2] + "^{commit}"],
                          capture_output=True).returncode != 0:
            sys.exit("check_rows.py: --claim-changes %s is not a commit" % sys.argv[2])
        return claim_changes(sys.argv[2])
    if AT and subprocess.run(["git", "rev-parse", "-q", "--verify", AT + "^{commit}"],
                             capture_output=True).returncode != 0:
        sys.exit("check_rows.py: YAKOGL_CHECK_ROWS_AT=%s is not a commit" % AT)
    if mode in ("--scopes", "--blocks", "--claims"):
        if mode != "--scopes" and len(sys.argv) != 2:
            sys.exit(__doc__)
        files, bad = read_files()
        claims = owners(files, bad)
        if mode == "--blocks":
            got = row_blocks(files, claims, bad)
        else:
            # the claims alone decide a path's scopes: a refused row block
            # is the --blocks row's to report
            row_blocks(files, claims, [])
        if bad:
            return refused("check.rows files", bad)
        if mode == "--scopes":
            for path in sys.argv[2:]:
                print("%s %s" % (path, " ".join(scopes_of(path, claims))))
        elif mode == "--claims":
            for d in sorted(claims):
                for globs, words in claims[d]:
                    print("%s\t%s\t%s" % (d, " ".join(globs) if globs else "*", " ".join(words)))
        elif got:
            print("\n".join(got))
        return 0
    if len(sys.argv) != 1:
        sys.exit(__doc__)
    got, bad = rows()
    if bad:
        return refused("gate lines", bad)
    if got:
        print("\n".join(got))
    return 0


if __name__ == "__main__":
    sys.exit(main())
