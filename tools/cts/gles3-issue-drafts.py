#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Draft the #313 and #1285 comments and the new cause-family issues (markdown).

  tools/cts/gles3-issue-drafts.py --tsv TSV
      [--tree tools/cts/am62p-gles3-tree.txt]
      [--mustpass tools/cts/gles3-mustpass.txt]
      [--families tools/cts/am62p-gles3-families]
      [--doc docs/es3-cts-failures.md] [--build SHA]
      [--issue FAMILY=NUMBER]... [--examples N]

It reads an AM62P dEQP-GLES3 not-pass TSV ("<outcome> TAB <case> TAB
<message> [TAB <family>]"; a session's gles3-notpass.py output names the
build per row range of the tree in "# rows SPEC: build X, run Y" lines, and
`slices.py families --board am62p --set gles3 --rules
tools/cts/am62p-gles3-families --tsv` prints the list of the slices with its
families and no such lines) and prints three drafts, each
under a "## Draft N" heading. Nothing is posted and gh is never run.

  1. The #313 comment: the build commit, the image count (the tree's filter
     rows), the five counts Pass, Fail, NotSupported, QualityWarning and
     NoResult and their sum (Pass = mustpass cases minus the TSV rows; the sum
     is the mustpass count), the families with their counts and issue links,
     and the row ranges with their build commits and run dates. The base build
     is --build, else the build of the most tree rows; a range on another
     build is marked as a rerun row.
  2. The #1285 comment: the rows whose cause is the 3D mipmap hang or the
     watchdog (a family naming 1285 or watchdog, or a message naming
     watchdog, hang, timeout or a GPU reset), per tree row with its build and
     their outcomes, and the cases.
  3. For each family without an issue number ('unassigned', the rows no
     rule names, is listed but not drafted): a title and a body with the
     count by outcome, the tree rows, the first --examples case names (5),
     the first message, the dEQP sites ("at file.cpp:N" of the messages), the
     yakogl file:line sites of docs/es3-cts-failures.md and the cause text
     of the family (its family file, or the comment of its rule).

--families is a directory of family files (slices.py families: one
`<family>.txt` each, its '#' lines the cause) or a rule file of
gles3-triage.py's form. A row's family is its 4th column; when that is empty,
the first matching rule of a rule file (gles3-triage.py's parse_families /
family_of), else 'unassigned'. A family has an issue number when --issue
names it, else when the "Issue" column of a "## AM62P failures by cause
family" table of the doc gives one, else the first #NNN of its family file's
cause text, else when its id holds #NNN. Sites come from that table's
"Sites" column or the family file's cause text, from the doc's lines that
name the family id, and for an RCn-/Tn-/Gn- family from the doc's "### RCn."
section.

Redaction: the drafts are printed only when they hold no IPv4 or IPv6
literal, no /dev/tty or /dev/serial path and no user@host form (the
built-in check), and when tools/cts/check-redaction.py, if it is there,
passes them too (run with --files on a copy under $TMPDIR).

