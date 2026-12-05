#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Group a dEQP-GLES3 not-pass list into issue drafts (markdown on stdout).

  gles3-triage.py NOTPASS.tsv [--host docs/es3/host-gles3-tip.tsv]
                  [--gpu vivante] [--table tools/cts/imx8mp-gles3-tree.txt]
                  [--depth 4] [--examples 5]

NOTPASS.tsv: one case per line, "<outcome>\\t<case>[\\t<message>[\\t<family>]]" (the
shape of docs/es3/am62p-gles3-notpass.tsv, with an optional 4th column, the
cause-family id such as 'RC1-int-mix' or '#1285-watchdog'), or
"[<record>:]<outcome> <case>" (the shape of docs/es3/pi4-gles3-fails.tsv).
Lines starting with '#' are headers. Rows with three columns parse as before.

Cause families:
  --families RULES --apply OUT.tsv   write a copy of the input (headers kept)
        with the 4th column filled. A row that already has a family keeps it;
        a row no rule matches gets 'unassigned'. RULES
        (tools/cts/am62p-gles3-families.txt): non-comment lines
        "<family-id>\\t<comma-separated case globs>[\\t<message regex>]"; the
        first line whose glob matches the case (and whose regex, re.search,
        matches the message) wins. In RULES a line is a comment when it starts
        with '#' not followed by a digit (so '#1285-watchdog' is a family id).
  --check   exit 1 and list the rows with an empty outcome or an empty or
        'unassigned' family (a missing 4th column counts as empty). Otherwise
        print "family<TAB>count" per family, most rows first, then
        "total<TAB>N" (N = the non-comment rows). The table is what the
        family counts of docs/es3-cts-failures.md are compared with.
  When the input has a family column and --depth is not given, the markdown
  groups by family (with each family's count) instead of by dEQP path.

Stale class (on by default; --stale RULES reads the rules from a file instead
of the built-in STALE_RULES below, --no-stale turns it off): the not-pass list
holds rows from older builds, and a fix merged since then is expected to flip
some of them on the board rerun. A stale rule is a family rule line with a 4th
column, the commit expected to fix it:
  "<family-id>\t<comma-separated case globs>\t<message regex or ->\t<commit>"
<commit> is a sha, a sha with its commit date ("02c5c9af@2026-11-27", used when
git does not know the sha), or "pending:<item>" (the fix is not on main yet:
the rule never makes a row stale). A row's build comes from the NOTPASS header
lines "# rows A-B: build <sha>, run <date>[/<day>]" (row ranges of the image
table, --tree, default tools/cts/am62p-gles3-tree.txt, counted from 0). A row
whose case glob and message regex (re.search) match a rule is stale when its
build is older than the rule's commit: a proper git ancestor of it when git
knows both, otherwise the build's date (git's commit date, else BUILD_DATES, else
the header's last run day) is before the commit's date. The first such rule wins.
NotSupported rows are never stale (a fix does not add the extension). A row
built at or after the commit, or one no rule matches, stays open. When the
input has build headers, the report prints the stale and open totals (and the
stale rows per rule), and each group holding stale rows prints its stale and
open counts as "- stale: expected flip on rerun (<commit>): <family> <n>";
its suggested title counts only the open rows. Without build headers, or with
--no-stale, the output is the same as before the class existed.

A group is the case's dEQP path under "dEQP-GLES3." cut at --depth levels
(default 4, e.g. functional.texture.filtering.2d).

Host cross-reference: docs/es3/host-gles3-tip.tsv has one row per
(gpu, group) with pass/fail/notsupported/crash/other counts, only for the
two-level groups ("functional.texture"), not per case. Each case takes the
verdict of its host group: "host-also-fails" when the host has fails/crashes
and no pass (likely GL core / shader compiler, not GPU-specific),
"board-only" when the host has passes and no fail/crash/other, "host-mixed"
otherwise, "host-notsupported" / "host-unknown" when it has no data. The
host's render verdicts are meaningless (host-only run): only the non-render
groups are a firm guide.

Table: each case is mapped to the first entry (line, counting from 0, of the
non-comment lines) whose comma-separated glob filters match it, shown as eNN.
"""
import argparse
import collections
import fnmatch
import os
import re
import subprocess
import sys

PREFIX = "dEQP-GLES3."
LINE_RE = re.compile(r"^(?:(\S+?):)?([A-Za-z]+)\s+(dEQP-\S+)")


def parse_notpass(path):
    rows = []
    with open(path, encoding="utf-8", errors="replace") as f:
        for raw in f:
            line = raw.rstrip("\n")
            if not line.strip() or line.startswith("#"):
                continue
            if "\t" in line:
                p = line.split("\t")
                rows.append((p[0].strip(), p[1].strip() if len(p) > 1 else "",
                             p[2].strip() if len(p) > 2 else "",
                             p[3].strip() if len(p) > 3 else ""))
            else:
                m = LINE_RE.match(line)
                if not m:
                    sys.exit(f"{path}: unrecognised row: {line[:80]}")
                rows.append((m.group(2), m.group(3), "", ""))
    return rows


def has_family_column(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        for raw in f:
            line = raw.rstrip("\n")
            if line.strip() and not line.startswith("#") and line.count("\t") >= 3:
                return True
    return False


def parse_families(path):
    """[(family, [globs], regex or None)] in file order."""
    rules = []
    with open(path, encoding="utf-8") as f:
        for n, raw in enumerate(f, 1):
            line = raw.rstrip("\n")
            if not line.strip() or (line.startswith("#") and not re.match(r"#\d", line)):
                continue
            p = line.split("\t")
            if len(p) < 2 or not p[0].strip() or not p[1].strip():
                sys.exit(f"{path}:{n}: need <family>TAB<globs>[TAB<regex>]")
            rx = re.compile(p[2]) if len(p) > 2 and p[2] else None
            rules.append((p[0].strip(), [g.strip() for g in p[1].split(",") if g.strip()], rx))
    return rules


def family_of(rules, case, msg):
    for fam, globs, rx in rules:
        if any(fnmatch.fnmatchcase(case, g) for g in globs) and (rx is None or rx.search(msg)):
            return fam
    return "unassigned"


def apply_families(src, rules, out):
    with open(src, encoding="utf-8", errors="replace") as f, \
            open(out, "w", encoding="utf-8") as o:
        for raw in f:
            line = raw.rstrip("\n")
            if not line.strip() or line.startswith("#"):
                o.write(line + "\n")
                continue
            if "\t" in line:
                p = line.split("\t")
            else:
                m = LINE_RE.match(line)
                if not m:
                    sys.exit(f"{src}: unrecognised row: {line[:80]}")
                p = [m.group(2), m.group(3)]
            while len(p) < 4:
                p.append("")
            if not p[3].strip():
                p[3] = family_of(rules, p[1].strip(), p[2].strip())
            o.write("\t".join(p[:4]) + "\n")


def check(rows):
    bad = [r for r in rows if not r[0] or not r[3] or r[3] == "unassigned"]
    if bad:
        print(f"check: {len(bad)} of {len(rows)} rows lack an outcome or a family:",
              file=sys.stderr)
        for o, c, _m, fam in bad:
            print(f"  [{o or '<empty outcome>'}] [{fam or '<empty family>'}] {c}", file=sys.stderr)
        return 1
    cnt = collections.Counter(r[3] for r in rows)
    for fam, n in sorted(cnt.items(), key=lambda kv: (-kv[1], kv[0])):
        print(f"{fam}\t{n}")
    print(f"total\t{len(rows)}")
    return 0


HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
DEFAULT_TREE = os.path.join(HERE, "am62p-gles3-tree.txt")

# Families of the AM62P not-pass list that a fix on main covers (rows recorded
# before it are expected to flip on rerun). The 3D cases follow
# fix-3d-default (native 3D textures by default, merged as 00d2b81d1, #1285).
STALE_RULES = """\
stale-2d-array-stacked\tdEQP-GLES3.functional.texture.filtering.2d_array.*,dEQP-GLES3.functional.texture.shadow.2d_array.*\t-\t02c5c9af@2026-11-27
stale-vertex-2d-array\tdEQP-GLES3.functional.texture.vertex.2d_array.*\t-\t2df189df@2026-11-12
stale-swizzle\tdEQP-GLES3.functional.texture.swizzle.*\t-\t2df189df@2026-11-12
stale-texformat-compile\tdEQP-GLES3.functional.texture.format.*\tFailed to compile shader program at glsTextureTestUtil\\.cpp\teef6e35c@2026-11-22
stale-units-compile\tdEQP-GLES3.functional.texture.units.*\tCompile failed at sglrGLContext\\.cpp\teef6e35c@2026-11-22
stale-draw-random\tdEQP-GLES3.functional.draw.random.*\t-\t381b0f09@2026-10-27
stale-vertex-arrays\tdEQP-GLES3.functional.vertex_arrays.*\t-\t381b0f09@2026-10-27
stale-attribute-location\tdEQP-GLES3.functional.attribute_location.*\t-\t381b0f09@2026-10-27
stale-3d-default\tdEQP-GLES3.functional.texture.filtering.3d.*,dEQP-GLES3.functional.texture.vertex.3d.*,dEQP-GLES3.functional.texture.mipmap.3d.*\t-\t00d2b81d1@2026-12-02
"""
# Commit dates of the builds in the AM62P TSV's headers, for when git does not
# know them (a shallow or a git-less copy): b25997e4's rows ran on 2026-11-27,
# the day 02c5c9af merged, so the run day alone cannot order them.
BUILD_DATES = {"b25997e4": "2026-11-21"}
BUILD_RE = re.compile(r"^#\s*rows\s+(\d+)(?:-(\d+))?:\s*build\s+([0-9a-fA-F]{7,40})"
                      r"(?:,\s*run\s+(\d{4}-\d{2}-\d{2})((?:/\d{1,2})*))?")
DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
NUMBERING_RE = re.compile(r"^#\s*(?:tree\s+)?numbering:\s*(\d+)\s*rows", re.I)
# The TSV's per-row ranges of the 46-row tree (before 6f58ed4bf split texture.shadow
# and texture.vertex) -> rows of the current 49-row tree. Rows 0-38 are unchanged.
OLD46_TO_NEW = {39: (39, 41), 40: (42, 43), 41: (44, 44), 42: (45, 45), 43: (46, 46),
                44: (47, 47), 45: (48, 48)}


def parse_stale(lines, where):
    """[(family, [globs], regex or None, sha, date or '')]; sha 'pending:...' never stale."""
    rules = []
    for n, raw in enumerate(lines, 1):
        line = raw.rstrip("\n")
        if not line.strip() or (line.startswith("#") and not re.match(r"#\d", line)):
            continue
        p = line.split("\t")
        if len(p) < 4 or not p[0].strip() or not p[1].strip() or not p[3].strip():
            sys.exit(f"{where}:{n}: need <family>TAB<globs>TAB<regex or ->TAB<commit>")
        rx = p[2].strip()
        commit = p[3].strip()
        sha, _, date = commit.partition("@")
        if date and not DATE_RE.match(date):
            sys.exit(f"{where}:{n}: commit date must be YYYY-MM-DD: {commit}")
        if not sha.startswith("pending:") and not re.fullmatch(r"[0-9a-fA-F]{7,40}", sha):
            sys.exit(f"{where}:{n}: commit must be a sha[@date] or pending:<item>: {commit}")
        rules.append((p[0].strip(), [g.strip() for g in p[1].split(",") if g.strip()],
                      None if rx in ("", "-") else re.compile(rx), sha, date))
    return rules


def _numbering(path, ranges, ntree):
    """Row count of the tree the TSV's ranges are numbered against: its
    '# numbering: N rows' header, else inferred (one whole run 0..45 is the
    46-row tree, any row above 45 the 49-row one); a range that could be
    either numbering stops the tool."""
    decl = None
    with open(path, encoding="utf-8", errors="replace") as f:
        for raw in f:
            m = NUMBERING_RE.match(raw)
            if m:
                decl = int(m.group(1))
    top = max((b for _, b in ranges), default=0)
    if decl is None:
        if top <= 38 or top >= 46:
            decl = ntree
        elif top == 45 and min(a for a, _ in ranges) == 0:
            decl = 46
        else:
            sys.exit(f"{path}: row ranges up to {top} fit both the 46-row and the 49-row tree "
                     "numbering; add a header line '# numbering: 46 rows' or '# numbering: 49 rows'")
    if decl == ntree and top <= 38:
        return decl  # rows 0-38 are the same in both numberings (and in a test fixture's tree)
    if decl not in (46, 49):
        sys.exit(f"{path}: numbering: {decl} rows is not a known tree (46 or 49)")
    if decl == 49 and ntree != 49 or decl == 46 and top > 45:
        sys.exit(f"{path}: rows up to {top} do not fit numbering {decl} rows (tree has {ntree})")
    return decl


def parse_builds(path, ntree=49):
    """[(first row, last row, build sha, last run day or '')] from the header lines,
    in the rows of the current tree (a 46-row numbering is mapped to it)."""
    out = []
    with open(path, encoding="utf-8", errors="replace") as f:
        for raw in f:
            if not raw.startswith("#"):
                continue
            m = BUILD_RE.match(raw)
            if not m:
                continue
            a = int(m.group(1))
            run = m.group(4) or ""
            if run and m.group(5):  # 2026-10-13/14 -> 2026-10-14
                run = run[:8] + "%02d" % int(m.group(5).split("/")[-1])
            out.append((a, int(m.group(2) or a), m.group(3), run))
    if out and _numbering(path, [(a, b) for a, b, _, _ in out], ntree) == 46:
        def new(r, hi):
            return OLD46_TO_NEW[r][1 if hi else 0] if r >= 39 else r
        out = [(new(a, 0), new(b, 1), sha, run) for a, b, sha, run in out]
    return out


_GIT = {}


def _git(*args):
    if args not in _GIT:
        try:
            r = subprocess.run(["git", "-c", "safe.directory=*", "-C", ROOT, *args],
                               capture_output=True, text=True)
            _GIT[args] = r.stdout.strip() if r.returncode == 0 else None
        except OSError:
            _GIT[args] = None
    return _GIT[args]


def _resolve(sha):
    return _git("rev-parse", "--verify", "--quiet", sha + "^{commit}")


def _ancestor(a, b):
    return _git("merge-base", "--is-ancestor", a, b) is not None


def older_than(build, run, sha, date):
    """True when the build (run on `run`) predates commit `sha` (dated `date`)."""
    if sha.startswith("pending:"):
        return False
    b, c = _resolve(build), _resolve(sha)
    if b and c:
        return b != c and _ancestor(b, c)
    fix_day = (_git("show", "-s", "--format=%cs", c) if c else None) or date
    build_day = (_git("show", "-s", "--format=%cs", b) if b else None) \
        or next((d for k, d in BUILD_DATES.items() if build.startswith(k) or k.startswith(build)), run)
    return bool(fix_day and build_day and build_day < fix_day)


def stale_of(rules, builds, ents, case, msg):
    """(family, commit) of the first stale rule covering the row, else None."""
    e = find_entry(ents, case)
    if e is None:
        return None
    for a, b, build, run in builds:
        if a <= e <= b:
            break
    else:
        return None
    for fam, globs, rx, sha, date in rules:
        if any(fnmatch.fnmatchcase(case, g) for g in globs) and (rx is None or rx.search(msg)) \
                and older_than(build, run, sha, date):
            return fam, sha
    return None


def parse_host(path, gpu):
    """group -> (pass, fail, notsupported, crash, other) for one gpu."""
    out = {}
    cols = None
    with open(path, encoding="utf-8") as f:
        for raw in f:
            line = raw.rstrip("\n")
            if not line.strip() or line.startswith("#"):
                continue
            p = line.split("\t")
            if p[0] == "gpu":
                cols = p
                continue
            if cols is None or p[0] != gpu:
                continue
            d = dict(zip(cols, p))
            out[d["group"]] = tuple(int(d[k]) for k in
                                    ("pass", "fail", "notsupported", "crash", "other"))
    if not out:
        sys.exit(f"{path}: no rows for gpu '{gpu}'")
    return out


def host_verdict(counts):
    if counts is None:
        return "host-unknown"
    p, f, _ns, c, o = counts
    if f + c > 0 and p == 0:
        return "host-also-fails"
    if p > 0 and f + c + o == 0:
        return "board-only"
    if p == 0 and f + c + o == 0:
        return "host-notsupported"
    return "host-mixed"


def parse_table(path):
    ents = []
    with open(path, encoding="utf-8") as f:
        for raw in f:
            line = raw.strip()
            if line and not line.startswith("#"):
                ents.append([g for g in line.split(",") if g])
    return ents


def find_entry(ents, case):
    for i, pats in enumerate(ents):
        if any(fnmatch.fnmatchcase(case, g) for g in pats):
            return i
    return None


def host_group(host, rel):
    """Longest host group that is a dotted prefix of rel."""
    parts = rel.split(".")
    for n in range(len(parts), 0, -1):
        g = ".".join(parts[:n])
        if g in host:
            return host[g]
    return None


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("notpass")
    ap.add_argument("--host")
    ap.add_argument("--gpu", default="vivante", help="host gpu column (default vivante)")
    ap.add_argument("--table")
    ap.add_argument("--depth", type=int, default=None)
    ap.add_argument("--families", help="family rule file (am62p-gles3-families.txt)")
    ap.add_argument("--apply", metavar="OUT.tsv", help="with --families: write the 4-column copy")
    ap.add_argument("--check", action="store_true", help="every row has an outcome and a family")
    ap.add_argument("--stale", metavar="RULES", help="stale rule file (default: built-in STALE_RULES)")
    ap.add_argument("--no-stale", action="store_true", help="no stale class")
    ap.add_argument("--tree", help="image table of the build header rows (default am62p-gles3-tree.txt)")
    ap.add_argument("--examples", type=int, default=5)
    a = ap.parse_args()
    if a.depth is not None and a.depth < 1:
        sys.exit("--depth must be >= 1")
    if bool(a.apply) != bool(a.families):
        sys.exit("--families and --apply go together")
    if a.apply:
        apply_families(a.notpass, parse_families(a.families), a.apply)
        return 0

    rows = parse_notpass(a.notpass)
    if a.check:
        return check(rows)
    by_family = a.depth is None and has_family_column(a.notpass)
    if a.depth is None:
        a.depth = 4
    host = parse_host(a.host, a.gpu) if a.host else None
    ents = parse_table(a.table) if a.table else None

    srules = None
    builds = [] if a.no_stale else parse_builds(a.notpass, len(parse_table(a.tree or DEFAULT_TREE)))
    if builds:
        if a.stale:
            with open(a.stale, encoding="utf-8") as f:
                srules = parse_stale(f.readlines(), a.stale)
        else:
            srules = parse_stale(STALE_RULES.splitlines(), "STALE_RULES")
        tree = parse_table(a.tree or DEFAULT_TREE)
    nstale = collections.Counter()

    groups = collections.OrderedDict()
    for outcome, case, msg, fam in rows:
        rel = case[len(PREFIX):] if case.startswith(PREFIX) else case
        key = (fam or "unassigned") if by_family else ".".join(rel.split(".")[:a.depth])
        g = groups.setdefault(key, {"cases": [], "out": collections.Counter(),
                                    "ent": collections.Counter(),
                                    "host": collections.Counter(),
                                    "msg": collections.Counter()})
        g["cases"].append(case)
        st = stale_of(srules, builds, tree, case, msg) \
            if srules and outcome != "NotSupported" else None
        if st:
            g.setdefault("stale", collections.Counter())[st] += 1
            nstale[st] += 1
        g["out"][outcome] += 1
        if msg and msg != outcome:
            g["msg"][msg[:100]] += 1
        if ents is not None:
            e = find_entry(ents, case)
            g["ent"]["e%02d" % e if e is not None else "none"] += 1
        if host is not None:
            g["host"][host_verdict(host_group(host, rel))] += 1

    order = sorted(groups, key=lambda k: (-len(groups[k]["cases"]), k))
    print(f"# dEQP-GLES3 not-pass triage: {len(rows)} cases in {len(groups)} groups "
          f"({'by family' if by_family else 'depth %d' % a.depth})\n")
    print(f"Input: `{a.notpass}`" + (f"; host: `{a.host}` (gpu {a.gpu})" if host else "")
          + (f"; table: `{a.table}`" if ents is not None else "") + "\n")
    if srules is not None:
        ns = sum(nstale.values())
        print("Stale and open (stale: a fix merged after the row's build, expected flip on rerun):\n")
        print(f"- stale: {ns}")
        for (fam, sha), c in sorted(nstale.items(), key=lambda kv: (-kv[1], kv[0])):
            print(f"  - {fam}: {c} (stale: expected flip on rerun ({sha}))")
        print(f"- open: {len(rows) - ns}")
        print(f"- total: {len(rows)}\n")
    for k in order:
        g = groups[k]
        n = len(g["cases"])
        mix = ", ".join(f"{o} {c}" for o, c in g["out"].most_common())
        dom = g["out"].most_common(1)[0][0]
        print(f"## {k}\n")
        print(f"- cases: {n}")
        if by_family:
            print(f"- family: {k} ({n})")
        print(f"- verdicts: {mix}")
        stale = g.get("stale")
        nopen = n - sum(stale.values()) if stale else n
        if stale:
            for (fam, sha), c in sorted(stale.items()):
                print(f"- stale: expected flip on rerun ({sha}): {fam} {c}")
            print(f"- open: {nopen}")
        if ents is not None:
            print("- table entries: " + ", ".join(f"{e} ({c})" for e, c in sorted(g["ent"].items())))
        if host is not None:
            h = g["host"]
            print(f"- host-also-fails: {h['host-also-fails']}")
            print(f"- board-only: {h['board-only']}")
            rest = ", ".join(f"{v} {c}" for v, c in sorted(h.items())
                             if v not in ("host-also-fails", "board-only"))
            if rest:
                print(f"- other host: {rest}")
        if g["msg"]:
            print("- messages: " + "; ".join(f"`{m}` ({c})" for m, c in g["msg"].most_common(3)))
        print("- examples:")
        for c in sorted(g["cases"])[:a.examples]:
            print(f"  - `{c}`")
        scope = "GL core / shader compiler" if host is not None and \
            g["host"]["host-also-fails"] * 2 > n else "GPU"
        if stale and nopen == 0:
            print("- suggested title: none (every row stale)\n")
        else:
            print(f"- suggested title: `dEQP-GLES3 {k}: {nopen} {dom} cases ({scope})`\n")


if __name__ == "__main__":
    sys.exit(main() or 0)
