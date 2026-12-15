#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The gate rows declared beside what they check (issue #25328).

usage: tools/check_rows.py
       tools/check_rows.py --test-blocks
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

--test-blocks prints the same rows as --blocks prints a declared row (the
fields of that mode, below): check.sh plans them with the declared rows.
The scopes are the feature set's (its GPU's, and `precompile` with the
precompiled tier) and those of `also`.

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

--blocks: the rows the check.rows files and the scripts' headers declare.
A block with `row:` is a row of the gate, not a claim. A row whose command
runs one tracked script is declared in that script's header; another lives
in the check.rows file of the directory of what it checks:

    row: tools   am62p-gles3-tree: generator self-test and table check
    run: sh -c 'python3 tools/cts/gen-am62p-gles3-tree.py --self-test && ...'

    row: run     pvr km_check (the Rust kernel side = the C it replaced)
    run: tools/pvr/km/km_check.sh
    scope: pvr drivers
    uses: w:rgx-target
    rowkey: key_python_row tools/pvr/km
    needs: build/x/y.bin (how to make it)
    weight: 2

- `row:` is the label: the kind padded to eight columns (tools, run,
  gen, cc, sha256, host, test, clippy, check, build, zephyr) and the text,
  as check.sh labels its rows. A label is declared once in the tree.
- `kind: none`: the label has no kind; it is the whole of the `row:` line
  (`cargo fmt --check`). A label is the row's name in the reads record and
  in the times, so a row keeps the one it has.
- `run:` is the command, split as a POSIX shell splits words (quotes, no
  expansion), run from the top of the checkout. Its first word is a
  program on PATH, a tracked file (a path with a `/`), or one of check.sh's
  shared functions (no_board_env, selftest_row, cargo_test, cargo; in a
  script's header also cargo_test_judged <the script> -- <cargo_test
  arguments>, the script reading the tests'
  output on stdin and cargo_test's status in CARGO_TEST_STATUS; in a zephyr
  row also zephyr_werror_image and the other zephyr_* helpers).