Exit 0: the drafts are printed. 1: the counts do not add up (more TSV rows
than mustpass cases, a case twice, a case outside the mustpass list, a case
no tree row selects) or the redaction check refused; the reasons go to
stderr and nothing to stdout. 2: an input is missing or unreadable, or the
usage is wrong. Python standard library only. Self-test:
tools/cts/gles3-issue-drafts-selftest.sh.
"""
import argparse
import collections
import importlib.util
import ipaddress
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
OUTCOMES = ("Fail", "NotSupported", "QualityWarning", "NoResult")
HANG_FAMILY = re.compile(r"1285|watchdog", re.I)
HANG_MSG = re.compile(r"watchdog|\bhang|time ?out|timed out|gpu reset", re.I)
DEQP_SITE = re.compile(r"\bat ([\w./-]+\.(?:cpp|hpp|c|h|inl)):(\d+)")
YAKO_SITE = re.compile(r"((?:src|driver|capi|tests|tools)/[\w./-]+\.(?:rs|c|h|py|sh|toml)):(\d+(?:-\d+)?)")
DOC_TABLE = "## AM62P failures by cause family"
UNASSIGNED = "unassigned"
RC_ID = re.compile(r"^(RC\d+|T\d+|G\d+)-")

# The built-in redaction classes. The patterns are written so that this file
# holds no literal of any class (the tree's own redaction scans read it).
DEV = "/" + "dev" + "/"
RE_V4 = re.compile(r"(?<![\w.])\d{1,3}(?:\.\d{1,3}){3}(?![\w.])")
RE_V6 = re.compile(r"(?<![\w:.])(?:[0-9A-Fa-f]{0,4}:){2,7}[0-9A-Fa-f]{0,4}(?![\w:.])")
RE_DEV = re.compile(re.escape(DEV) + r"(?:tty|serial/)\S*")
RE_USERHOST = re.compile(r"(?<![\w.$/-])[A-Za-z_][\w.-]*@[A-Za-z0-9][\w-]*(?:\.[\w-]+)*")


def load(mod, filename):
    path = os.path.join(HERE, filename)
    spec = importlib.util.spec_from_file_location(mod, path)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


triage = load("gles3_triage", "gles3-triage.py")
cgt = load("check_gles3_tree", "check-gles3-tree.py")
grows = load("gles3_rows", "gles3_rows.py")


class InputError(Exception):
    pass


def read_text(path, what):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError as e:
        raise InputError("cannot read the %s %s: %s" % (what, path, e.strerror))


def num(n):
    return "{:,}".format(n)


def by_outcome(counter):
    """'2 Fail, 1 NoResult' in the OUTCOMES order, other outcomes after."""
    keys = [o for o in OUTCOMES if counter.get(o)] + sorted(o for o in counter if o not in OUTCOMES)
    return ", ".join("%s %s" % (num(counter[o]), o) for o in keys)


def rows_spec(indices):
    idx, out, k = sorted(set(indices)), [], 0
    while k < len(idx):
        j = k
        while j + 1 < len(idx) and idx[j + 1] == idx[j] + 1:
            j += 1
        out.append(str(idx[k]) if j == k else "%d-%d" % (idx[k], idx[j]))
        k = j + 1
    return ",".join(out)


# ---- the doc ----

def doc_table(doc):
    """{family: (sites text, issue number or None)} of the doc's AM62P cause-family table."""
    out, inside, cols = {}, False, None
    for line in doc.splitlines():
        if line.startswith("## "):
            inside = line.strip() == DOC_TABLE
            continue
        if not inside or not line.startswith("|"):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if cols is None:
            cols = [c.lower() for c in cells]
            continue
        if set("".join(cells)) <= set("-: "):
            continue
        rec = dict(zip(cols, cells))
        fam = rec.get("family", "").strip("`* ")
        if not fam or fam.lower() == "total":
            continue
        m = re.search(r"#(\d+)", rec.get("issue", ""))
        out[fam] = (rec.get("sites", ""), m.group(1) if m else None)
    return out


def doc_sites(doc, fam, table):
    """The yakogl file:line sites the doc gives for a family, in doc order."""
    texts = []
    if fam in table:
        texts.append(table[fam][0])
    word = re.compile(r"(?<![\w-])" + re.escape(fam) + r"(?![\w-])")
    texts += [l for l in doc.splitlines() if word.search(l)]
    m = RC_ID.match(fam)
    if m:
        head = re.compile(r"^### " + re.escape(m.group(1)) + r"\.")
        inside = False
        for l in doc.splitlines():
            if l.startswith("#"):
                inside = bool(head.match(l))
                continue
            if inside:
                texts.append(l)
    seen = []
    for t in texts:
        for s in YAKO_SITE.finditer(t):
            site = "%s:%s" % (s.group(1), s.group(2))
            if site not in seen:
                seen.append(site)
    return seen


def family_texts(path):
    """{family: the cause text of its family file}: the '#' lines after the
    SPDX lines and the title, up to the first rule line."""
    out = {}
    for name in sorted(os.listdir(path)):
        if not name.endswith(".txt"):
            continue
        text = []
        for line in read_text(os.path.join(path, name), "family file").splitlines()[3:]:
            if not line.startswith("#"):
                break
            text.append(line.lstrip("#").strip())
        out[name[:-4]] = " ".join(t for t in text if t)
    return out


def rule_notes(path):
    """{family: the '#' comment lines just above its first rule line}, or
    for a directory of family files their cause texts."""
    out, notes = {}, []
    if path and os.path.isdir(path):
        return family_texts(path)
    if not path or not os.path.isfile(path):
        return out
    for line in read_text(path, "rule file").splitlines():
        if line.startswith("#") and not re.match(r"#\d", line):
            text = line.lstrip("#").strip()
            if not text or text.startswith("----"):
                notes = []
            else:
                notes.append(text)
            continue
        if not line.strip():
            notes = []
            continue
        fam = line.split("\t")[0].strip()
        if fam and fam not in out and notes:
            out[fam] = " ".join(notes)
        notes = []
    return out


