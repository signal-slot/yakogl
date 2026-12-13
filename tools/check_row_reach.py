#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Which rows of the gate a change reaches, from one listing of the plan.

usage: tools/check_row_reach.py --own-files    < <listing>
       tools/check_row_reach.py --lanes <plan>... < <listing>
       tools/check_row_reach.py --plan <path>... < <listing>
       tools/check_row_reach.py --plans <dir> <paths>... < <listing>

<listing> is `YAKOGL_CHECK_PLAN=reach tools/check.sh`: every row (and every
gap) of the full plan, each with the scopes and test targets that reach it.
From it this tool gives the answer `tools/check.sh --changed` gives, without
starting check.sh once per change: the paths' scopes come from one
`tools/check.sh --scope-of`, and for the `tests` scope the targets from
tools/check_tests_reach.py, and each row is chosen as wanted() chooses it
(a row that declares its reads, the listing's `globs`, by them:
tools/check_reads.py).
tools/check_scope_selftest.sh uses it (issue #25328) and compares it with
check.sh's own plan for a few paths, so the two cannot drift apart.

--own-files: every row is reached by a change of each tracked file it names
(a row that declares its reads, by its globs)
(a test target it runs, a path in its label, and for a row of a check.rows
file a word of its command -- the script or the tool it runs, the files it
passes -- and the files its input key names: a file, every file under a
directory, every file a `:(glob)` pattern matches). Prints `checked <n>` and one line per row and file that is not;
exits 1 when one is not.

--plan <path>...: the plan of a change of those paths, in check.sh's form:
`plan  <row>`, `gap   <row>` or `skip  <row>` for each row in the listing's
order, then check.sh's lines that name the scopes and the test targets. One
row is the runner's own and depends on the other rows chosen, not on a
scope, so it is left out: the tier tables (planned before their first
chosen reader). A skipped row that writes a lane (`uses` w:NAME) a planned row
reads (r:NAME) is planned before that row, as check.sh's lane_writers plans it.
The summary counts are those of the rows printed.

--lanes <plan>...: each plan file (check.sh's or this tool's) plans, before
every planned row that reads a lane (r:NAME), a row that writes it (w:NAME);
the lanes are the listing's `uses`. Prints `lanes: <n> plan(s)` and one line
per reader planned without its writer; exits 1 when there is one.

--plans <dir> <paths>...: the --plan answer for each argument, a change of
the paths it names (separated by spaces), into <dir>/<n> for the n-th
argument (from 1). One --scope-of serves them all: the self-test asks for
many plans, and each start of check.sh costs time.
"""
import fnmatch
import importlib.util
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_reads  # noqa: E402
ROW = re.compile(r"^(plan|gap) +(.*)\treach (.*?); tests([^;]*)(?:; uses([^;]*))?(?:; globs(.*))?$")
BRACE = re.compile(r"tests/([a-z0-9_]*)\{([a-z0-9_,]+)\}([a-z0-9_]*)\.rs")
PATH = re.compile(r"(?<![\w./-])((?:[\w.-]+/)+[\w.-]+)")
ROOT_TEST = re.compile(r"tests/([a-z0-9_]+)\.rs")
RUNNER_ROWS = re.compile(r"^gen     precompiled tables for the tier configurations$")


def load_tests_reach():
    spec = importlib.util.spec_from_file_location("check_tests_reach", os.path.join(HERE, "check_tests_reach.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def read_listing(stream):
    """(kind, label, scopes, tests, lanes, reads) of each row and gap, in order."""
    rows = []
    for line in stream:
        m = ROW.match(re.sub(r"\x1b\[[0-9;]*m", "", line.rstrip("\n")))
        if m:
            rows.append((m.group(1), m.group(2), m.group(3).split(), m.group(4).split(), (m.group(5) or "").split(),
                         (m.group(6) or "").split()))
    if not rows:
        sys.exit("check_row_reach.py: no `plan  <row>\\treach ...` line on stdin (YAKOGL_CHECK_PLAN=reach)")
    return rows


def scopes_of(paths):
    out = subprocess.run([os.path.join(HERE, "check.sh"), "--scope-of"] + sorted(paths),
                         capture_output=True, text=True, check=True).stdout
    return {line.split()[0]: line.split()[1:] for line in out.splitlines() if line.strip()}


class Change:
    """check.sh --changed for a set of changed paths: SCOPES and TEST_TARGETS."""

    def __init__(self, paths, scopes, tests_reach):
        self.paths = list(paths)
        self.path_scopes = scopes
        # check.sh sorts the paths' scope lines, not the words: its log names
        # them in that order
        self.scopes = " ".join(sorted({" ".join(scopes[p]) for p in self.paths})).split()
        self.targets = None  # None: no tests scope; "ALL"; or a list
        if "all" in self.scopes:
            self.scopes = ["all"]
            return
        if "tests" in self.scopes:
            t = tests_reach().main([p for p in self.paths if "tests" in scopes[p]]).split()
            if t == ["WIDEN"]:
                self.scopes = ["all"]
            elif t in ([], ["ALL"]):
                self.targets = "ALL"
            else:
                self.targets = sorted(set(t))

    def wanted(self, row_scopes, row_tests):
        if self.scopes == ["all"]:
            return True
        if row_tests and self.targets:
            if self.targets == "ALL" or set(row_tests) & set(self.targets):
                return True
        return any(s == "all" or s in self.scopes for s in row_scopes)

    def reached(self, row_reads):
        """A row that declares its reads: a changed path its globs match
        (tools/check_reads.py, as check.sh's wanted() asks it)."""
        return any(check_reads.declared(p, row_reads) for p in self.paths)


def commands(tracked):
    """{label: the tracked files its command and its input key name} of the
    rows of the check.rows files (tools/check_rows.py --blocks; none when the
    collector refuses the tree, whose own row then fails)."""
    out = subprocess.run([sys.executable, "-I", os.path.join(HERE, "check_rows.py"), "--blocks"],
                         capture_output=True, text=True)
    rows = [line.split("\x1f") for line in out.stdout.splitlines()] if out.returncode == 0 else []
    files = {}
    for f in rows:
        if len(f) <= 11:
            continue
        names = (set(f[11:]) | set(f[8].split())) & tracked
        for w in f[5].split()[1:]:
            if w.startswith(":(glob)"):
                names |= {t for t in tracked if fnmatch.fnmatchcase(t, w[len(":(glob)"):])}
            else:
                names |= {t for t in tracked if t == w or t.startswith(w.rstrip("/") + "/")}
        files[f[2]] = names
    return files


def named(label, tests, tracked, words=()):
    """The tracked files a row names: its test targets, the paths in its label
    and the words of its command."""
    files = {"tests/%s.rs" % t for t in tests} | set(words)
    for m in BRACE.finditer(label):
        files |= {"tests/%s%s%s.rs" % (m.group(1), x, m.group(3)) for x in m.group(2).split(",")}
    files |= set(PATH.findall(label))
    return files & tracked


def main(argv):
    module = []

    def tests_reach():
        if not module:
            module.append(load_tests_reach())
        return module[0]

    if argv == ["--own-files"]:
        rows = read_listing(sys.stdin)
        out = subprocess.run(["git", "ls-files"], capture_output=True, text=True, check=True).stdout
        tracked = set(out.splitlines())
        words = commands(tracked)
        pairs = [(label, s, t, f, rd) for kind, label, s, t, _, rd in rows if kind == "plan"
                 for f in sorted(named(label, t, tracked, words.get(label, ())))]
        scopes = scopes_of({p[3] for p in pairs})
        bad = []
        for label, s, t, f, rd in pairs:
            root = ROOT_TEST.fullmatch(f)
            # a changed root tests/<t>.rs reaches <t> whenever it has the tests scope
            if root and root.group(1) in t and "tests" in scopes[f]:
                continue
            change = Change([f], scopes, tests_reach)
            if not (change.reached(rd) if rd else change.wanted(s, t)):
                bad.append((label, f))
        print("checked %d" % len(pairs))
        for label, f in bad:
            print("%s: a change of it does not plan '%s' (path scopes '%s')" % (f, label, " ".join(scopes[f])))
        return 1 if bad else 0
    if argv[:1] == ["--plan"] and len(argv) > 1:
        rows = read_listing(sys.stdin)
        sys.stdout.write(plan_text(rows, Change(argv[1:], scopes_of(set(argv[1:])), tests_reach)))
        return 0
    if argv[:1] == ["--plans"] and len(argv) > 2:
        rows = read_listing(sys.stdin)
        sets = [a.split() for a in argv[2:]]
        scopes = scopes_of({p for paths in sets for p in paths})
        for n, paths in enumerate(sets, 1):
            with open(os.path.join(argv[1], str(n)), "w") as f:
                f.write(plan_text(rows, Change(paths, scopes, tests_reach)))
        return 0
    if argv[:1] == ["--lanes"] and len(argv) > 1:
        return lanes_check(read_listing(sys.stdin), argv[1:])
    sys.exit(__doc__)


def lanes_check(rows, plans):
    """Each plan's every planned row that reads a lane (r:NAME, the listing's
    `uses`) comes after a planned row that writes it (w:NAME)."""
    lanes = {label: ls for _, label, _, _, ls, _ in rows}
    bad = []
    for path in plans:
        written = set()
        with open(path) as f:
            for line in f:
                m = re.match(r"^plan  (.*?)(\t.*)?$", re.sub(r"\x1b\[[0-9;]*m", "", line.rstrip("\n")))
                if not m:
                    continue
                ls = lanes.get(m.group(1), [])
                for u in ls:
                    if u.startswith("r:") and u != "r:tree" and u[2:] not in written:
                        bad.append("%s: '%s' reads lane %s, and no planned row before it writes it"
                                   % (path, m.group(1), u[2:]))
                written |= {u[2:] for u in ls if u.startswith("w:")}
    print("lanes: %d plan(s)" % len(plans))
    for b in bad:
        print(b)
    return 1 if bad else 0


def plan_text(rows, change):
    """check.sh's plan of the change, as --plan prints it."""
    out = []
    n_ok = n_gap = n_skip = 0
    skipped = {}  # lane: the last writer skipped (check.sh's lane_writers)

    def planned(label, lanes):
        nonlocal n_ok, n_skip
        for u in lanes:
            if u.startswith("r:") and u != "r:tree" and u[2:] in skipped:
                w_label, w_lanes = skipped.pop(u[2:])
                n_skip -= 1
                planned(w_label, w_lanes)
        for u in lanes:
            if u.startswith("w:"):
                skipped.pop(u[2:], None)
        out.append("plan  %s" % label)
        n_ok += 1

    for kind, label, s, t, lanes, reads in rows:
        if RUNNER_ROWS.match(label):
            continue
        if not (change.reached(reads) if reads else change.wanted(s, t)):
            out.append("skip  %s" % label)
            n_skip += 1
            for u in lanes:
                if u.startswith("w:") and u != "w:tree":
                    skipped[u[2:]] = (label, lanes)
        elif kind == "gap":
            out.append("gap   %s" % label)
            n_gap += 1
        else:
            planned(label, lanes)
    scopes = " ".join(change.scopes)
    out.append("check.sh: --changed HEAD: %d path(s), scopes: %s%s" % (len(change.paths), scopes,
                                                                     "" if scopes == "all" else " "))
    if scopes == "all":
        for p in change.paths:
            if "all" in change.path_scopes[p]:
                out.append("      every row: %s" % p)
            elif "tests" in change.path_scopes[p]:
                out.append("      every row: %s (read outside tests/)" % p)
    if isinstance(change.targets, list):
        out.append("check.sh: tests scope: targets %s" % " ".join(change.targets))
    out.append("check.sh: %d ok, 0 failed, %d gap(s) (from tools/check_row_reach.py), %d skipped (--changed HEAD, scopes: %s%s)"
               % (n_ok, n_gap, n_skip, scopes, "" if scopes == "all" else " "))
    return "".join(line + "\n" for line in out)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
