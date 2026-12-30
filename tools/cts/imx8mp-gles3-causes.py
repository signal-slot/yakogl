#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Attribute the Recovery, WDOG1 and Hang marker lines of i.MX8MP dEQP-GLES3 slice READMEs to cause ids.

  imx8mp-gles3-causes.py README|SLICE_DIR... [--causes FILE] [--table FILE]

imx8mp-gles3-slice.py writes one marker-led line per event in a README's "## Resets and hangs" section:
  - Recovery eNN: N GPU recoveries in the entry[, which went on to its end] (...)
  - WDOG1 eNN: the entry ended on a WDOG1 reset (...)[; last case NAME]
  - Hang: eNN: the entry hung (...)[; last case NAME]
A SLICE_DIR stands for its README.md. --causes is imx8mp-gles3-causes.tsv ('id<TAB>glob<TAB>title'), --table
imx8mp-gles3-tree.txt (entry NN is the NN-th non-comment line, from 0); both default to the files next to this
script. Only the event ids of the map are candidates: an id with a 'wdog1' word (gc-wdog1-*) or a 'hang' word
(gc-gpu-hang-*, gc-hang-*), words split at '-'. A WDOG1 line takes the wdog1 ids and, when none fits, the hang
ids (a reset can be a GPU hang); a Hang line takes the hang ids only. Within that order a line that names its
last case goes to the first id whose glob matches the case (map order, as in imx8mp-gles3-compare.py); a line
without a case, or whose case no id matches, goes to every id whose glob and one of entry NN's globs match one
another (either glob matching the other as a name). A line no id fits is 'unclassified'.
A slice with no marker line at all (every 5b091df8 X2 slice) is read from the records it carries instead: a `board.sh <board> eNN rc=.. verdict=.. resets=..` line of
the README (verdict done_with_resets or a numeric resets= above 0: WDOG1; verdict no_record, failed or died_after=...:
Hang; not_back, refused and done are no event); an entry's `recoveries N` (N > 0) in the README's console-scan
prose (`- eNN ...: `recoveries N``), or the `recover: GPU reset and re-initialised` lines of its eNN.console.txt
when the slice carries one (that file wins over the prose): Recovery, one line per entry; and a case of
results.tsv or cases.tsv (else) that ended Crash, Timeout, InternalError or ResourceError: Hang, named as the
last case, in the first table entry whose glob matches it. A Recovery takes the ids with a 'recover' or
'fence' word and then, as a reset does, the hang ids. The same verdict line printed twice in a README counts once.
A verdict=done_stopped line is a Stop event: the family of entry NN's accepted-shortfall row in --causes for the
commit the slice names (the id imx8mp-gles3-merge.py --check reads; also the id of a Hang of that entry no hang id
fits). A slice that names no commit takes the families of all of the entry's rows. A WDOG1 or Recovery event
no wdog1, recover, fence or hang id fits takes, as --check does, every event id of the map (hang, wdog1 or
recover word) whose glob and one of the entry's globs match one another.
Output, one TSV row per event: kind (WDOG1 | Hang | Recovery | Stop), eNN, the cause ids comma-separated or
'unclassified', the line (a marker line as written; for a record event a line made from the record). Exit 1 on an unreadable file, a malformed map line or an entry outside the table.
"""
import argparse
import fnmatch
import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
MARK = re.compile(r"^(Recovery|WDOG1|Hang):? e(\d+)\b:?\s*(.*)$")
LAST = re.compile(r"; last case (\S+)\s*$")
VERDICT = re.compile(r"^board\.sh\s+\S+\s+e(\d+)(?:-p\d+)?\s+rc=\S+\s+verdict=\S+")
RECOV = re.compile(r"^[-*]\s+((?:e\d+[,\s]*(?:and\s+)?)+).*`recoveries (\d+)`")
CONSOLE = re.compile(r"^e(\d+)\.console\.txt$")
CASE = re.compile(r"deqp: (\w+) (dEQP-\S+)\s*$")
STOP_VERDICT = "done_stopped"
FAULTS = ("Crash", "Timeout", "InternalError", "ResourceError")


def load_merge():
    """imx8mp-gles3-merge.py as a module: its cause-map readers and event words are the mapping --check uses."""
    spec = importlib.util.spec_from_file_location("imx8mp_gles3_merge", os.path.join(HERE, "imx8mp-gles3-merge.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def die(msg):
    print(f"imx8mp-gles3-causes: {msg}", file=sys.stderr)
    sys.exit(1)


def parse_causes(path):
    rules = []
    with open(path, encoding="utf-8") as f:
        for n, raw in enumerate(f, 1):
            line = raw.rstrip("\n")
            if not line.strip() or line.startswith("#"):
                continue
            p = line.split("\t")
            if len(p) < 2 or not p[0] or not p[1]:
                die(f"{path}:{n}: want '<cause>\\t<glob>\\t<title>'")
            rules.append((p[0], p[1]))
    return rules


def parse_table(path):
    ents = []
    with open(path, encoding="utf-8") as f:
        for raw in f:
            line = raw.strip()
            if line and not line.startswith("#"):
                ents.append([g for g in line.split(",") if g])
    return ents


def event_pool(rules, *words):
    return [(c, g) for c, g in rules if any(w in c.split("-") for w in words)]


def overlaps(a, b):
    return a == b or fnmatch.fnmatchcase(a, b) or fnmatch.fnmatchcase(b, a)


def attribute(kind, entry, case, rules, ents, shortfalls=None):
    if entry >= len(ents):
        die(f"{kind} e{entry:02d}: entry outside the table ({len(ents)} entries)")
    ids = attribute_events(kind, entry, case, rules, ents)
    if ids:
        return ids
    # What imx8mp-gles3-merge.py --check reads: an entry's declared shortfall names its cause id (a stop, or the
    # hang of its last case); a reset or recovery takes every event id (hang, wdog1, recover word) of the map
    # whose glob and one of the entry's globs match one another.
    if shortfalls and entry in shortfalls and kind in ("Stop", "Hang"):
        return list(shortfalls[entry])
    if kind in ("WDOG1", "Recovery"):
        words = load_merge().EVENT_WORDS
        for c, g in rules:
            if c not in ids and set(c.split("-")) & words and any(overlaps(g, t) for t in ents[entry]):
                ids.append(c)
    return ids


def attribute_events(kind, entry, case, rules, ents):
    hang = event_pool(rules, "hang")
    pools = {"WDOG1": [event_pool(rules, "wdog1"), hang],
             "Recovery": [event_pool(rules, "recover", "fence"), hang]}.get(kind, [hang])
    for pool in pools:
        if case:
            for c, g in pool:
                if fnmatch.fnmatchcase(case, g):
                    return [c]
        ids = []
        for c, g in pool:
            if c not in ids and any(overlaps(g, t) for t in ents[entry]):
                ids.append(c)
        if ids:
            return ids
    return []


def slice_shortfalls(merge, rows, path):
    """{entry: [family]} of the accepted-shortfall rows that are of the commit the slice at `path` names (all
    rows when it names none)."""
    commit = merge.find_commit(slice_dir(path))
    out = {}
    for (e, sha), v in rows.items():
        if commit is None or merge.same_commit(sha, commit):
            if v[0] not in out.setdefault(e, []):
                out[e].append(v[0])
    return out


def slice_dir(path):
    return path if os.path.isdir(path) else os.path.dirname(os.path.abspath(path))


def read_text(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError as e:
        die(f"{path}: {e.strerror}")


def marker_lines(path):
    if os.path.isdir(path):
        path = os.path.join(path, "README.md")
    for raw in read_text(path).splitlines():
        line = raw.strip()
        if line.startswith(("- ", "* ")):
            line = line[2:].strip()
        m = MARK.match(line)
        if m:
            yield m.group(1), int(m.group(2)), m.group(3), line


def kv(line, key):
    m = re.search(r"\b%s=(\S+)" % key, line)
    return m.group(1) if m else ""


def record_events(path, ents):
    """(kind, entry, rest, line) events of a slice without marker lines, from the records it carries."""
    d = slice_dir(path)
    readme = path if os.path.isfile(path) else os.path.join(d, "README.md")
    out, seen, prose = [], set(), {}
    for raw in read_text(readme).splitlines():
        line = raw.strip()
        m = VERDICT.match(line)
        if m:
            e, v, r = int(m.group(1)), kv(line, "verdict"), kv(line, "resets")
            kind = "WDOG1" if v == "done_with_resets" or (r.isdigit() and int(r) > 0) else \
                "Stop" if v == STOP_VERDICT else \
                "Hang" if v in ("no_record", "failed") or v.startswith("died_after") else None
            if kind and (kind, e, v, r) not in seen:
                seen.add((kind, e, v, r))
                out.append((kind, e, "", "%s e%02d: rc=%s verdict=%s resets=%s back_after=%s" % (
                    kind, e, kv(line, "rc"), v, r, kv(line, "back_after"))))
            continue
        m = RECOV.match(line)
        if m and int(m.group(2)) > 0:
            for e in [int(x) for x in re.findall(r"\be(\d+)\b", m.group(1))]:
                prose[e] = int(m.group(2))
    consoles = {}
    for name in sorted(os.listdir(d)):
        m = CONSOLE.match(name)
        if m:
            consoles[int(m.group(1))] = read_text(os.path.join(d, name))
    for e, n in sorted(prose.items()):
        if e not in consoles:
            out.append(("Recovery", e, "", "Recovery e%02d: %d GPU recover%s (README console scan: recoveries %d)" % (
                e, n, "y" if n == 1 else "ies", n)))
    for e, con in sorted(consoles.items()):
        n = len(re.findall(r"recover: GPU reset and re-initialised", con))
        if n:
            out.append(("Recovery", e, "", "Recovery e%02d: %d GPU recover%s (e%02d.console.txt)" % (
                e, n, "y" if n == 1 else "ies", e)))
        for raw in con.splitlines():
            m = CASE.search(raw)
            if m and m.group(1) in FAULTS:
                out.append(("Hang", e, "; last case " + m.group(2),
                            "Hang e%02d: a case ended %s (e%02d.console.txt); last case %s" % (e, m.group(1), e, m.group(2))))
    for fname in ("results.tsv", "cases.tsv"):
        fp = os.path.join(d, fname)
        if not os.path.isfile(fp):
            continue
        for raw in read_text(fp).splitlines():
            p = raw.split("\t")
            if len(p) < 2 or p[1] not in FAULTS:
                continue
            e = next((i for i, gs in enumerate(ents) if any(fnmatch.fnmatchcase(p[0], g) for g in gs)), None)
            if e is not None and not any(o[0] == "Hang" and o[1] == e and o[3].endswith(" " + p[0]) for o in out):
                out.append(("Hang", e, "; last case " + p[0],
                            "Hang e%02d: a case ended %s (%s); last case %s" % (e, p[1], fname, p[0])))
        break
    return out


def events(path, ents):
    marks = list(marker_lines(path))
    return marks if marks else record_events(path, ents)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    ap.add_argument("readme", nargs="+")
    ap.add_argument("--causes", default=os.path.join(HERE, "imx8mp-gles3-causes.tsv"))
    ap.add_argument("--table", default=os.path.join(HERE, "imx8mp-gles3-tree.txt"))
    a = ap.parse_args()
    try:
        rules, ents = parse_causes(a.causes), parse_table(a.table)
        merge, problems = load_merge(), []
        rows = merge.load_shortfalls(a.causes, problems)
    except OSError as e:
        die(f"{e.filename}: {e.strerror}")
    for path in a.readme:
        ev = events(path, ents)      # an unreadable path dies here, before its commit is looked up
        shortfalls = slice_shortfalls(merge, rows, path)
        for kind, entry, rest, line in ev:
            m = LAST.search(rest)
            ids = attribute(kind, entry, m.group(1) if m else None, rules, ents, shortfalls)
            print("\t".join([kind, f"e{entry:02d}", ",".join(ids) or "unclassified", line]))


if __name__ == "__main__":
    main()
