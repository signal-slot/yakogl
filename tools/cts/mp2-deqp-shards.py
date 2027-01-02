#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Split a dEQP case list into shards that fit the DK's run lifetime.

    python3 -I tools/cts/mp2-deqp-shards.py tools/cts/gles2-mustpass.txt \
        --out DIR [--times times.tsv] [--budget-ms 15000] [--default-ms 100] \
        [--overhead-ms 0] [--max-bytes N]

Each shard is one image run, one boot of the STM32MP257F-DK. How long the dEQP
image may run is CONFIG_YAKOGL_STM32MP2_LIFETIME_S, set to 600 (seconds of
uptime) in driver/samples/zephyr/deqp/boards/
stm32mp257f_dk_stm32mp257fxx_a35.conf; the option's own default, 20
(driver/zephyr/lib/board/stm32mp2/Kconfig), is not this image's. The board
layer feeds OP-TEE's watchdog until then and resets the board then, whatever
dEQP is doing, so a case list too long for one run is cut into shards (roadmap
P9). The runner has to wait that long too (RUN_BOUND; mp2-deqp-sweep.sh sets
it to the lifetime plus 100 s when the caller has not).

--budget-ms is not that lifetime: it bounds a shard's estimated time, which
without --times is --default-ms per case. Recorded sweeps pass --budget-ms 12500
(not the default) and no --times, so a shard holds at most 125 cases; that
gives the 138-shard plan their slices (tools/cts/log/) share: for the same case
list, shard N holds the same cases in each. Keep the split reproducible: the
case list, the time table and the options decide it.

Input: a case list (one dEQP case name per line, '#' comments and blank lines
ignored; a repeated name is kept once, at its first position) and optionally a
time table (TSV: name<TAB>ms, '#' comments ignored; names not in the case list
are ignored, a case without a row costs --default-ms). The table can come from
an i.MX8MP results file: any "name<TAB>ms" extract of it will do.

Output in --out: shard-NNNN.txt (case names, one per line, in input order),
and manifest.tsv (header line, then index<TAB>cases<TAB>est_ms<TAB>file per
shard). Shards are consecutive slices of the input in input order (greedy: a
shard closes when the next case would push it past the budget), so the split
is stable and deterministic: the same inputs give the same bytes. A shard's
estimate is --overhead-ms plus the sum of its cases' ms. --max-bytes N (default
0: no limit) also closes a shard when its comma-joined filter (what the image
gets, see below) would pass N bytes: the slot's room is CONFIG_DEQP_CASE_SLOT_SIZE
- 1 (mp2-deqp-slot.py show prints it; mp2-deqp-sweep.sh passes that as
--max-bytes). A case name longer than N is an error. A case that cannot
fit a budget alone is an error (exit 1, nothing written), not an over-budget
shard.

How the deqp sample takes a case list (driver/samples/zephyr/deqp, read only):
the image runs `--deqp-case=<filter>`, by default the filter built in
(CONFIG_DEQP_CASE). The DK's board layer has no SNVS selector, so its image
has a patch slot (CONFIG_DEQP_CASE_SLOT) that mp2-deqp-slot.py writes in
zephyr.bin after the build: a filter of its own (comma-separated patterns, up
to CONFIG_DEQP_CASE_SLOT_SIZE - 1 bytes) or an index into
CONFIG_DEQP_CASE_TABLE (';'-separated filters). The sweep writes each shard's
list as that filter, so no shard needs a rebuild. The sample passes dEQP no
case-list file option, and the DK image has no file system (the --case-list of
mp2-deqp-slot.py is a file on the host, joined into the filter).

--deqp-caselist-resource: it exists. Checked in a shallow clone of
KhronosGroup/VK-GL-CTS (main), framework/common/tcuCommandLine.cpp:231
declares `Option<CaseListResource>("deqp-caselist-resource", "Read case list
(in trie format) from given file located application's assets")`. It is read
through the platform's tcu::Archive::getResource (:1753-1765) and is one of
the mutually exclusive case-list options (:1202). The file is a trie
({dEQP-GLES2{info{version,renderer}}}), not a flat list, and the resource
comes from the archive the application supplies (the sample's
deqp_archive.cpp), so using it means embedding the shard in the image.
"""
import argparse
import os
import sys


def read_lines(path):
    with open(path, encoding="utf-8") as f:
        for raw in f:
            s = raw.strip()
            if s and not s.startswith("#"):
                yield s


def load_cases(path):
    seen = set()
    cases = []
    for name in read_lines(path):
        if name not in seen:
            seen.add(name)
            cases.append(name)
    return cases


def load_times(path):
    times = {}
    for line in read_lines(path):
        parts = line.split("\t")
        if len(parts) != 2:
            raise ValueError("time table line is not name<TAB>ms: %r" % line)
        try:
            ms = int(parts[1])
        except ValueError:
            raise ValueError("time table ms is not an integer: %r" % line)
        if ms < 0:
            raise ValueError("negative ms: %r" % line)
        times[parts[0]] = ms
    return times


def plan(cases, times, budget, default_ms, overhead, max_bytes=0):
    shards = []
    cur, cur_ms, cur_b = [], overhead, 0
    for c in cases:
        nb = len(c.encode("utf-8"))
        if max_bytes and nb > max_bytes:
            raise ValueError("case %s (%d bytes) exceeds --max-bytes %d" % (c, nb, max_bytes))
        ms = times.get(c, default_ms)
        if overhead + ms > budget:
            raise ValueError("case %s (%d ms + %d ms overhead) exceeds the budget %d ms"
                             % (c, ms, overhead, budget))
        if cur and (cur_ms + ms > budget or (max_bytes and cur_b + 1 + nb > max_bytes)):
            shards.append((cur, cur_ms))
            cur, cur_ms, cur_b = [], overhead, 0
        cur_b += nb + (1 if cur else 0)
        cur.append(c)
        cur_ms += ms
    if cur:
        shards.append((cur, cur_ms))
    return shards


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("caselist")
    ap.add_argument("--out", required=True)
    ap.add_argument("--times")
    ap.add_argument("--budget-ms", type=int, default=15000)
    ap.add_argument("--default-ms", type=int, default=100)
    ap.add_argument("--overhead-ms", type=int, default=0)
    ap.add_argument("--max-bytes", type=int, default=0)
    a = ap.parse_args(argv)
    if a.budget_ms <= 0 or a.default_ms < 0 or a.overhead_ms < 0:
        ap.error("budget must be positive, default and overhead not negative")
    if a.max_bytes < 0:
        ap.error("--max-bytes must not be negative")
    try:
        cases = load_cases(a.caselist)
        times = load_times(a.times) if a.times else {}
        shards = plan(cases, times, a.budget_ms, a.default_ms, a.overhead_ms, a.max_bytes)
    except (OSError, ValueError) as e:
        print("mp2-deqp-shards: %s" % e, file=sys.stderr)
        return 1
    os.makedirs(a.out, exist_ok=True)
    rows = ["index\tcases\test_ms\tfile"]
    for i, (names, ms) in enumerate(shards):
        fn = "shard-%04d.txt" % i
        with open(os.path.join(a.out, fn), "w", encoding="utf-8", newline="\n") as f:
            f.write("".join(n + "\n" for n in names))
        rows.append("%d\t%d\t%d\t%s" % (i, len(names), ms, fn))
    with open(os.path.join(a.out, "manifest.tsv"), "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(rows) + "\n")
    print("mp2-deqp-shards: %d cases, %d shards, budget %d ms" % (len(cases), len(shards), a.budget_ms))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