- `scope:` the scopes that reach the row (the words of check.sh's `scope`
  line). Without it, the scopes of the directory's claim: those a change of
  a file in the directory has (--scopes of the check.rows file's own path,
  or of the declaring script's).
- `uses:` the lanes (check.sh's `uses`: w:NAME or r:NAME), `rowkey:` the
  input key (a key_* function of check.sh and its arguments), `needs:` a
  file the checkout does not carry and how to make it (without the file the
  row is a gap naming it; `a|b` is either file, `a,b` both; a second
  `needs:` line is a second file with its own text, and the first line
  whose file is missing is the gap; `$ZEPHYR_WS`, `$MALI_CSFFW` and
  `$GLMARK2_SRC` in the line, and in a command word, are check.sh's paths
  of those names), `weight:` the cores the row keeps busy, for a
  row that starts several processes itself (check.sh's `weight`; without
  it, check.sh gives the row the weight of its runner: the pool in
  check.sh).
- `gap-unless:` (a script's header only) a command, plain words without
  blanks or quotes, that check.sh runs from the top of the checkout as it
  plans the row: exit 0 and the row is planned; otherwise the row is a gap,
  its text the command's output (never a pass, and counted as a gap in
  every plan). The script itself answers it, by convention with
  `--probe`, so the condition and the gap's text sit beside the row.
- `quick:` `no`: the row is not in `--quick`.
- `plan-if:` a command, words without blanks or quotes: the row exists
  when it exits 0 where the rows are planned, and is not there at all
  otherwise (neither planned, skipped nor a gap): a row that belongs to
  one state of the host (the reference build that MESA_V3D_TREE replaces).
- `reads:` the tracked files the row's command reads, as globs of git's
  `:(glob)` pathspecs (`*` and `?` stop at `/`, `**` crosses it, `**`
  alone is the whole tree), blank-separated, on as many
  continued lines as it takes. Every row of the kinds tools, gen, run and
  zephyr (SCRIPT_KINDS) in a check.rows file has it; a script's header row
  reads the script without saying so, and nothing else unless it says so. check.sh traces each such row as it runs and fails
  it when it read a file no glob matches (tools/check_reads.py
  check-row). A row that walks a directory (the record slices, a board
  list) declares a glob that matches a new entry there, not the entries
  of today. In a `rows-from:` block, a glob written `<word>,...=<glob>`
  is the reads of the rows of those words alone.
- `tests:` the root test targets (tests/<name>.rs, by name) the row runs
  from a script or a function, where check.sh cannot see a `--test` in
  the command: a change confined to tests/ that reaches one of them
  reaches the row (or its gap).
- `for-readers:` a lane the row writes (`uses: w:NAME`). The row is made
  for the rows that read the lane and has no scope of its own: check.sh
  plans it once, just before the first row of its plan's order that reads
  the lane (`uses: r:NAME`), under that row's scopes, and not at all when
  the plan holds no reader. One row for a lane; without `scope:`, `quick:`
  and `gap-unless:`.
- In a command word, `@tree/` is the checkout's path and a slash (a file a
  build script reads from its package's directory): --blocks prints the
  word with the path.
- `rows-from:` (a script's header only) a command, plain words as for
  `gap-unless:`, that runs the script itself. The block is then one row for
  each word the command prints: its label and its command hold `{}`, which
  the word replaces, and its other keys are each row's. --blocks runs the
  command from the top of the checkout. When it fails, or cannot start,
  --blocks prints one row in their place that runs the command, labelled
  with the block's kind, the script's file name and the words after the
  script's path, so the failure is a red row with its output. A command
  that exits 0 and prints no word is refused (no row would run).
- A line that starts with a blank continues the line above it.

A row of the `zephyr` kind builds a Zephyr image:

    row: zephyr  rpi_5 x image, -Werror on our C files
    run: zephyr_werror_image rpi_5 driver/samples/zephyr/x rpi_5-x
    scope: v3d drivers samples

check.sh runs it with its own zephyr rows, inside its ZEPHYR_WS branch
(after zephyr_werror_image and the other zephyr_* helpers are defined, in
full runs only, not --quick): without a west workspace it is in the one gap
of the zephyr images, never a pass. Every other kind runs where check.sh
runs the other rows of the check.rows files and the scripts' headers.

In a tracked script that HEADER_SPECS names (*.sh, *.py; any executable
whose comments start with `#` can be one), the same keys are lines of its
header (the lines from the top up to the first that is neither empty nor
starts with `#`), each after the prefix `# gate-row: `:

    # The UART phase scan, one verdict per missing phase.
    # gate-row: row: tools   am62p netboot UART phases
    # gate-row: run: python3 tools/am62p_netboot_uart.py --self-test
    # gate-row: scope: tools drivers
    # gate-row: rowkey: key_python_row tools/am62p_netboot_uart.py tools/board.sh
    # gate-row:   :(glob)tools/testdata/am62p-netboot-*

A block is a run of consecutive `# gate-row:` lines: any other line, a plain
comment included, ends it (a comment inside a block is `# gate-row: # ...`).
What follows the prefix and its blank is read as a line of a check.rows file
(so `# gate-row:   x` continues the line above). The script stands where
the check.rows file stands: in the path field, in the reasons, and in the
default scope (the claim of the script's own path). The scripts are found
with one `git grep -F '# gate-row:'` over HEADER_SPECS, so the reads record
(tools/check_reads.py) counts it as reading the tracked scripts of those
names, not every file. A change of the script is a change of its rows: it
reaches the scopes of the script's path, and every row it declares has one
of them (below).

A block with `suite:` (in a check.rows file) names a feature set the whole
test suite runs in: check.sh makes its `clippy  <features>` and `test
<features>` rows (and those of yakogl-shaderc's unit tests in a set with
the precompiled tier), with the scopes of the set's GPU and `tests`, and
those of `also:`. The order of the blocks is the order of the rows, and
the first block is the set of --quick:

    suite: host-test,gpu-powervr,shaderc-online
    also: local

Prints one line per row, sorted by the path of the declaring file and then
in the order of the file, the fields separated by the unit separator (0x1f,
not a blank to the shell's `read`, so an empty field stays a field):

    <branch> US <declaring path> US <label> US <scopes> US <uses> US
    <rowkey> US <needs file> US <needs how> US <gap-unless words> US <quick> US <weight>
    US <tests> US <plan-if words> US <reads> US <command word> US ...

Before the rows, one line for each suite block:
    suite US <file> US <features> US <scopes of `also:`>
<branch> is `zephyr` for a row of the zephyr kind (check.sh's ZEPHYR_WS
branch), `for:<lane>` for a row made for the readers of a lane, and `row`
for any other.

Refused (exit 1, every reason on stderr, nothing on stdout): a key other
than those, a row without `run:`, a label that is not a kind and a text
(without `kind: none`), a `kind:` other than `none`, a label declared twice, a command the shell cannot split, a first word with a
`/` that is not a tracked file, a lane that is not w:NAME or r:NAME, a
rowkey that does not start with a key_* function, a `needs:` without its
how, a `gap-unless:` or `rows-from:` in a check.rows file, a
`gap-unless:` or `rows-from:` whose words have a blank or whose first word
with a `/` is not a tracked file, a `quick:` other than `no`, a
`rows-from:` that does not run the script, or whose row has no `{}` in its
label or in its command, or that prints no word, a row of a SCRIPT_KINDS
kind without `reads:`, a `reads:` with no glob, a label it makes that is
declared already, a weight that is not a count, a `for-readers:` that is
not one lane the row writes, a second row for the readers of a lane, a
`for-readers:` row with `scope:`, `quick:`, `gap-unless:` or `rows-from:`,
a suite whose features are not Cargo.toml's or lack host-test or one GPU,
a suite declared twice or in a script's header,
and every reason --scopes refuses the claims for. In a script's
header, also: a block without `row:` (a header declares no claim), a
command that does not run the script (a word of it is the script's path),
a `scope:` that shares no scope with the script's own path (a change of
the script, its header included, would not reach the row; unless the path
reaches `all`, or the row's scope has `all`, which every change reaches),
and a `# gate-row:` line below the header.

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
definitions of its merge base with the merge base's check.rows files and
script headers, so a change of a row block runs that row, as a change of a
row in check.sh does.
"""
import fnmatch
import os
import re
import shlex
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
# a row declared in the header of the script it runs (--blocks): the
# prefix, and the pathspecs of the scripts that may carry one. Any script
# whose comments start with `#` can; a directory of row scripts without a
# suffix is one more pathspec here.
HEADER = "# gate-row:"
HEADER_SPECS = ("*.sh", "*.py")
ROW_KEYS = ("row", "run", "scope", "uses", "rowkey", "needs", "gap-unless", "quick", "weight", "rows-from", "kind", "for-readers", "tests", "plan-if",
            "reads")
# the kinds of the rows that run scripts, not cargo: each declares the files
# it reads (`reads:`)
SCRIPT_KINDS = ("tools", "gen", "run", "zephyr")
# the keys only a script's header row has: their command runs the script
# itself
HEADER_ONLY_KEYS = ("gap-unless", "rows-from")
# the keys of a suite block (a feature set the whole test suite runs in)
SUITE_KEYS = ("suite", "also")
# a rows-from block's word in its label and command
EACH = "{}"
US = "\x1f"
# between the files, and between the texts, of a row with several `needs:`
RS = "\x1e"
# in a command word: the checkout's path and a slash
TREE = "@tree/"
# YAKOGL_CHECK_ROWS_AT: the commit whose tree is read (None: the work tree)
AT = os.environ.get("YAKOGL_CHECK_ROWS_AT") or None


def git(*args):
    out = subprocess.run(["git"] + list(args), capture_output=True, text=True)
    if out.returncode != 0:
        sys.exit("check_rows.py: git %s failed: %s" % (args[0], out.stderr.strip()))
    return out.stdout


def tracked(*specs):
    """The tracked paths of the work tree or of AT; with pathspecs, those
    they match. A run without AT asks git for the matches only: check.sh
    runs this at each start, and the reads record (tools/check_reads.py,
    `ls_names`) counts a listing with no pathspec as reading every name, so
    every added file anywhere reached every row that starts check.sh
    (issue #25946 item 1)."""
    if AT:
        every = [p for p in git("ls-tree", "-r", "-z", "--name-only", AT).split("\0") if p]
        if not specs:
            return every
        return [p for p in every if any(fnmatch.fnmatchcase(p, s) for s in specs)]
    return [p for p in git("ls-files", "-z", "--", *specs).split("\0") if p]


_TREE = []


def unmatched(globs):
    """The globs of <globs> that match no tracked file (git's `:(glob)`
    wildmatch, tools/check_reads.py glob_re): a `reads:` glob the tree does
    not hold is a name copied from a trace of another tree (a temporary
    directory, a file since removed) and selects nothing."""
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import check_reads
    gl = [g.split("=", 1)[-1] for g in globs]
    if AT:
        if not _TREE:
            _TREE.append(sorted(tracked()))
        names = _TREE[0]
    else:
        # only the names the globs match: a listing with no pathspec counts
        # as reading every name of the tree (see tracked())
        names = tracked(*[":(glob)" + g for g in gl]) if gl else []
    out = []
    for g in gl:
        rx = check_reads.glob_re(g)
        if not any(rx.match(n) for n in names):
            out.append(g)
    return out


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
    """(path, line number, text after `gate:`) of every tracked .rs file.
    git grep looks for the fixed string `gate:` and DECL keeps the lines
    that declare: git grep -E with `^\\s*//!\\s*gate:` had no fixed string
    to look for and spent about 1 s and 7 CPU seconds over the tree at each
    start of check.sh, the fixed string under 0.1 s."""
    args = ["grep", "-n", "-I", "-F", "gate:"] + ([AT] if AT else []) + ["--", "*.rs"]
    out = subprocess.run(["git"] + args, capture_output=True, text=True)
    if out.returncode not in (0, 1):
        sys.exit("check_rows.py: git grep failed: " + out.stderr.strip())
    for line in out.stdout.splitlines():
        if AT:
            line = line[len(AT) + 1:]
        path, n, text = line.split(":", 2)
        m = DECL.match(text)
        if m:
            yield path, int(n), m.group(1)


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


def feature_scopes(features):
    """The scopes a feature set reaches (config_scopes of check.sh, which
    gives them to the suites' rows): its GPU's, and `precompile` with the
    precompiled tier."""
    out = ""
    for word, scope in (("gpu-powervr", "pvr"), ("gpu-vivante", "vivante"), ("vivante-st", "vivante"),
                        ("gpu-v3d", "v3d"), ("gpu-mali", "mali")):
        if word in features:
            out = scope
            break
    if "precompiled-shaders" in features:
        out += " precompile"
    return out


def test_blocks(got):
    """The rows of the test files (rows()) as --blocks lines: the row of a
    plain gate line runs the target with cargo_test; an every-declared one
    runs check.sh's every_declared_test and names its target (`tests:`)."""
    lines = []
    for row in got:
        _, features, target, form, also = row.split("\t")
        scopes = feature_scopes(features) + (" " + also if also else "")
        if form == "every-declared":
            label = "test    %s (tests/%s.rs, every declared test)" % (features, target)
            tests, words = target, ["every_declared_test", target, features]
        else:
            label = "test    %s (tests/%s.rs)" % (features, target)
            tests, words = "", ["cargo_test", "--no-fail-fast", "--no-default-features", "--features", features,
                                "--test", target]
        lines.append(US.join(["row", "tests/%s.rs" % target, label, scopes, "", "", "", "", "", "", "", tests, "", ""]
                             + words))
    return lines


def blocks_of(path, bad, text=None):
    """The blocks of one check.rows file (or of <text>, a header's lines as
    header_text makes them): [{key: (line number, value)}]. A line that
    starts with a blank continues the line above it."""
    blocks, cur, last = [], {}, None
    for n, line in enumerate((text_of(path) if text is None else text).split("\n") + [""], 1):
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
            else:
                ln, value = cur[last]
                cur[last] = (ln, (value + " " + s).strip())
            continue
        key, sep, value = s.partition(":")
        if sep and key == "needs" and key in cur:
            # a second file, with its own text: the record separator between
            ln, first = cur[key]
            cur[key] = (ln, first + RS + value.strip())
            last = key
            continue
        if not sep or key not in CLAIM_KEYS + ROW_KEYS + SUITE_KEYS or key in cur:
            bad.append("%s:%d: '%s' is not a key of a claim (scope, paths) or a row (%s), once each in a block"
                       % (path, n, s, ", ".join(ROW_KEYS)))
            last = None
            continue
        cur[key] = (n, value.strip())
        last = key
    return blocks


def header_text(path, bad):
    """The `# gate-row:` lines of a script's header as the lines of a
    check.rows file, one line for each line of the script (so a reason names
    the script's line): the text after the prefix and one blank, and an
    empty line for every other line, which ends a block. The header is the
    lines from the top up to the first that is neither empty nor starts with
    `#`; a `# gate-row:` line below it declares nothing and is refused."""
    out, inside = [], True
    for n, line in enumerate(text_of(path).split("\n"), 1):
        if inside and line.strip() and not line.startswith("#"):
            inside = False
        if not line.startswith(HEADER):
            out.append("")
            continue
        if not inside:
            bad.append("%s:%d: a '%s' line below the file's header declares no row" % (path, n, HEADER))
            out.append("")
            continue
        rest = line[len(HEADER):]
        out.append(rest[1:] if rest.startswith(" ") else rest)
    return "\n".join(out)


def header_files():
    """The tracked scripts (HEADER_SPECS) with a `# gate-row:` line: one git
    grep with a fixed pattern and pathspecs, so the reads record
    (tools/check_reads.py) counts it as reading those scripts, not the
    tree."""
    args = ["grep", "-l", "-I", "-F", HEADER] + ([AT] if AT else []) + ["--"] + list(HEADER_SPECS)
    out = subprocess.run(["git"] + args, capture_output=True, text=True)
    if out.returncode not in (0, 1):
        sys.exit("check_rows.py: git grep failed: " + out.stderr.strip())
    return [line[len(AT) + 1:] if AT else line for line in out.stdout.splitlines()]


def read_files():
    """{check.rows or declaring script path: its blocks}, sorted by path, and
    the reasons the files are refused. SCRIPTS holds the scripts."""
    bad = []
    files = {}
    paths = [p for p in tracked("check.rows", "*/check.rows") if p == "check.rows" or p.endswith("/check.rows")]
    SCRIPTS.clear()
    SCRIPTS.update(header_files())
    for path in sorted(set(paths) | SCRIPTS):
        # a tracked file the work tree has deleted claims nothing
        if AT or os.path.exists(path):
            files[path] = blocks_of(path, bad, header_text(path, bad) if path in SCRIPTS else None)
    return files, bad


# the scripts read_files found rows in the header of
SCRIPTS = set()


def owners(files, bad):
    """{directory: [(globs or None, scopes)]} of the claims (the blocks
    without `row:`)."""
    claims = {}
    for path, blocks in files.items():
        for b in blocks:
            if "row" in b or "suite" in b:
                continue
            if path in SCRIPTS:
                bad.append("%s:%d: a script's header declares rows (a block with 'row:'), not claims"
                           % (path, min(n for n, _ in b.values())))
                continue
            if "scope" not in b:
                bad.append("%s:%d: a block without 'scope:'" % (path, min(n for n, _ in b.values())))
                continue
            other = [k for k in b if k not in CLAIM_KEYS]
            if other:
                bad.append("%s:%d: '%s:' in a claim; a row's block starts with 'row:'"
                           % (path, b[other[0]][0], other[0]))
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


def suites(files, bad):
    """The feature sets of the blocks with `suite:`, in the order of the
    files and of their blocks, as --blocks prints them."""
    known, got, seen = None, [], {}
    for path, blocks in files.items():
        for b in blocks:
            if "suite" not in b:
                continue
            if known is None:
                known = cargo_features(text_of("Cargo.toml"))
            n, value = b["suite"]
            where = "%s:%d" % (path, n)
            other = [k for k in b if k not in SUITE_KEYS]
            if other or path in SCRIPTS:
                bad.append("%s: a suite block is 'suite: <features>' and 'also: <scope>...' in a check.rows file" % where)
                continue
            features = value.split(",")
            unknown = [x for x in features if not FEATURE.match(x) or x not in known]
            if not value or unknown:
                bad.append("%s: not a feature of Cargo.toml: %s" % (where, " ".join(unknown)))
                continue
            if "host-test" not in features or len(gpus(features, known)) != 1:
                bad.append("%s: a suite's features need host-test and exactly one GPU (a gpu-* feature, "
                           "or a feature that turns one on)" % where)
                continue
            if value in seen:
                bad.append("%s: the suite of %s is declared a second time (first at %s)" % (where, value, seen[value]))
                continue
            seen[value] = where
            also = b["also"][1].split() if "also" in b else []
            if "also" in b and (not also or not all(SCOPE.fullmatch(w) for w in also)):
                bad.append("%s:%d: a scope is one or more lower-case words" % (path, b["also"][0]))
                continue
            got.append(US.join(["suite", path, value, " ".join(also)]))
    return got


def row_blocks(files, claims, bad, expand=False):
    """The rows of the blocks with `row:`, as --blocks prints them. A
    rows-from block's rows are made (its command run) only with expand."""
    # the programs named by a path: asked for by name, not by listing the tree
    named = set()
    for blocks in files.values():
        for b in blocks:
            if "row" in b and "run" in b:
                try:
                    words = shlex.split(b["run"][1])
                except ValueError:
                    continue
                if words and "/" in words[0]:
                    named.add(words[0])
            for k in ("gap-unless", "rows-from", "plan-if"):
                if "row" in b and k in b:
                    try:
                        words = shlex.split(b[k][1])
                    except ValueError:
                        continue
                    if words and "/" in words[0]:
                        named.add(words[0])
    paths = set(tracked(*sorted(named))) if named else set()
    got, labels, made_for = [], {}, {}
    for path, blocks in files.items():
        for b in blocks:
            if "row" not in b:
                continue
            n, label = b["row"]
            where = "%s:%d" % (path, n)
            if "suite" in b or "also" in b:
                bad.append("%s: 'suite:' or 'also:' in a row; a suite is a block of its own" % where)
                continue
            if "paths" in b:
                bad.append("%s: 'paths:' in a row; a row's reach is its scope" % where)
                continue
            m = LABEL.match(label)
            if "kind" in b:
                if b["kind"][1] != "none":
                    bad.append("%s:%d: 'kind:' is 'none' (a label without a kind); a kind is the label's first word"
                               % (path, b["kind"][0]))
                    continue
                if not label or US in label or "\t" in label:
                    bad.append("%s: a row without a label" % where)
                    continue
                m = None
            elif not m or len(label) - len(label[m.end() - 1:]) != 8 or US in label or "\t" in label:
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
                if words[0] not in paths:
                    bad.append("%s:%d: '%s' is not a tracked file" % (path, rn, words[0]))
                    continue
            words = [w.replace(TREE, os.getcwd() + "/") for w in words]
            if path in SCRIPTS and path not in words:
                bad.append("%s:%d: the command does not run %s: a script's header declares the rows that run it"
                           % (path, rn, path))
                continue
            lane = ""
            if "for-readers" in b:
                ln, lane = b["for-readers"]
                other = [k for k in ("scope", "quick", "gap-unless", "rows-from") if k in b]
                if other:
                    bad.append("%s:%d: '%s:' in a row made for the readers of a lane: it is planned with them, "
                               "under their scopes" % (path, b[other[0]][0], other[0]))
                    continue
                if not re.fullmatch(r"[A-Za-z0-9_-]+", lane) or "w:" + lane not in b.get("uses", (0, ""))[1].split():
                    bad.append("%s:%d: 'for-readers:' is one lane the row writes (uses: w:NAME)" % (path, ln))
                    continue
                if lane in made_for:
                    bad.append("%s:%d: a second row for the readers of lane %s (first at %s)"
                               % (path, ln, lane, made_for[lane]))
                    continue
                made_for[lane] = where
            if "scope" in b:
                scopes = b["scope"][1].split()
                if not scopes or not all(SCOPE.fullmatch(w) for w in scopes):
                    bad.append("%s:%d: a scope is one or more lower-case words" % (path, b["scope"][0]))
                    continue
                own = scopes_of(path, claims)
                if path in SCRIPTS and "all" not in own and "all" not in scopes and not set(own) & set(scopes):
                    bad.append("%s:%d: a change of %s (scopes: %s) would not reach the row: its scope "
                               "needs one of them" % (path, b["scope"][0], path, " ".join(own)))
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
            needs, how = "", ""
            if "needs" in b:
                pairs = [n.strip().partition(" ") for n in b["needs"][1].split(RS)]
                if not all(f and h.strip() for f, _, h in pairs):
                    bad.append("%s:%d: 'needs:' is a file and how to make it" % (path, b["needs"][0]))
                    continue
                needs = RS.join(f for f, _, _ in pairs)
                how = RS.join(h.strip() for _, _, h in pairs)
            weight = b["weight"][1].strip() if "weight" in b else ""
            if "weight" in b and not re.fullmatch(r"[1-9][0-9]*", weight):
                bad.append("%s:%d: a weight is a count of cores" % (path, b["weight"][0]))
                continue
            tests = b["tests"][1].split() if "tests" in b else []
            if "tests" in b and (not tests or not all(re.fullmatch(r"[A-Za-z0-9_]+", w) for w in tests)):
                bad.append("%s:%d: 'tests:' is the names of root test targets (tests/<name>.rs)" % (path, b["tests"][0]))
                continue
            other = [k for k in HEADER_ONLY_KEYS if k in b]
            if other and path not in SCRIPTS:
                bad.append("%s:%d: '%s:' is a key of a script's header row, not of a check.rows block"
                           % (path, b[other[0]][0], other[0]))
                continue
            gap_unless = ""
            if "gap-unless" in b:
                gn, gv = b["gap-unless"]
                try:
                    gw = shlex.split(gv)
                except ValueError as e:
                    bad.append("%s:%d: the gap-unless command does not split into words: %s" % (path, gn, e))
                    continue
                if not gw or any(re.search(r"\s", w) or US in w or not w for w in gw):
                    bad.append("%s:%d: a gap-unless command is words without blanks or quotes" % (path, gn))
                    continue
                if "/" in gw[0] and gw[0] not in paths:
                    bad.append("%s:%d: '%s' is not a tracked file" % (path, gn, gw[0]))
                    continue
                gap_unless = " ".join(gw)
            plan_if = ""
            if "plan-if" in b:
                pn, pv = b["plan-if"]
                try:
                    pw = shlex.split(pv)
                except ValueError as e:
                    bad.append("%s:%d: the plan-if command does not split into words: %s" % (path, pn, e))
                    continue
                if not pw or " ".join(pw) != " ".join(pv.split()) or any(US in w for w in pw):
                    bad.append("%s:%d: a plan-if command is words without blanks or quotes" % (path, pn))
                    continue
                if "/" in pw[0] and pw[0] not in paths:
                    bad.append("%s:%d: '%s' is not a tracked file" % (path, pn, pw[0]))
                    continue
                if lane:
                    bad.append("%s:%d: 'plan-if:' in a row made for the readers of a lane" % (path, pn))
                    continue
                plan_if = " ".join(pw)
            quick = ""
            if "quick" in b:
                if b["quick"][1] != "no":
                    bad.append("%s:%d: 'quick:' is 'no' (a row is in --quick unless it says so)" % (path, b["quick"][0]))
                    continue
                quick = "no"
            # a zephyr image row runs in check.sh's ZEPHYR_WS branch, a row
            # made for a lane's readers where the first of them is planned
            branch = "for:" + lane if lane else "zephyr" if m and m.group(1) == "zephyr" else "row"
            reads = []
            if "reads" in b:
                reads = b["reads"][1].split()
                if not reads or any(US in w for w in reads) or ("rows-from" not in b and any("=" in w for w in reads)):
                    bad.append("%s:%d: 'reads:' is one or more globs (`<word>,...=<glob>` only in a rows-from block)"
                               % (path, b["reads"][0]))
                    continue
                # a script's header row reads the script
                if path in SCRIPTS and path not in reads:
                    reads.append(path)
            elif path in SCRIPTS and m and m.group(1) in SCRIPT_KINDS:
                reads = [path]
            elif m and m.group(1) in SCRIPT_KINDS:
                bad.append("%s: a row of the %s kind without 'reads:' (the files its command reads)" % (where, m.group(1)))
                continue
            none = unmatched(reads)
            if none:
                bad.append("%s: 'reads:' globs that match no tracked file: %s" % (where, " ".join(none)))
                continue
            fields = [" ".join(scopes), " ".join(uses), " ".join(key), needs, how, gap_unless, quick, weight,
                      " ".join(tests), plan_if, " ".join(reads)]
            if "rows-from" not in b:
                got.append(US.join([branch, path, label] + fields + words))
                continue
            fn, fv = b["rows-from"]
            try:
                fw = shlex.split(fv)
            except ValueError as e:
                bad.append("%s:%d: the rows-from command does not split into words: %s" % (path, fn, e))
                continue
            if not fw or any(re.search(r"\s", w) or US in w or not w for w in fw):
                bad.append("%s:%d: a rows-from command is words without blanks or quotes" % (path, fn))
                continue
            if "/" in fw[0] and fw[0] not in paths:
                bad.append("%s:%d: '%s' is not a tracked file" % (path, fn, fw[0]))
                continue
            if path not in fw:
                bad.append("%s:%d: the rows-from command does not run %s" % (path, fn, path))
                continue
            if EACH not in label or not any(EACH in w for w in words):
                bad.append("%s: a rows-from row has '%s' in its label and in its command" % (where, EACH))
                continue
            if not expand:
                continue
            # the command's words, each a row; when it fails, one row that
            # runs it, labelled by the script's name and its arguments
            try:
                out = subprocess.run(fw, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, text=True)
                each = out.stdout.split() if out.returncode == 0 else None
            except OSError:
                each = None
            if each is None:
                made = [(label[:8] + " ".join([os.path.basename(path)] + fw[fw.index(path) + 1:]), fw,
                         [g.split("=", 1)[-1] for g in reads])]
            elif not each:
                bad.append("%s:%d: the rows-from command printed no word: it declares no row" % (path, fn))
                continue
            else:
                # a glob `<word>,...=<glob>` of the block's reads is those rows' alone
                unknown = sorted({w for g in reads if "=" in g for w in g.split("=", 1)[0].split(",")} - set(each))
                if unknown:
                    bad.append("%s:%d: 'reads:' names rows the rows-from command does not make: %s"
                               % (path, b["reads"][0], " ".join(unknown)))
                    continue
                made = [(label.replace(EACH, w), [x.replace(EACH, w) for x in words],
                         [g.split("=", 1)[-1] for g in reads
                          if "=" not in g or w in g.split("=", 1)[0].split(",")]) for w in each]
            for made_label, made_words, made_reads in made:
                if made_label in labels:
                    bad.append("%s: the row '%s' is declared a second time (first at %s)"
                               % (where, made_label, labels[made_label]))
                    continue
                labels[made_label] = where
                got.append(US.join([branch, path, made_label] + fields[:-1] + [" ".join(made_reads)] + made_words))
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
            got = suites(files, bad) + row_blocks(files, claims, bad, expand=True)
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
    if len(sys.argv) != 1 and sys.argv[1:] != ["--test-blocks"]:
        sys.exit(__doc__)
    got, bad = rows()
    if bad:
        return refused("gate lines", bad)
    if mode == "--test-blocks":
        got = test_blocks(got)
    if got:
        print("\n".join(got))
    return 0


if __name__ == "__main__":
    sys.exit(main())
