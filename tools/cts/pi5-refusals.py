#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""pi5-refusals.py - name the non-passes of Raspberry Pi 5 dEQP-GLES2 records.

  python3 -I tools/cts/pi5-refusals.py [--families FILE] LABEL=RECORD...
  python3 -I tools/cts/pi5-refusals.py --check [--families FILE] [--tree FILE]
                                       [--mustpass FILE] [--src DIR]

A record is the console of one image (tools/cts/pi5-deqp-images.sh, run by
`tools/board.sh pi5 tree`), or a refusals file of "<case><TAB><refusal>" lines
(tools/cts/mali-deqp-tally.py's refusals.tsv). LABEL is the image's label in
tools/cts/pi5-full-tree.txt; a file named record_SW<n>_<LABEL>.txt needs no
LABEL=. The expected refusals are tools/cts/pi5-family-refusals.txt.

In a console a case runs from "Test case '<case>'.." to its "deqp: <Status>
<case>" line. The refusal lines in between belong to it: the table's
"yakogl/v3d71: draw refused: <text>" (logged once per kind, so a later case
of the same kind has none), the compiler's "online shaderc: <text>" and
"0:<line>: <text>" (the lines tools/cts/cts-refusals.py reads in a .qpa), and
the "<Status> (<text>)" line dEQP prints under the result. Pass, and the
timing verdicts QualityWarning and CompatibilityWarning, are not refusals
(counted on a line of their own); every other status needs a name.

Per image it prints, with the case names, which refusals were

  expected   a family of the file, in the image's scope;
  new        a refusal no family names, a family's text on a case outside
             its scope, more cases than the scope's =N, or a non-pass with no
             refusal line at all (a new cause: one issue each);
  missing    a family of the image's scope that showed fewer cases than the
             file expects (the table may have taken the shape: then the line
             leaves the file).

A non-pass with no refusal line that a family's glob names, after that
family's text was seen in the same record, counts as expected (the table logs
a kind once).