# ---- redaction ----

def builtin_redaction(text):
    hits = []
    for m in RE_V4.finditer(text):
        if all(int(p) <= 255 for p in m.group(0).split(".")):
            hits.append(("IPv4 address", m.group(0)))
    for m in RE_V6.finditer(text):
        try:
            a = ipaddress.IPv6Address(m.group(0))
        except ValueError:
            continue
        if not (a.is_unspecified or a.is_loopback):
            hits.append(("IPv6 address", m.group(0)))
    for m in RE_DEV.finditer(text):
        hits.append(("serial device path", m.group(0)))
    for m in RE_USERHOST.finditer(text):
        hits.append(("user@host", m.group(0)))
    return ["redaction: %s: %s" % (cls, val[:2] + "...") for cls, val in hits]


def external_redaction(text):
    tool = os.path.join(HERE, "check-redaction.py")
    if not os.path.isfile(tool):
        return []
    fd, path = tempfile.mkstemp(prefix="gles3-issue-drafts.", suffix=".md")
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            f.write(text)
        r = subprocess.run([sys.executable, "-I", tool, "--files", path],
                           capture_output=True, text=True)
    finally:
        os.unlink(path)
    if r.returncode == 0:
        return []
    lines = [l.replace(path, "<drafts>") for l in (r.stdout + r.stderr).splitlines() if l.strip()]
    return ["redaction: check-redaction.py exit %d: %s" % (r.returncode, l) for l in lines[:20]] or \
        ["redaction: check-redaction.py exit %d" % r.returncode]


# ---- the drafts ----

