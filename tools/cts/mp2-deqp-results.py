#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Render the STM32MP257F-DK's per-group dEQP-GLES2 results.tsv from shard logs.

    tools/cts/mp2-deqp-results.py [--list FILE] [--exclude FILE] [--mustpass FILE]
                                  [--slice DIR --commit SHA --date YYYY-MM-DD [--scope TEXT]]
                                  LOG|RUNDIR... > results.tsv

The output has the i.MX8MP baseline's form (tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv):
the header '# index<TAB>filter<TAB>begun<TAB>passed<TAB>failed<TAB>notsup<TAB>other
<TAB>noresult<TAB>failing names (';'-separated)' and one row per entry of --list
(default mp2-deqp-gles2.txt, 83 groups), in the list's order.

Logs are read as deqp-uart-tally.py reads them: NULs, CRs and a leading time stamp
are dropped, and "deqp: <Status> <case>" lines count, the last status of a case
winning over every log. A case belongs to the first entry of the list with a
filter (comma-separated; "X.*" is the prefix "X.") that matches it. Names the
--exclude file covers (mp2-deqp-gles2-exclude.txt's syntax, as mp2-p9-diff.py reads
it) are left out of every column.

Columns, as the baseline's generator (tools/board.sh results_tsv) fills them:
  begun     cases with a result line in the group
  passed    Pass
  failed    Fail
  notsup    NotSupported
  other     every other status: QualityWarning and CompatibilityWarning (what the
            i.MX8MP's 19 are) and InternalError, ResourceError, Crash, Timeout
  noresult  the group's --mustpass cases (default gles2-mustpass.txt, minus the
            excluded) with no result line; 0 for a group with no result line at
            all (it did not run: begun 0, as an unrun slice)
  failing   ';'-separated names of every case counted in failed and other, sorted;
            '-' when none. Like the baseline's, the column also lists warnings
            (its other 19 are all warnings): mp2-p9-diff.py reads a name there as
            a failure on both boards alike.

Differences from the baseline that cannot be avoided: the baseline counts dEQP's
whole tree per entry (17,371 begun, more than the mustpass list), so begun here is
what the logs show, which for a complete sweep is the same set; a case that no
group matches (not in the list) is counted on stderr and not in any row; and a
UART log has result lines only, so a case that began but ended without a result
(a hang) is a noresult only when the group ran at all.