Exit 0 when nothing is new or missing, 1 otherwise, 2 for a usage error or an
unreadable file. --check validates the families file against the tree table,
the mustpass list and src/v3d/*.rs (see pi5-refusals-selftest.sh).
"""
import fnmatch
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
USAGE = ("usage: pi5-refusals.py [--families FILE] LABEL=RECORD...\n"
         "       pi5-refusals.py --check [--families FILE] [--tree FILE] [--mustpass FILE] [--src DIR]")

NOT_REFUSALS = ("Pass", "QualityWarning", "CompatibilityWarning")
BEGIN = re.compile(r"^Test case '(dEQP-[^']+)'")
TIME_PREFIX = re.compile(r"^\d\d:\d\d:\d\d ")
RESULT = re.compile(r"^(?:\d\d:\d\d:\d\d )?deqp: (\w+) (dEQP-\S+)\s*$")
DETAIL = re.compile(r"^\s+(\w+) \((.*)\)\s*$")
DRAW = re.compile(r"draw refused: (.+?)\s*$")
BACKEND = re.compile(r"online shaderc: (.+?)\s*$")
REASON = re.compile(r"^0:\d+:\s*(?:'[^']*'\s*:\s*)?(.+?)\s*$")
IMAGE_FILE = re.compile(r"record_SW\d+_([A-Za-z0-9]+)\.")


class Fatal(Exception):
    pass


def read_lines(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read().replace("\r", "").replace("\0", "").split("\n")
    except OSError as e:
        raise Fatal("%s: %s" % (path, e.strerror))


def read_families(path):
    """[(family, cause, source, text, {image: (count|None, [glob])})]."""
    out = []
    names = set()
    for n, ln in enumerate(read_lines(path), 1):
        if not ln or ln.startswith("#"):
            continue
        f = ln.split("\t")
        if len(f) != 5 or not all(f):
            raise Fatal("%s:%d: want family, cause, source, text, scope (5 tab-separated fields)" % (path, n))
        fam, cause, src, text, scope = f
        if src not in ("v3d71", "deqp"):
            raise Fatal("%s:%d: source '%s' is not v3d71 or deqp" % (path, n, src))
        if fam in names:
            raise Fatal("%s:%d: family '%s' twice" % (path, n, fam))
        names.add(fam)
        images = {}
        for ent in scope.split(";"):
            head, sep, globs = ent.partition(":")
            m = re.fullmatch(r"([A-Za-z0-9]+)(?:=(\d+))?", head)
            if not m or not sep or not globs:
                raise Fatal("%s:%d: scope entry '%s' is not IMAGE[=N]:glob[,glob]" % (path, n, ent))
            if m.group(1) in images:
                raise Fatal("%s:%d: image %s twice in one family" % (path, n, m.group(1)))
            images[m.group(1)] = (int(m.group(2)) if m.group(2) else None, globs.split(","))
        out.append((fam, cause, src, text, images))
    return out


def parse_record(path):
    """[(case, status, [refusal text])] of the non-passes of one record, and the
    number of timing-verdict cases. A refusals file gives each line's case
    once, status 'Fail'."""
    # board.sh's console.txt starts every line with 'HH:MM:SS ' (one space)
    lines = [TIME_PREFIX.sub("", ln) for ln in read_lines(path)]
    tsv = [ln.split("\t", 1) for ln in lines if ln.startswith("dEQP-") and "\t" in ln]
    if tsv:
        got = {}
        for case, text in tsv:
            got.setdefault(case, []).append(text.strip())
        return [(c, "Fail", t) for c, t in got.items()], 0
    cases = []
    cur, texts = None, []
    last = None
    warn = 0
    for ln in lines:
        m = BEGIN.match(ln)
        if m:
            cur, texts, last = m.group(1), [], None
            continue
        m = RESULT.match(ln)
        if m:
            status, case = m.groups()
            if status in NOT_REFUSALS:
                warn += status != "Pass"
                last = None
            else:
                last = (case, status, list(texts) if cur == case else [])
                cases.append(last)
            cur, texts = None, []
            continue
        m = DETAIL.match(ln)
        if m and last is not None:
            last[2].append(m.group(2))
            continue
        if cur is not None:
            for rx in (DRAW, BACKEND, REASON):
                m = rx.search(ln)
                if m:
                    texts.append(m.group(1))
                    break
    return cases, warn


def image_of(arg):
    label, eq, path = arg.partition("=")
    if eq and re.fullmatch(r"[A-Za-z0-9]+", label):
        return label, path
    m = IMAGE_FILE.search(os.path.basename(arg))
    if not m:
        raise Fatal("%s: no LABEL= and the name is not record_SW<n>_<LABEL>.txt" % arg)
    return m.group(1), arg


def matches(globs, case):
    return any(g == "*" or fnmatch.fnmatchcase(case, g) for g in globs)


def classify(families, image, cases):
    """-> (expected {family: [case]}, new [(why, [case])], missing [(family, want, got)])"""
    expected = {}
    seen_text = set()
    news = {}
    pending = []
    for case, status, texts in cases:
        fam = None
        for f in families:
            if any(f[3] in t for t in texts):
                fam = f
                break
        if fam is None:
            pending.append((case, status, texts))
            continue
        seen_text.add(fam[0])
        scope = fam[4].get(image)
        if scope and matches(scope[1], case):
            expected.setdefault(fam[0], []).append(case)
        else:
            news.setdefault("%s (%s) on a case outside its scope in image %s" % (fam[1], fam[3], image), []).append(case)
    for case, status, texts in pending:
        # a kind the table logs once: a family of this image whose glob names
        # the case, whose text an earlier case of the record showed
        for f in families:
            scope = f[4].get(image)
            if f[0] in seen_text and scope and matches(scope[1], case):
                expected.setdefault(f[0], []).append(case)
                break
        else:
            why = texts[0] if texts else "no refusal line (%s)" % status
            news.setdefault("%s [%s]" % (why, status), []).append(case)
    missing = []
    for f in families:
        scope = f[4].get(image)
        if not scope:
            continue
        want, _ = scope
        got = len(expected.get(f[0], []))
        if want is None and got == 0:
            missing.append((f, ">= 1", got))
        elif want is not None and got < want:
            missing.append((f, str(want), got))
        elif want is not None and got > want:
            news.setdefault("%s: %d case(s), the scope expects %d" % (f[1], got, want), []).extend(
                expected[f[0]][want:])
    return expected, sorted(news.items()), missing


def names(cs, n=6):
    cs = sorted(cs)
    s = ", ".join(cs[:n])
    return s + (", ... %d more" % (len(cs) - n) if len(cs) > n else "")


def report(families, args):
    bad = 0
    for arg in args:
        image, path = image_of(arg)
        cases, warn = parse_record(path)
        expected, news, missing = classify(families, image, cases)
        print("== image %s (%s): %d non-pass case(s) to name" % (image, os.path.basename(path), len(cases)))
        if warn:
            print("  (%d timing-verdict case(s), QualityWarning or CompatibilityWarning: not refusals)" % warn)
        fams = {f[0]: f for f in families}
        for name, cs in expected.items():
            f = fams[name]
            print("  expected  %s [%s]: %d case(s): %s" % (f[1], name, len(cs), names(cs)))
        for why, cs in news:
            bad += 1
            print("  NEW       %s: %d case(s): %s" % (why, len(cs), names(cs)))
        for f, want, got in missing:
            bad += 1
            print("  MISSING   %s [%s]: expected %s case(s), saw %d" % (f[1], f[0], want, got))
        if not cases:
            print("  no non-pass case: every expected family of this image is MISSING above, if it has one")
    print("pi5-refusals: %d new or missing" % bad)
    return 1 if bad else 0


def image_cases(tree, mustpass):
    """{label: [mustpass case]} from the tree table's filter lines."""
    filters = {}
    label = None
    for ln in read_lines(tree):
        m = re.match(r"# image ([A-Za-z0-9]+):", ln)
        if m:
            label = m.group(1)
        elif ln and not ln.startswith("#") and label:
            filters[label] = ln.split(",")
            label = None
    names_ = [ln for ln in read_lines(mustpass) if ln.startswith("dEQP-")]
    return {lb: [c for c in names_ if matches(fl, c)] for lb, fl in filters.items()}


def check(families, tree, mustpass, src):
    problems = []
    imgs = image_cases(tree, mustpass)
    code = ""
    for fn in sorted(os.listdir(src)):
        if fn.endswith(".rs"):
            with open(os.path.join(src, fn), encoding="utf-8", errors="replace") as f:
                code += f.read()
    for i, (fam, cause, source, text, scope) in enumerate(families):
        # a case belongs to the first family whose text a line contains: a
        # line holding this text holds an earlier family's too
        for early in families[:i]:
            if early[3] in text:
                problems.append("%s: its text holds %s's text '%s', which takes every case first" % (fam, early[0], early[3]))
        if source == "v3d71" and text not in code:
            problems.append("%s: the text '%s' occurs in no %s/*.rs" % (fam, text, src))
        for image, (want, globs) in scope.items():
            if image not in imgs:
                problems.append("%s: image %s is not in the tree table" % (fam, image))
                continue
            hit = [c for c in imgs[image] if matches(globs, c)]
            if not hit:
                problems.append("%s: no case of image %s matches %s" % (fam, image, ",".join(globs)))
            elif want is not None and want > len(hit):
                problems.append("%s: =%d but only %d case(s) of image %s match" % (fam, want, len(hit), image))
    return problems


def main(argv):
    fam_path = os.path.join(HERE, "pi5-family-refusals.txt")
    tree = os.path.join(HERE, "pi5-full-tree.txt")
    mustpass = os.path.join(HERE, "gles2-mustpass.txt")
    src = os.path.join(ROOT, "src", "v3d")
    do_check = False
    rest = []
    i = 0
    while i < len(argv):
        a = argv[i]
        if a == "--check":
            do_check = True
        elif a in ("--families", "--tree", "--mustpass", "--src") and i + 1 < len(argv):
            i += 1
            v = argv[i]
            if a == "--families":
                fam_path = v
            elif a == "--tree":
                tree = v
            elif a == "--mustpass":
                mustpass = v
            else:
                src = v
        elif a.startswith("-"):
            print(USAGE, file=sys.stderr)
            return 2
        else:
            rest.append(a)
        i += 1
    try:
        families = read_families(fam_path)
        if do_check:
            if rest:
                print(USAGE, file=sys.stderr)
                return 2
            problems = check(families, tree, mustpass, src)
            for p in problems:
                print("pi5-refusals: " + p)
            if not problems:
                print("pi5-refusals: %d families checked" % len(families))
            return 1 if problems else 0
        if not rest:
            print(USAGE, file=sys.stderr)
            return 2
        return report(families, rest)
    except Fatal as e:
        print("pi5-refusals: %s" % e, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