def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--tsv", required=True)
    ap.add_argument("--tree", default=os.path.join(HERE, "am62p-gles3-tree.txt"))
    ap.add_argument("--mustpass", default=os.path.join(HERE, "gles3-mustpass.txt"))
    ap.add_argument("--families", default=os.path.join(HERE, "am62p-gles3-families"))
    ap.add_argument("--doc", default=os.path.join(ROOT, "docs/es3-cts-failures.md"))
    ap.add_argument("--build", help="the whole-tree build (default: the build of the most rows)")
    ap.add_argument("--issue", action="append", default=[], metavar="FAMILY=NUMBER")
    ap.add_argument("--examples", type=int, default=5)
    try:
        a = ap.parse_args(argv)
    except SystemExit as e:
        return 2 if e.code else 0
    known = {}
    for spec in a.issue:
        fam, sep, n = spec.partition("=")
        n = n.strip().lstrip("#")
        if not sep or not fam.strip() or not n.isdigit():
            print("gles3-issue-drafts: --issue wants FAMILY=NUMBER, got %r" % spec, file=sys.stderr)
            return 2
        known[fam.strip()] = n
    try:
        tsv_text = read_text(a.tsv, "not-pass TSV")
        tree = cgt.read_table(read_text(a.tree, "tree"))
        must = [l.strip() for l in read_text(a.mustpass, "mustpass list").splitlines()
                if l.strip() and not l.startswith("#")]
        doc = read_text(a.doc, "doc") if a.doc and os.path.isfile(a.doc) else ""
        try:
            rules = triage.parse_families(a.families) if a.families and os.path.isfile(a.families) else []
        except SystemExit as e:
            raise InputError(str(e.code))
        try:
            head = grows.parse_head(tsv_text.splitlines())
        except grows.RowsError as e:
            raise InputError("%s: %s" % (a.tsv, e))
    except InputError as e:
        print("gles3-issue-drafts: %s" % e, file=sys.stderr)
        return 2
    if not tree:
        print("gles3-issue-drafts: the tree %s has no filter rows" % a.tree, file=sys.stderr)
        return 2
    try:
        rows = triage.parse_notpass(a.tsv)
    except SystemExit as e:  # gles3-triage.py exits on a row it cannot read
        print("gles3-issue-drafts: %s" % e.code, file=sys.stderr)
        return 2
    notes = rule_notes(a.families)
    table = doc_table(doc)
    if a.families and os.path.isdir(a.families):
        for fam, text in notes.items():
            m = re.search(r"#(\d+)", text)
            table.setdefault(fam, (text, m.group(1) if m else None))

    # ---- counts and their checks ----
    problems = []
    must_set = set(must)
    seen = set()
    matchers = [cgt.row_regex(f) for _l, _n, f in tree]
    recs = []  # (outcome, case, message, family, tree row or None)
    for outcome, case, msg, fam in rows:
        if case in seen:
            problems.append("case twice in the TSV: %s" % case)
        seen.add(case)
        if must and case not in must_set:
            problems.append("case not in the mustpass list: %s" % case)
        if not fam or fam == "unassigned":
            fam = triage.family_of(rules, case, msg) if rules else "unassigned"
        row = next((i for i, m in enumerate(matchers) if m.match(case)), None)
        if row is None:
            problems.append("case no tree row selects: %s" % case)
        recs.append((outcome, case, msg, fam, row))
    total = len(must)
    passes = total - len(recs)
    if passes < 0:
        problems.append("%d TSV rows but %d mustpass cases" % (len(recs), total))
    if problems:
        for p in problems[:50]:
            print("gles3-issue-drafts: %s" % p, file=sys.stderr)
        if len(problems) > 50:
            print("gles3-issue-drafts: ... and %d more" % (len(problems) - 50), file=sys.stderr)
        return 1
    counts = collections.Counter(r[0] for r in recs)

    # ---- the row ranges and builds ----
    row_build = {}
    for keys, build, run in head:
        for base, _lab in keys:
            row_build[base] = (build, run)
    weight = collections.Counter(b for b, _r in row_build.values())
    base_build = a.build or (weight.most_common(1)[0][0] if weight else None)
    per_row = collections.defaultdict(collections.Counter)
    for r in recs:
        per_row[r[4]][r[0]] += 1

    fams = collections.OrderedDict()
    for r in recs:
        fams.setdefault(r[3], []).append(r)
    order = sorted(fams, key=lambda f: (-len(fams[f]), f))

    def issue_of(fam):
        if fam in known:
            return known[fam]
        if fam in table and table[fam][1]:
            return table[fam][1]
        m = re.search(r"#(\d+)", fam)
        return m.group(1) if m else None

    out = []
    w = out.append

    # ---- draft 1: #313 ----
    w("## Draft 1: comment for #313 (AM62P dEQP-GLES3, stage 4)")
    w("")
    others = sorted(o for o in counts if o not in OUTCOMES)
    builds_txt = ", ".join("`%s`" % b for b in sorted(weight, key=lambda b: (-weight[b], b))) or "not named in the TSV"
    w("dEQP-GLES3 mustpass (%s cases, `tools/cts/gles3-mustpass.txt`) on the Verdin AM62P "
      "(PowerVR BXS-4-64), %d images (`tools/cts/am62p-gles3-tree.txt`)." % (num(total), len(tree)))
    w("")
    w("Build: `%s`%s. Builds in the TSV: %s." % (
        base_build or "unknown", " (the whole-tree build)" if base_build else "", builds_txt))
    w("")
    hdr = ["Pass"] + list(OUTCOMES) + others + ["Sum"]
    vals = [passes] + [counts.get(o, 0) for o in OUTCOMES] + [counts[o] for o in others]
    w("| " + " | ".join(hdr) + " |")
    w("|" + "---:|" * len(hdr))
    w("| " + " | ".join(num(v) for v in vals) + " | " + num(sum(vals)) + " |")
    w("")
    w("Families (%d, from the not-pass TSV and `%s`):" % (len(order), os.path.relpath(a.families, ROOT)))
    w("")
    for fam in order:
        n = issue_of(fam)
        c = collections.Counter(r[0] for r in fams[fam])
        link = "#" + n if n else ("no family yet (the rule file assigns none)" if fam == UNASSIGNED
                                  else "no issue yet (draft 3 below)")
        w("- `%s`: %s (%s), %s" % (fam, num(len(fams[fam])), by_outcome(c), link))
    w("")
    w("Row ranges of the tree and their builds (rows counted from 0):")
    w("")
    w("| Rows | Build | Run | Not-pass | |")
    w("|---|---|---|---|---|")
    for keys, build, run in head:
        bases = sorted({b for b, _l in keys})
        c = collections.Counter()
        for b in bases:
            c.update(per_row.get(b, {}))
        mark = "rerun row (not `%s`)" % base_build if base_build and build != base_build else ""
        w("| %s | `%s` | %s | %s | %s |" % (grows.format_spec(keys), build, run,
                                             by_outcome(c) or "0", mark))
    unnamed = [i for i in range(len(tree)) if i not in row_build]
    if unnamed:
        w("")
        w("Rows the TSV header names no build for: %s." % rows_spec(unnamed))
    w("")

    # ---- draft 2: #1285 ----
    hang = [r for r in recs if HANG_FAMILY.search(r[3]) or HANG_MSG.search(r[2])]
    w("## Draft 2: comment for #1285 (PowerVR 3D mipmap hang and the 600 s watchdog)")
    w("")
    if not hang:
        w("No case of this run has the hang or the watchdog as its cause.")
    else:
        c = collections.Counter(r[0] for r in hang)
        w("%s cases have the hang or the watchdog as their cause (%s)." % (num(len(hang)), by_outcome(c)))
        w("")
        w("| Row | Build | Run | Outcomes |")
        w("|---|---|---|---|")
        hr = collections.defaultdict(collections.Counter)
        for r in hang:
            hr[r[4]][r[0]] += 1
        for row in sorted(hr, key=lambda x: -1 if x is None else x):
            b, run = row_build.get(row, ("?", "?"))
            w("| %s | `%s` | %s | %s |" % (row, b, run, by_outcome(hr[row])))
        w("")
        w("Cases:")
        w("")
        for r in sorted(hang, key=lambda r: (r[4], r[1])):
            w("- %s `%s`%s" % (r[0], r[1], " (%s)" % r[2] if r[2] else ""))
    w("")

    # ---- draft 3: new issues ----
    w("## Draft 3: new cause-family issues")
    w("")
    new = [f for f in order if not issue_of(f) and f != UNASSIGNED]
    if not new:
        w("Every family has an issue.")
    if UNASSIGNED in fams:
        w("%s cases have no family (`%s` by `%s`); "
          "they get one in the triage before an issue is drafted for them, first: %s."
          % (num(len(fams[UNASSIGNED])), UNASSIGNED, os.path.relpath(a.families, ROOT),
             ", ".join("`%s`" % r[1] for r in fams[UNASSIGNED][:max(a.examples, 0)])))
        w("")
    for fam in new:
        rs = fams[fam]
        c = collections.Counter(r[0] for r in rs)
        w("### AM62P dEQP-GLES3: %s (%s)" % (fam, by_outcome(c)))
        w("")
        w("%s dEQP-GLES3 mustpass cases on the Verdin AM62P (PowerVR BXS-4-64) "
          "fall in the cause family `%s`: %s." % (num(len(rs)), fam, by_outcome(c)))
        trows = sorted({r[4] for r in rs})
        tb = sorted({row_build[t][0] for t in trows if t in row_build})
        w("Tree rows: %s (build %s)." % (rows_spec(trows), ", ".join("`%s`" % b for b in tb) or "unknown"))
        if fam in notes:
            w("")
            w("Rule file: %s" % notes[fam])
        w("")
        w("First cases:")
        w("")
        for r in rs[:max(a.examples, 0)]:
            w("- %s `%s`" % (r[0], r[1]))
        if len(rs) > a.examples:
            w("- ... and %s more" % num(len(rs) - a.examples))
        first = next((r[2] for r in rs if r[2]), "")
        if first:
            w("")
            w("First message: `%s`" % first.replace("`", "'"))
        ds = collections.Counter()
        for r in rs:
            for m in DEQP_SITE.finditer(r[2]):
                ds["%s:%s" % (m.group(1), m.group(2))] += 1
        ys = doc_sites(doc, fam, table)
        w("")
        w("Sites:")
        w("")
        if ds:
            w("- dEQP: " + ", ".join("`%s` (%s)" % (s, num(n)) for s, n in ds.most_common(8)))
        if ys:
            w("- yakogl (docs/es3-cts-failures.md): " + ", ".join("`%s`" % s for s in ys[:8]))
        if not ds and not ys:
            w("- none given by the TSV or docs/es3-cts-failures.md")
        w("")
    text = "\n".join(out).rstrip("\n") + "\n"

    refused = builtin_redaction(text) + external_redaction(text)
    if refused:
        for p in refused:
            print("gles3-issue-drafts: %s" % p, file=sys.stderr)
        print("gles3-issue-drafts: redaction refused the drafts; nothing printed", file=sys.stderr)
        return 1
    sys.stdout.write(text)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