Inputs and their console source. A LOG is a file: a UART capture, or a shard
log as the P10 slices hold it (the runner's output, then the console text).
A RUNDIR is the directory `tools/board-stm32mp2.sh run` wrote (meta.txt and
console.txt); its console.txt is read and meta.txt's console_source= names
where the text came from. A LOG's source is the `console=<source>` of the
last runner verdict line in it ("board-stm32mp2.sh stm32mp257f-dk <name>
rc=..."), else uart. A blind run (MP2_NO_CONSOLE=1) whose text came back
through raw SD sectors (MP2_SDLOG=1, console_source=sdlog, the text
ramlog_decode.py emits) is read only when it is a whole console:

  RUNDIR  meta.txt sdlog=ok, no sdlog_lost= (the ring did not wrap), not
          row_eligible=no, and the console has the image's end line
          ("mp2: <why>: PSCI SYSTEM_RESET at <n> ms", the runner's END_RE);
          a blind RUNDIR with sdlog= in meta.txt is held to this whatever
          its console_source, unless that is external
  LOG     its last verdict line is a "row" with console=sdlog (the runner
          makes it one only for a whole ring with the end line; a wrapped
          ring or a text without it is "blind", a ring that did not come
          back ends the line with sdlog=<state>), and the end line is there

A blind SD run that is not whole is refused (exit 2, "REFUSED: <input>: <why>" on stderr,
nothing written): its cases without a result line are not Fail, NoResult or
anything else, they were not read. A RUNDIR with console_source=ramlog is
refused too: the runner never makes such a run a row.

--slice DIR (with --commit, the full sha of the image's commit, and --date,
the run day) also writes DIR/slice.txt (board=mp2, set=gles2, result=cases)
and DIR/cases.tsv (slices.py's dEQP console reader over the inputs, each
case's last status) and checks DIR with slices.py's own check; DIR's name is
the slice format's (<date>-mp2-gles2-<sha8>[-<suffix>]). The console source
of the inputs goes into scope= (after --scope's text): "console_source=sdlog
(MP2_SDLOG=1, the printk ring read back from raw SD sectors)" and so on, the
sources comma-separated when the inputs differ. The shard logs themselves
are the session's to redact and add to DIR.
Exit 1 when the written slice does not check; 2 on a usage or input error.
"""
import argparse
import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
PASS, NOTSUP, FAIL = "Pass", "NotSupported", "Fail"


def load_tally():
    spec = importlib.util.spec_from_file_location(
        "deqp_uart_tally", os.path.join(HERE, "deqp-uart-tally.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


# the runner's verdict line (tools/board-stm32mp2.sh verdict_line) and the
# image's end line (its END_RE)
VERDICT = re.compile(r"^board-stm32mp2\.sh stm32mp257f-dk \S+ rc=\S+ verdict=\S+ boot=\S+ (row|blind) .*$", re.M)
END = re.compile(r"^mp2: .*: PSCI SYSTEM_RESET at [0-9]+ ms", re.M)
SOURCE_WHY = {
    "sdlog": "MP2_SDLOG=1, the printk ring read back from raw SD sectors",
    "external": "a blind run's console handed in by board-stm32mp2.sh judge",
    "uart": "a serial capture",
}


class Refused(Exception):
    pass


def plain(text):
    """the console text as the runner's judge reads it: NULs and CRs dropped"""
    return text.replace("\0", "").replace("\r", "")


def meta_of(path):
    out = {}
    with open(path, errors="replace") as fh:
        for l in fh:
            if "=" in l:
                k, v = l.rstrip("\n").split("=", 1)
                out[k] = v   # the last line of a key wins, as the runner's mget
    return out


def read_input(path):
    """-> (console path, console text, source); Refused for a blind run whose
    console is not whole"""
    if os.path.isdir(path):
        meta = meta_of(os.path.join(path, "meta.txt"))
        con = os.path.join(path, "console.txt")
        src = meta.get("console_source") or "uart"
        # a blind MP2_SDLOG=1 run: console_source=sdlog only when the ring
        # decoded; sdlog= says what came back either way
        if meta.get("blind") == "1" and "sdlog" in meta and src != "external":
            src = "sdlog"
        if src == "ramlog":
            raise Refused("console_source=ramlog: a RAM-ring run is never a row")
        if src == "sdlog":
            if meta.get("sdlog") != "ok":
                raise Refused("console_source=sdlog but sdlog=%s (not ok)" % meta.get("sdlog", "<none>"))
            if meta.get("sdlog_lost"):
                raise Refused("the SD ring wrapped (sdlog_lost=%s): the console's start is lost" % meta["sdlog_lost"])
            if meta.get("row_eligible", "yes") != "yes":
                raise Refused("row_eligible=%s" % meta["row_eligible"])
        if not os.path.isfile(con):
            raise Refused("no console.txt")
        with open(con, errors="replace") as fh:
            text = fh.read()
        if src == "sdlog" and not END.search(plain(text)):
            raise Refused("console_source=sdlog and the console has no end line (mp2: ...: PSCI SYSTEM_RESET at <n> ms)")
        return con, text, src
    with open(path, errors="replace") as fh:
        text = fh.read()
    lines = list(VERDICT.finditer(plain(text)))
    src = "uart"
    if lines:
        last, kind = lines[-1].group(0), lines[-1].group(1)
        m = re.search(r" sdlog=(\S+)$", last)
        if m:
            raise Refused("its verdict line says sdlog=%s: no console came back" % m.group(1))
        m = re.search(r" console=(\S+)", last)
        if m:
            src = m.group(1)
        if src == "ramlog":
            raise Refused("console=ramlog: a RAM-ring run is never a row")
        if src == "sdlog" and kind != "row":
            raise Refused("console=sdlog on a blind line: the ring wrapped or the text has no end line")
    if src == "sdlog" and not END.search(plain(text)):
        raise Refused("console=sdlog and the text has no end line (mp2: ...: PSCI SYSTEM_RESET at <n> ms)")
    return path, text, src


def load_slices():
    spec = importlib.util.spec_from_file_location("slices", os.path.join(HERE, "slices.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def write_slice(a, paths, sources):
    sl = load_slices()
    d = a.slice
    name = os.path.basename(os.path.normpath(d))
    srcs = sorted(set(sources))
    how = "console_source=%s (%s)" % (",".join(srcs), "; ".join(SOURCE_WHY.get(x, x) for x in srcs))
    scope = "%s; %s" % (a.scope, how) if a.scope else how
    notes = []
    cases, probs = sl.from_deqp_consoles(paths, notes)
    for n in notes:
        print("mp2-deqp-results: note: %s" % n, file=sys.stderr)
    if probs or not cases:
        for p in probs or ["the inputs have no dEQP result line"]:
            print("mp2-deqp-results: %s" % p, file=sys.stderr)
        return 1
    os.makedirs(d, exist_ok=True)
    with open(os.path.join(d, "slice.txt"), "w", encoding="utf-8") as fh:
        fh.write("\n".join(list(sl.LICENCE) + [
            "# %s: what ran, against which commit, when (tools/cts/log/README.md, \"The slice format\")" % name,
            "board=mp2", "set=gles2", "commit=" + a.commit, "date=" + a.date, "result=cases",
            "scope=" + " ".join(scope.split())]) + "\n")
    with open(os.path.join(d, "cases.tsv"), "w", encoding="utf-8") as fh:
        fh.write(sl.cases_text("%s: one line per case, read from dEQP consoles (%d) by tools/cts/mp2-deqp-results.py --slice"
                               % (name, len(paths)), cases))
    _, _, probs = sl.check_dir(d)
    for p in probs:
        print("%s: %s" % (d, p), file=sys.stderr)
    return 1 if probs else 0


def lines_of(path):
    with open(path) as fh:
        for l in fh:
            l = l.split("#", 1)[0].strip()
            if l:
                yield l


def exclude_patterns(path):
    out = []
    with open(path) as fh:
        for l in fh:
            l = l.rstrip("\n")
            if l.startswith("#") or not l.strip():
                continue
            out.append(l.split("\t", 1)[0].strip())
    return out


def covered(name, pats):
    return any(g == name or (g.endswith("*") and name.startswith(g[:-1])) for g in pats)


def matches(filt, name):
    return name.startswith(filt[:-1]) if filt.endswith("*") else name == filt


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--list", default=os.path.join(HERE, "mp2-deqp-gles2.txt"))
    ap.add_argument("--exclude", default=os.path.join(HERE, "mp2-deqp-gles2-exclude.txt"))
    ap.add_argument("--mustpass", default=os.path.join(HERE, "gles2-mustpass.txt"))
    ap.add_argument("--slice", metavar="DIR", help="also write DIR/slice.txt and DIR/cases.tsv")
    ap.add_argument("--commit", help="with --slice: the full sha of the image's commit")
    ap.add_argument("--date", help="with --slice: the run day, YYYY-MM-DD")
    ap.add_argument("--scope", help="with --slice: what ran (scope= text, before the console source)")
    ap.add_argument("logs", nargs="+", metavar="LOG|RUNDIR")
    a = ap.parse_args()
    if a.slice and not (a.commit and a.date):
        ap.error("--slice needs --commit and --date")
    if not a.slice and (a.commit or a.date or a.scope):
        ap.error("--commit, --date and --scope are for --slice")
    try:
        tally = load_tally()
        groups = [l.split(",") for l in lines_of(a.list)]
        excl = exclude_patterns(a.exclude)
        must = [n for n in lines_of(a.mustpass) if not covered(n, excl)]
        status, paths, sources, refused = {}, [], [], 0
        for p in a.logs:
            try:
                con, text, src = read_input(p)
            except Refused as e:
                print("mp2-deqp-results: REFUSED: %s: %s" % (p, e), file=sys.stderr)
                refused += 1
                continue
            paths.append(con)
            sources.append(src)
            status.update(tally.scan(text)["got"])
    except OSError as e:
        print("mp2-deqp-results: %s" % e, file=sys.stderr)
        return 2
    if refused:
        return 2

    def group_of(name):
        for i, fl in enumerate(groups):
            if any(matches(f, name) for f in fl):
                return i
        return None

    rows = [dict(b=0, p=0, f=0, n=0, o=0, names=[], must=0) for _ in groups]
    stray = 0
    for name, st in status.items():
        if covered(name, excl):
            continue
        i = group_of(name)
        if i is None:
            stray += 1
            continue
        r = rows[i]
        r["b"] += 1
        if st == PASS:
            r["p"] += 1
        elif st == NOTSUP:
            r["n"] += 1
        else:
            r["f" if st == FAIL else "o"] += 1
            r["names"].append(name)
    for name in must:
        i = group_of(name)
        if i is not None:
            rows[i]["must"] += 1
    for r in rows:
        r["nr"] = 0
    for name in must:
        i = group_of(name)
        if i is not None and rows[i]["b"] and name not in status:
            rows[i]["nr"] += 1
    if stray:
        print("mp2-deqp-results: %d case(s) match no group, not counted" % stray, file=sys.stderr)
    out = ["# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\t"
           "failing names (';'-separated)"]
    for i, fl in enumerate(groups):
        r = rows[i]
        out.append("%d\t%s\t%d\t%d\t%d\t%d\t%d\t%d\t%s" % (
            i, ",".join(fl), r["b"], r["p"], r["f"], r["n"], r["o"], r["nr"],
            ";".join(sorted(r["names"])) or "-"))
    print("\n".join(out))
    return write_slice(a, paths, sources) if a.slice else 0


if __name__ == "__main__":
    sys.exit(main())
