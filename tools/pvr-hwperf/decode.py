#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Decode the PowerVR HWPerf drain's console lines into per-lane tables.

usage: tools/pvr-hwperf/decode.py [--core-mhz MHZ] [--open-questions] [LOG]

LOG is a console capture (a file, or stdin when absent or "-"). The lines
read are the ones hwperf::drain_log prints (driver/rust/src/gpu/pvr/hwperf.rs,
called through pvr_fw_hwperf_drain in driver/src/pvr_fw_boot.c), anywhere in a
line, so a Zephyr log prefix ("[..] <inf> gpu_pvr: ") and colour codes do not
matter:

  pvr-hwperf: from=.. widx=.. wrap=.. size=.. fw_drops=.. packets=.. dropped=..
      other=.. tasks=.. unmatched=.. open=.. overflow=.. span_ticks=.. span_ns=..
      [busy_ticks=.. busy_ns=.. busy_open_ns=.. busy_cut=..]
      err=..                                          (one drain's totals)
  pvr-hwperf lane=L tasks=.. gpu_ticks=.. gpu_ns=.. k2s_n=.. k2s_ticks=..
      k2s_ns=..                                       (one lane of that drain)
  pvr-hwperf: off (no buffer; ...)                    (a drain with HWPerf off)
  pvr-hwperf-NAME: begin / pvr-hwperf-NAME: end       (gl_test's block markers)

For each drain it prints the totals and one row per lane: the task count, the
total and mean GPU time and the total and mean kick-to-start (k2s) time, in
microseconds at the core clock of --core-mhz (default 800, PVR_CORE_CLOCK_HZ of
pvr_fw_boot.c), recomputed from the raw ticks (1 tick = 256 core clocks,
hwperf::ticks_to_ns). The log's own *_ns fields are checked against that clock.

A drain given a join also prints one line a completed task (older drivers:
only a drain's first 80):

  pvr-hwperf kick seq=.. lane=.. src=ref|fb|none k2s_ns=.. gpu_ns=..
      post_ns=..|none [start_ns=.. end_ns=..] [ufo_fail=..] [ctx=0x..|none]
                                (post_ns, start_ns, ufo_fail, ctx: newer logs)

and the kick lines that carry post_ns give three more tables: one row a line,
one row a kick (seq) with post-to-post, post-to-geometry-start and
geometry-end-to-fragment-start, each with a summary line, and the gaps per
kick: one row a line with post-to-start, start-minus-prev-end (the task's
start less the finish of the task before it on the same lane in that drain,
S(N) - E(N-1)) and ufo_fail (the firmware's failed fence checks for that
kick), with a summary line per lane and one for ufo_fail. Kick lines without
post_ns (an older log) are skipped.

ctx is the GL context that submitted the kick (hwperf::Task::ctx; 0x0: the
kick named none, none: the driver had no record of the kick). When a drain's
kick lines carry it, a last table gives one row per context: the kick lines,
the TA and 3D GPU time (other lanes in one column) and the context's busy
time, the union of its lines' start..end (lines without start_ns and end_ns
are left out of it). Lines without the field (an older log) form the row
"-". Like the other kick tables it covers only the kick lines the drain
printed.

The glmark2 sample's per-frame drains (driver/samples/zephyr/glmark2,
GM_HWPERF) are framed by

  glmark2-hwperf: SCENE frame N: reposts +R (total T): drain begin
  glmark2-hwperf: SCENE frame N: drain end (widx W)

A drain between them prints a "glmark2 frame:" summary line with the frame's
re-post count, and the end of the output lists every such frame, one row each.

The busy fields (newer logs) give the GPU's busy time: the union of every
task's start..finish over all lanes, so two tasks at once count once. It
prints beside the lane sum, and their difference is the time counted on more
than one lane. start_ns and end_ns on a kick line (newer logs) are the task's
start and finish from the drain's first packet; the kick table shows them.

--open-questions adds a block that answers two questions of
docs/notes/am62p-slow-terrain.md from the kick lines (it needs post_ns,
start_ns and end_ns; the glmark2 per-frame drains also give ufo_fail):

  Q1: what the firmware does between posting a queued geometry kick and its
      start. For each ta kick that took at least 500 us from post to start
      (src=ref) and has a ta kick before it in the same drain, the post on the
      GPU's clock is S - K (start less post-to-start); the time up to the
      previous kick's end E is waiting for that kick, and the rest of K is
      time with the lane free. It prints S - E, both parts and the kick's
      verdict, then one line "Q1: wait-for-previous|fw-held|mixed|insufficient
      data ...": wait-for-previous if every kick with data spent most of K
      waiting for the previous one, fw-held if every one spent most of it
      with the lane free, mixed if both occur.
  Q2: why a frame's fence is only met after a re-post. For each glmark2 frame
      with reposts, the stalled kick is the ta or 3d line with the longest
      post-to-start, if that is 10 ms or more. One line a frame, "Q2: frame N:
      cause1|cause2|insufficient data ...", after the stalled seq's ta and 3d
      lines and those of seq+1..seq+3: cause2 (nothing started until the
      re-post) if the ta line itself started 10 ms or more after its post,
      cause1 (geometry ran, the fence was not signalled) if the ta line
      started sooner and the late one is the 3d line, which is the fence
      the frame waits for. Each such line then says whether the kick that
      signals the waited fence (the stalled seq's 3d line) was running at
      the re-post, taken REPOST_NS (20 ms) after its post on the drain's
      clock: "running" (started, not finished: the fence was late, the
      re-post did not unblock it), "idle" (not started yet: the re-post came
      first) or "finished" (done before it). "Q2 summary:" counts each.
  An older driver printed only a drain's first 80 kick lines (its
  KICK_LINES). A drain with exactly 80 while its totals count more tasks lost
  the kicks after them: the drain table warns, Q1 prints "insufficient data"
  or "lower bound: <verdict>", and a Q2 line of a frame with such a drain
  starts "lower bound" (or "insufficient data"). A current driver prints a
  line for every completed task, so such a drain has more than 80 and none of
  this applies.

The lane table comes from lane totals only, so the max GPU time is not in the
log: the max column prints "-" and the drain says that no job refs are
present. Standard library only.
"""
import argparse
import re
import sys
from fractions import Fraction

CLOCKS_PER_TICK = 256  # hwperf::CLOCKS_PER_TICK
ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
TOTALS = re.compile(r"pvr-hwperf: (from=\S.*)$")
OFF = re.compile(r"pvr-hwperf: off\b(.*)$")
LANE = re.compile(r"pvr-hwperf (lane=\S.*)$")
KICK = re.compile(r"pvr-hwperf kick (seq=\S.*)$")
CTX = re.compile(r"0x[0-9a-f]+")
MARK = re.compile(r"pvr-hwperf-([A-Za-z0-9_.]+): (begin|end)\b")
GM_BEGIN = re.compile(r"glmark2-hwperf: (\S+) frame (\d+): reposts \+(\d+) \(total (\d+)\): drain begin")
GM_END = re.compile(r"glmark2-hwperf: (\S+) frame (\d+): drain end\b")
# hwperf::Lane::name, in Lane::ALL's order, and what each lane runs
LANES = ("ta", "3d", "3dspm", "3dtq", "cdm", "tla", "tdm")
LANE_WHAT = {
    "ta": "geometry",
    "3d": "fragment",
    "3dspm": "partial render",
    "3dtq": "3D transfer",
    "cdm": "compute",
    "tla": "TLA",
    "tdm": "transfer",
}
TOTAL_KEYS = ("from", "widx", "wrap", "size", "fw_drops", "packets", "dropped",
              "other", "tasks", "unmatched", "open", "overflow", "span_ticks",
              "span_ns")
BUSY_KEYS = ("busy_ticks", "busy_ns", "busy_open_ns", "busy_cut")  # newer logs only
KICK_KEYS = ("seq", "k2s_ns", "gpu_ns")
LANE_KEYS = ("tasks", "gpu_ticks", "gpu_ns", "k2s_n", "k2s_ticks", "k2s_ns")


class Bad(Exception):
    pass


def fields(text, keys):
    out = {}
    for tok in text.split():
        k, sep, v = tok.partition("=")
        if not sep:
            raise Bad(f"token without '=': {tok!r}")
        if k in keys:
            if not v.isdigit():
                raise Bad(f"{k}={v!r} is not a number")
            out[k] = int(v)
        else:
            out[k] = v
    missing = [k for k in keys if k not in out]
    if missing:
        raise Bad("missing " + ", ".join(missing))
    return out


def parse_totals(text):
    # err= is a Rust Debug value (None, Some(Truncated { off: .. })) with spaces
    head, sep, err = text.partition(" err=")
    if not sep:
        raise Bad("missing err")
    f = fields(head, TOTAL_KEYS)
    if any(k in f for k in BUSY_KEYS):
        for k in BUSY_KEYS:
            v = f.get(k)
            if v is None or not v.isdigit():
                raise Bad(f"{k}={v!r} is not a number")
            f[k] = int(v)
    f["err"] = err.strip()
    return f


def ticks_ns(ticks, hz):
    """hwperf::ticks_to_ns: floor(ticks * 256 * 1e9 / hz)."""
    return ticks * CLOCKS_PER_TICK * 1_000_000_000 // hz


def us(ticks, hz, n=1):
    """ticks / n at hz, in us to 3 decimals (rounded to the ns); "-" for n=0."""
    if n == 0:
        return "-"
    ns = round(Fraction(ticks * CLOCKS_PER_TICK * 1_000_000_000, hz * n))
    return f"{ns // 1000}.{ns % 1000:03d}"


def mhz(hz):
    khz = round(Fraction(hz, 1000))
    return f"{khz // 1000}.{khz % 1000:03d}"


def read(lines, frames=None):
    """Drains in log order, and warnings (line numbers are 1-based).

    frames, when a list, gets one entry per glmark2 frame marker pair.
    """
    drains, warns = [], []
    block, block_n = None, 0
    cur = None
    gm = None
    if frames is None:
        frames = []
    for no, raw in enumerate(lines, 1):
        line = ANSI.sub("", raw).rstrip("\r\n")
        m = GM_BEGIN.search(line)
        if m:
            if gm is not None:
                warns.append(f"line {no}: glmark2 frame {gm['frame']} has no drain end marker")
            gm = {"line": no, "scene": m.group(1), "frame": int(m.group(2)),
                  "reposts": int(m.group(3)), "total": int(m.group(4)), "drains": []}
            frames.append(gm)
            cur = None
            continue
        m = GM_END.search(line)
        if m:
            if gm is None or (gm["scene"], gm["frame"]) != (m.group(1), int(m.group(2))):
                warns.append(f"line {no}: glmark2 frame {m.group(2)} drain end that did not begin")
            gm = None
            cur = None
            continue
        m = MARK.search(line)
        if m:
            name, what = m.groups()
            if what == "begin":
                block, block_n = name, 0
            else:
                if block != name:
                    warns.append(f"line {no}: end of block {name} that did not begin")
                block = None
            cur = None
            continue
        m = TOTALS.search(line)
        if m:
            try:
                tot = parse_totals(m.group(1))
            except Bad as e:
                warns.append(f"line {no}: totals line not read ({e})")
                cur = None
                continue
            block_n += 1 if block else 0
            cur = {"line": no, "block": block, "nth": block_n, "off": False,
                   "tot": tot, "lanes": {}}
            drains.append(cur)
            if gm is not None:
                cur["gm"] = gm
                gm["drains"].append(cur)
            continue
        m = OFF.search(line)
        if m:
            block_n += 1 if block else 0
            drains.append({"line": no, "block": block, "nth": block_n,
                           "off": True, "why": m.group(1).strip(), "lanes": {}})
            if gm is not None:
                drains[-1]["gm"] = gm
                gm["drains"].append(drains[-1])
            cur = None
            continue
        m = KICK.search(line)
        if m:
            if cur is None:
                warns.append(f"line {no}: kick line with no totals line before it")
                continue
            cur["kick_lines"] = cur.get("kick_lines", 0) + 1
            try:
                f = fields(m.group(1), KICK_KEYS)
            except Bad as e:
                warns.append(f"line {no}: kick line not read ({e})")
                continue
            post = f.get("post_ns")
            if post is None:
                continue  # a log from before the post time was printed
            if post != "none" and not post.isdigit():
                warns.append(f"line {no}: kick line not read (post_ns={post!r} is not a number)")
                continue
            span = [f.get("start_ns"), f.get("end_ns")]
            if any(v is not None and not v.isdigit() for v in span):
                warns.append(f"line {no}: kick line not read (start_ns or end_ns is not a number)")
                continue
            ufo = f.get("ufo_fail")
            if ufo is not None and not ufo.isdigit():
                warns.append(f"line {no}: kick line not read (ufo_fail={ufo!r} is not a number)")
                continue
            ctx = f.get("ctx")
            if ctx is not None and ctx != "none" and not CTX.fullmatch(ctx):
                warns.append(f"line {no}: kick line not read (ctx={ctx!r} is not 0x<hex> or none)")
                continue
            cur.setdefault("kicks", []).append(
                {"seq": f["seq"], "lane": f.get("lane", "?"), "src": f.get("src", "?"),
                 "k2s_ns": f["k2s_ns"], "gpu_ns": f["gpu_ns"],
                 "post_ns": None if post == "none" else int(post),
                 "start_ns": None if span[0] is None else int(span[0]),
                 "end_ns": None if span[1] is None else int(span[1]),
                 "ufo_fail": None if ufo is None else int(ufo),
                 "ctx": ctx if ctx in (None, "none") else int(ctx, 16)})
            continue
        m = LANE.search(line)
        if m:
            if cur is None:
                warns.append(f"line {no}: lane line with no totals line before it")
                continue
            try:
                f = fields(m.group(1), LANE_KEYS)
            except Bad as e:
                warns.append(f"line {no}: lane line not read ({e})")
                continue
            name = f["lane"]
            if name not in LANES:
                warns.append(f"line {no}: unknown lane {name!r}")
            if name in cur["lanes"]:
                warns.append(f"line {no}: lane {name} twice in drain at line {cur['line']}")
            cur["lanes"][name] = f
    if block is not None:
        warns.append(f"end of log: block {block} has no end marker")
    if gm is not None:
        warns.append(f"end of log: glmark2 frame {gm['frame']} has no drain end marker")
    return drains, warns


def label(d):
    if d["block"] is None:
        return "unmarked"
    if d["nth"] == 1:
        return f"block {d['block']}, drain 1 (the start mark: boot and warm-up)"
    return f"block {d['block']}, drain {d['nth']} (measured)"


def ns_us(ns):
    return f"{ns // 1000}.{ns % 1000:03d}"


def sns_us(ns):
    """ns_us with a sign: a negative value prints with a leading '-'."""
    return ("-" if ns < 0 else "") + ns_us(abs(ns))


def show_kicks(d, w):
    """The kick lines that carry post_ns: post time, post-to-start, GPU time.

    A kick's post-to-start is its k2s_ns when src=ref: that k2s runs from the
    kick's own post to its start. With src=fb (no usable post time) k2s is
    from the firmware's BGSTART, so the column prints "-" and the summary
    leaves the kick out.
    """
    kicks = d["kicks"]
    cap = f"; the drain prints at most {KICK_LINES}" if len(kicks) <= KICK_LINES else ""  # an older driver's cap
    w(f"  kicks with a post time field ({len(kicks)} lines{cap}):\n")
    # start_us and end_us only for a log whose kick lines carry them
    span = any(k["start_ns"] is not None for k in kicks)
    w(f"  {'seq':>6} {'lane':<6} {'src':<5} {'post_us':>13} {'post_to_start_us':>17} {'gpu_us':>10}"
      + (f" {'start_us':>10} {'end_us':>10}" if span else "") + "\n")
    ref = []
    for k in kicks:
        p2s = k["k2s_ns"] if k["src"] == "ref" and k["post_ns"] is not None else None
        if p2s is not None:
            ref.append(p2s)
        w(f"  {k['seq']:>6} {k['lane']:<6} {k['src']:<5}"
          f" {'-' if k['post_ns'] is None else ns_us(k['post_ns']):>13}"
          f" {'-' if p2s is None else ns_us(p2s):>17} {ns_us(k['gpu_ns']):>10}"
          + (f" {'-' if k['start_ns'] is None else ns_us(k['start_ns']):>10}"
             f" {'-' if k['end_ns'] is None else ns_us(k['end_ns']):>10}" if span else "") + "\n")
    if ref:
        w(f"  post-to-start: {len(ref)} of {len(kicks)} kicks, mean {ns_us(round(sum(ref) / len(ref)))} us"
          f" a kick, sum {ns_us(sum(ref))} us\n")
    else:
        w(f"  post-to-start: 0 of {len(kicks)} kicks have a post time (no mean, no sum)\n")
    t = d["tot"]["tasks"]
    if t > len(kicks):
        w(f"  note: the drain has {t} tasks, {len(kicks)} kick lines: the sum covers only those\n")
    if capped(d):
        w(f"  warning: the drain hit the {KICK_LINES}-kick cap ({d['kick_lines']} kick lines, {t} tasks):"
          " the kicks past it are not in the log\n")
    show_per_kick(kicks, w)
    show_gaps(kicks, w)
    if any(k["ctx"] is not None for k in kicks):
        show_contexts(kicks, w)


def union_ns(spans):
    """The length of the union of (start, end) spans, in their unit."""
    total, end = 0, None
    for a, b in sorted(spans):
        if end is None or a > end:
            total += b - a
            end = b
        elif b > end:
            total += b - end
            end = b
    return total


def ctx_name(c):
    """A kick line's ctx as the table prints it: 0x.., none, or - (absent)."""
    return "-" if c is None else c if c == "none" else f"0x{c:x}"


def show_contexts(kicks, w):
    """One row per GL context: kick lines, TA, 3D and other GPU time, busy."""
    by = {}
    for k in kicks:
        by.setdefault(k["ctx"], []).append(k)
    order = sorted(c for c in by if isinstance(c, int)) + [c for c in ("none", None) if c in by]
    w("  per GL context (ctx on the kick lines; busy: the union of the context's lines' start..end):\n")
    w(f"  {'ctx':>10} {'tasks':>5} {'ta_n':>5} {'ta_gpu_us':>12} {'3d_n':>5} {'3d_gpu_us':>12}"
      f" {'other_gpu_us':>12} {'busy_us':>12}\n")
    unspanned = 0
    for c in order:
        ks = by[c]
        ta = [k["gpu_ns"] for k in ks if k["lane"] == "ta"]
        td = [k["gpu_ns"] for k in ks if k["lane"] == "3d"]
        other = sum(k["gpu_ns"] for k in ks if k["lane"] not in ("ta", "3d"))
        spans = [(k["start_ns"], k["end_ns"]) for k in ks
                 if k["start_ns"] is not None and k["end_ns"] is not None]
        unspanned += len(ks) - len(spans)
        w(f"  {ctx_name(c):>10} {len(ks):>5} {len(ta):>5} {ns_us(sum(ta)):>12} {len(td):>5} {ns_us(sum(td)):>12}"
          f" {ns_us(other):>12} {ns_us(union_ns(spans)) if spans else '-':>12}\n")
    if unspanned:
        w(f"  note: {unspanned} kick lines have no start_ns and end_ns: busy leaves them out\n")


def post_to_start(k):
    """A kick line's post-to-start in ns: its k2s with src=ref, else None."""
    return k["k2s_ns"] if k["src"] == "ref" and k["post_ns"] is not None else None


def gaps(kicks):
    """Each kick line with its start-minus-prev-end: start_ns less the end_ns
    of the line before it on the same lane in the drain (kick lines are in
    finish order, one task a lane at a time), None without one."""
    prev, out = {}, []
    for k in kicks:
        p = prev.get(k["lane"])
        g = k["start_ns"] - p if k["start_ns"] is not None and p is not None else None
        out.append((k, g))
        if k["end_ns"] is not None:
            prev[k["lane"]] = k["end_ns"]
        else:
            prev.pop(k["lane"], None)
    return out


def show_gaps(kicks, w):
    """One row a kick line: post-to-start, S(N) - E(N-1) on its lane, ufo_fail."""
    rows = gaps(kicks)
    w("  gaps per kick, in log order (start_minus_prev_end: start less the finish of the lane's task"
      " before it in this drain):\n")
    w(f"  {'seq':>6} {'lane':<6} {'src':<5} {'post_to_start_us':>17} {'start_minus_prev_end_us':>24}"
      f" {'ufo_fail':>8}\n")
    for k, g in rows:
        p2s = post_to_start(k)
        w(f"  {k['seq']:>6} {k['lane']:<6} {k['src']:<5} {'-' if p2s is None else ns_us(p2s):>17}"
          f" {'-' if g is None else sns_us(g):>24}"
          f" {'-' if k['ufo_fail'] is None else k['ufo_fail']:>8}\n")
    lanes = [n for n in LANES if any(k["lane"] == n for k in kicks)]
    lanes += sorted({k["lane"] for k in kicks} - set(LANES))
    for n in lanes:
        of = [g for k, g in rows if k["lane"] == n]
        vals = [g for g in of if g is not None]
        if vals:
            w(f"  start-minus-prev-end {n}: {len(vals)} of {len(of)} kicks,"
              f" mean {sns_us(round(Fraction(sum(vals), len(vals))))} us,"
              f" min {sns_us(min(vals))} us, max {sns_us(max(vals))} us\n")
        else:
            w(f"  start-minus-prev-end {n}: 0 of {len(of)} kicks\n")
    ufo = [k["ufo_fail"] for k in kicks if k["ufo_fail"] is not None]
    if ufo:
        w(f"  ufo_fail: {sum(ufo)} failed checks over {len(ufo)} kick lines,"
          f" {sum(1 for u in ufo if u)} with at least one\n")
    else:
        w("  ufo_fail: not on the kick lines (no UFO packets in the drain, or an older log)\n")


def frame_stats(f):
    """Over a glmark2 frame's drains: kick lines, the max post-to-start, the
    max start-minus-prev-end and the ufo_fail sum (None where no line had it)."""
    kicks = [k for d in f["drains"] for k in d.get("kicks", [])]
    p2s = [v for v in map(post_to_start, kicks) if v is not None]
    sme = [g for d in f["drains"] for _, g in gaps(d.get("kicks", [])) if g is not None]
    ufo = [k["ufo_fail"] for k in kicks if k["ufo_fail"] is not None]
    return (len(kicks), max(p2s) if p2s else None, max(sme) if sme else None,
            sum(ufo) if ufo else None)


def frame_line(f):
    n, p2s, sme, ufo = frame_stats(f)
    return (f"glmark2 frame: {f['scene']} frame {f['frame']}, reposts +{f['reposts']} (total {f['total']}),"
            f" {n} kick lines, post-to-start max {'-' if p2s is None else ns_us(p2s)} us,"
            f" start-minus-prev-end max {'-' if sme is None else sns_us(sme)} us,"
            f" ufo_fail {'-' if ufo is None else ufo}")


def show_frames(frames, drains, w):
    """One row per glmark2 frame marker pair, in log order."""
    w("\nglmark2 frames (between glmark2-hwperf: markers):\n")
    w(f"  {'scene':<12} {'frame':>5} {'reposts':>7} {'drain':>5} {'kicks':>5} {'p2s_max_us':>11}"
      f" {'s_minus_e_max_us':>16} {'ufo_fail':>8}\n")
    index = {id(d): i for i, d in enumerate(drains, 1)}
    for f in frames:
        n, p2s, sme, ufo = frame_stats(f)
        dr = ",".join(str(index[id(d)]) for d in f["drains"]) or "-"
        w(f"  {f['scene']:<12} {f['frame']:>5} {'+' + str(f['reposts']):>7} {dr:>5} {n:>5}"
          f" {'-' if p2s is None else ns_us(p2s):>11} {'-' if sme is None else sns_us(sme):>16}"
          f" {'-' if ufo is None else ufo:>8}\n")
    w(f"  {len(frames)} frames, {sum(1 for f in frames if f['reposts'])} with a re-post,"
      f" {sum(f['reposts'] for f in frames)} re-posts\n")


SLOW_NS = 500_000       # Q1: a queued kick this slow from post to start is looked at
STALL_NS = 10_000_000   # Q2: a kick this late is the one the re-post freed
REPOST_NS = 20_000_000  # the render service re-posts a fence that has not moved for this long
KICK_LINES = 80         # an older driver's drain printed at most this many kick lines


def capped(d):
    """True for an older driver's drain that hit the kick-line cap: it printed
    exactly KICK_LINES kick lines and its totals count more tasks, so the later
    ones are lost. A current driver prints every task, so more than KICK_LINES
    lines never come from a cap."""
    t = d.get("tot")
    return bool(t) and d.get("kick_lines", 0) == KICK_LINES and t["tasks"] > d["kick_lines"]


def cap_drains(drains):
    return [d for d in drains if capped(d)]


def q1_rows(drains):
    """Slow ta kicks with the split of post-to-start into wait for the
    previous kick and time with the lane free, all in ns and the drain's
    clock: post = S - K; the previous ta kick's end E; waited = clamp(E - post,
    0, K); free = K - waited."""
    rows, slow = [], 0
    for d in drains:
        prev = None
        for k in d.get("kicks", []):
            if k["lane"] != "ta":
                continue
            p, prev = prev, k["end_ns"]
            K = post_to_start(k)
            if K is None or K < SLOW_NS:
                continue
            slow += 1
            if k["start_ns"] is None or p is None:
                continue
            post = k["start_ns"] - K
            waited = min(max(p - post, 0), K)
            rows.append({"seq": k["seq"], "K": K, "s_e": k["start_ns"] - p, "waited": waited,
                         "free": K - waited, "ufo": k["ufo_fail"],
                         "v": "wait-for-previous" if waited >= K - waited else "fw-held"})
    return rows, slow


def show_q1(drains, w):
    rows, slow = q1_rows(drains)
    w(f"\nopen questions (SLOW {ns_us(SLOW_NS)} us, STALL {ns_us(STALL_NS)} us):\n")
    w(f"  Q1 per slow ta kick: {'seq':>6} {'post_to_start_us':>17} {'S_minus_prev_E_us':>18}"
      f" {'waited_prev_us':>15} {'lane_free_us':>13} {'ufo_fail':>8} verdict\n")
    for r in rows:
        w(f"  {'':<20}{r['seq']:>6} {ns_us(r['K']):>17} {sns_us(r['s_e']):>18} {ns_us(r['waited']):>15}"
          f" {ns_us(r['free']):>13} {'-' if r['ufo'] is None else r['ufo']:>8} {r['v']}\n")
    kinds = {r["v"] for r in rows}
    verdict = "mixed" if len(kinds) == 2 else (kinds.pop() if kinds else "insufficient data")
    cd = cap_drains(drains)
    if cd:
        # kicks past the cap are lost: a slow kick may be missing, so a verdict
        # from the rest is a lower bound, and no row means nothing is known
        verdict = "lower bound: " + verdict if rows else "insufficient data"
        w(f"Q1: {verdict}: {len(cd)} drain(s) hit the {KICK_LINES}-kick cap, kicks past it are not in the log;"
          f" {len(rows)} of {slow} slow ta kicks seen have a previous ta kick and a span\n")
    elif rows:
        tw, tf = sum(r["waited"] for r in rows), sum(r["free"] for r in rows)
        w(f"Q1: {verdict}: {len(rows)} of {slow} slow ta kicks have a previous ta kick and a span;"
          f" waiting for the previous {ns_us(tw)} us, lane free {ns_us(tf)} us\n")
    else:
        w(f"Q1: {verdict}: {slow} slow ta kicks, none with a previous ta kick in its drain and"
          " post_ns, start_ns and end_ns\n")


def fence_state(stall, kicks, repost_ns):
    """Was the kick that signals the waited fence running at the re-post?

    The waited fence is signalled by the stalled seq's 3d line (its own line
    when there is none). Its post on the drain's clock is S - K; the re-post
    came repost_ns later. running: started and not finished then, the fence
    was late and the re-post did not unblock it; idle: not started then, the
    re-post preceded its start; finished: done before the re-post.
    Returns (state, kick) with state None when the span is missing."""
    k = next((x for x in kicks if x["seq"] == stall["seq"] and x["lane"] == "3d"), stall)
    K = post_to_start(k)
    if K is None or k["start_ns"] is None or k["end_ns"] is None:
        return None, k
    r = k["start_ns"] - K + repost_ns
    if k["start_ns"] > r:
        return "idle", k
    return ("running" if r < k["end_ns"] else "finished"), k


FENCE_WORD = {"running": "fence kick running at the re-post (the fence was late, the re-post did not unblock it)",
              "idle": "fence kick idle at the re-post (not started until then)",
              "finished": "fence kick finished before the re-post"}


def q2_frame(f, repost_ns=REPOST_NS):
    """(verdict, text, state) for one glmark2 frame with a re-post."""
    v, text, state = q2_cause(f, repost_ns)
    if any(capped(d) for d in f["drains"]):
        v = "lower bound" if v != "insufficient data" else v
        text += f" [a drain of the frame hit the {KICK_LINES}-kick cap: kicks past it are not in the log]"
    return v, text, state


def q2_cause(f, repost_ns):
    kicks = [k for d in f["drains"] for k in d.get("kicks", [])]
    lines = [(k, post_to_start(k)) for k in kicks]
    lines = [(k, p) for k, p in lines if p is not None and k["lane"] in ("ta", "3d")]
    if not lines:
        return "insufficient data", "no ta or 3d kick line with a post time in the frame's drain", None
    stall, K = max(lines, key=lambda kp: kp[1])
    if K < STALL_NS:
        return ("insufficient data", f"longest post-to-start {ns_us(K)} us (seq {stall['seq']}"
                f" {stall['lane']}) is under {ns_us(STALL_NS)} us; the stalled kick is not in the drain", None)
    seq = stall["seq"]
    near = [k for k in kicks if seq <= k["seq"] <= seq + 3 and k["lane"] in ("ta", "3d")]
    ta = next((k for k in near if k["seq"] == seq and k["lane"] == "ta"), None)
    desc = "; ".join(
        f"seq {k['seq']} {k['lane']} post-to-start "
        f"{'-' if post_to_start(k) is None else ns_us(post_to_start(k))} us"
        f" start {'-' if k['start_ns'] is None else ns_us(k['start_ns'])} us"
        f" end {'-' if k['end_ns'] is None else ns_us(k['end_ns'])} us"
        f" ufo_fail {'-' if k['ufo_fail'] is None else k['ufo_fail']}"
        for k in near)
    tap = post_to_start(ta) if ta else None
    if tap is None:
        return "insufficient data", f"re-posted seq {seq} has no ta line with a post time: {desc}", None
    if tap >= STALL_NS:
        st, fk = fence_state(stall, kicks, repost_ns)
        return "cause2", f"nothing started until the re-post (seq {seq} geometry started {ns_us(tap)} us after its post): {desc}", st
    if ta["start_ns"] is None or ta["end_ns"] is None:
        return "insufficient data", f"seq {seq} ta line has no start_ns or end_ns: {desc}", None
    if stall["lane"] == "3d":
        st, fk = fence_state(stall, kicks, repost_ns)
        return "cause1", f"geometry ran at once (seq {seq} {ns_us(tap)} us) and the later fence was not met: {desc}", st
    return "insufficient data", f"{desc}", None


def show_q2(frames, w, repost_ns=REPOST_NS):
    rep = [f for f in frames if f["reposts"]]
    if not rep:
        w("Q2: insufficient data: no glmark2 frame with a re-post in the log\n")
    counts = {}
    for f in rep:
        v, text, state = q2_frame(f, repost_ns)
        counts[state] = counts.get(state, 0) + 1
        if state is not None:
            w(f"Q2: frame {f['frame']}: {v}: {FENCE_WORD[state]}: {text}\n")
        else:
            w(f"Q2: frame {f['frame']}: {v}: {text}\n")
    if rep:
        bound = " (a lower bound: a drain hit the cap)" if any(
            capped(d) for f in rep for d in f["drains"]) else ""
        w(f"Q2 summary: {len(rep)} re-posted frames, fence kick running at the re-post {counts.get('running', 0)},"
          f" idle at the re-post {counts.get('idle', 0)}, finished before it {counts.get('finished', 0)},"
          f" not decidable {counts.get(None, 0)} (re-post taken {ns_us(repost_ns)} us after the post){bound}\n")


def mean_us(vals):
    return ns_us(round(Fraction(sum(vals), len(vals))))


def show_per_kick(kicks, w):
    """One row a kick (the ta and 3d lines of one seq), from its own post.

    post_to_post is this kick's post less the post of the kick before it
    (seq - 1), both on the CPU's clock. post_to_geom is the ta line's k2s and
    geom_to_frag is the 3d line's k2s less the ta line's k2s and GPU time
    (geometry end to fragment start); both need src=ref, else "-".
    """
    by, twice = {}, 0
    for k in kicks:
        if k["seq"] == 0 or k["lane"] not in ("ta", "3d"):
            continue
        e = by.setdefault(k["seq"], {})
        if k["lane"] in e:
            twice += 1
            continue
        e[k["lane"]] = k
    if not by:
        return
    post = {}
    for seq, e in by.items():
        ps = {k["post_ns"] for k in e.values() if k["post_ns"] is not None}
        if len(ps) == 1:
            post[seq] = ps.pop()

    def own(e, lane):
        k = e.get(lane)
        return k if k and k["src"] == "ref" and k["post_ns"] is not None else None

    w(f"  per kick, each from its own post ({len(by)} kicks; ta and 3d lines joined by seq):\n")
    w(f"  {'seq':>6} {'post_us':>13} {'post_to_post_us':>15} {'post_to_geom_us':>15} {'geom_us':>10}"
      f" {'geom_to_frag_us':>15} {'frag_us':>10}\n")
    p2p, p2g, g2f = [], [], []
    for seq in sorted(by):
        e = by[seq]
        cols = ["-"] * 6
        if seq in post:
            cols[0] = ns_us(post[seq])
            if seq - 1 in post and post[seq] >= post[seq - 1]:
                p2p.append(post[seq] - post[seq - 1])
                cols[1] = ns_us(p2p[-1])
        ta, td = own(e, "ta"), own(e, "3d")
        if ta:
            p2g.append(ta["k2s_ns"])
            cols[2] = ns_us(ta["k2s_ns"])
        if "ta" in e:
            cols[3] = ns_us(e["ta"]["gpu_ns"])
        if ta and td and td["k2s_ns"] >= ta["k2s_ns"] + ta["gpu_ns"]:
            g2f.append(td["k2s_ns"] - ta["k2s_ns"] - ta["gpu_ns"])
            cols[4] = ns_us(g2f[-1])
        if "3d" in e:
            cols[5] = ns_us(e["3d"]["gpu_ns"])
        w(f"  {seq:>6} {cols[0]:>13} {cols[1]:>15} {cols[2]:>15} {cols[3]:>10} {cols[4]:>15} {cols[5]:>10}\n")
    for name, vals, sum_too in (("post-to-post", p2p, True), ("post-to-geom-start", p2g, False),
                                ("geom-end-to-frag-start", g2f, False)):
        if vals:
            w(f"  {name}: {len(vals)} of {len(by)} kicks, mean {mean_us(vals)} us"
              + (f", sum {ns_us(sum(vals))} us" if sum_too else "")
              + f", min {ns_us(min(vals))} us, max {ns_us(max(vals))} us\n")
        else:
            w(f"  {name}: 0 of {len(by)} kicks\n")
    if twice:
        w(f"  note: {twice} kick lines repeat a seq and lane already seen; the first is used\n")


def show(drains, warns, hz, out, frames=(), open_q=False):
    w = out.write
    w(f"core clock {mhz(hz)} MHz (--core-mhz); 1 tick = {CLOCKS_PER_TICK} clocks\n")
    for i, d in enumerate(drains, 1):
        w(f"\ndrain {i} (line {d['line']}): {label(d)}\n")
        if d["off"]:
            w(f"  HWPerf off {d['why']}\n".rstrip() + "\n")
            if d.get("gm"):
                w(f"  {frame_line(d['gm'])}\n")
            continue
        t = d["tot"]
        w("  " + " ".join(f"{k}={t[k]}" for k in TOTAL_KEYS[:12]) + f" err={t['err']}\n")
        w(f"  span {us(t['span_ticks'], hz)} us\n")
        busy = "busy_ticks" in t
        if busy:
            lane_ticks = sum(f["gpu_ticks"] for f in d["lanes"].values())
            twice = lane_ticks * CLOCKS_PER_TICK * 10**9 - t["busy_ticks"] * CLOCKS_PER_TICK * 10**9 \
                + t["busy_open_ns"] * hz
            w(f"  busy {us(t['busy_ticks'], hz)} us (union of the tasks over all lanes), lane sum"
              f" {us(lane_ticks, hz)} us: {ns_us(max(0, round(Fraction(twice, hz))))} us on more than one"
              f" lane at once\n")
            if t["busy_open_ns"]:
                w(f"  busy includes {ns_us(t['busy_open_ns'])} us of tasks still running at the drain"
                  " (counted to its last packet; log's ns)\n")
        # the log's ns at the clock pvr_fw_boot.c passed: same as ours?
        pairs = [(t["span_ticks"], t["span_ns"])]
        if busy:
            pairs.append((t["busy_ticks"], t["busy_ns"]))
        for f in d["lanes"].values():
            pairs += [(f["gpu_ticks"], f["gpu_ns"]), (f["k2s_ticks"], f["k2s_ns"])]
        if any(ticks_ns(tk, hz) != ns for tk, ns in pairs):
            tk, ns = max(pairs)
            implied = f"{mhz(Fraction(tk * CLOCKS_PER_TICK * 10**9, ns))} MHz" if ns else "unknown"
            w(f"  note: the log's *_ns are not at {mhz(hz)} MHz (implied {implied});"
              " the table uses the ticks at --core-mhz\n")
        notes = []
        if t["fw_drops"] or t["dropped"]:
            notes.append(f"packets lost (fw_drops={t['fw_drops']}, dropped={t['dropped']})")
        if t["err"] != "None":
            notes.append(f"reader stopped: {t['err']}")
        if t.get("busy_cut"):
            notes.append(f"busy may be off (busy_cut={t['busy_cut']}: stamps out of order or"
                         " more stretches than the drain holds)")
        if t["unmatched"] or t["open"] or t["overflow"]:
            notes.append(f"unpaired tasks (unmatched={t['unmatched']}, open={t['open']},"
                         f" overflow={t['overflow']})")
        lane_sum = sum(f["tasks"] for f in d["lanes"].values())
        if lane_sum != t["tasks"]:
            notes.append(f"lane tasks sum to {lane_sum}, totals line says {t['tasks']}")
        for n in notes:
            w(f"  warning: {n}\n")
        w(f"  {'lane':<6} {'engine':<14} {'count':>6} {'gpu_total_us':>13} {'gpu_mean_us':>12}"
          f" {'gpu_max_us':>10} {'k2s_n':>6} {'k2s_total_us':>13} {'k2s_mean_us':>12}\n")
        order = [n for n in LANES if n in d["lanes"]] + sorted(n for n in d["lanes"] if n not in LANES)
        for n in order:
            f = d["lanes"][n]
            w(f"  {n:<6} {LANE_WHAT.get(n, '?'):<14} {f['tasks']:>6}"
              f" {us(f['gpu_ticks'], hz):>13} {us(f['gpu_ticks'], hz, f['tasks']):>12}"
              f" {'-':>10} {f['k2s_n']:>6} {us(f['k2s_ticks'], hz):>13}"
              f" {us(f['k2s_ticks'], hz, f['k2s_n']):>12}\n")
        if not d["lanes"]:
            w("  (no lane lines)\n")
        w("  job refs: none in the log (drain_log prints lane totals, not tasks)\n")
        if d.get("kicks"):
            show_kicks(d, w)
        if d.get("gm"):
            w(f"  {frame_line(d['gm'])}\n")
    if not drains:
        w("\nno pvr-hwperf drain lines in the log\n")
    if frames:
        show_frames(frames, drains, w)
    if open_q:
        show_q1(drains, w)
        show_q2(frames, w)
    for m in warns:
        w(f"warning: {m}\n")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("log", nargs="?", default="-", help="console log (default stdin)")
    ap.add_argument("--core-mhz", type=Fraction, default=Fraction(800),
                    help="GPU core clock in MHz (default 800)")
    ap.add_argument("--open-questions", action="store_true",
                    help="add the Q1 (post-to-start gap) and Q2 (re-posted frame) verdict block")
    a = ap.parse_args(argv)
    hz = round(a.core_mhz * 1_000_000)
    if hz <= 0:
        ap.error("--core-mhz must be positive")
    if a.log == "-":
        lines = sys.stdin.read().splitlines()
    else:
        with open(a.log, encoding="utf-8", errors="replace") as fh:
            lines = fh.read().splitlines()
    frames = []
    drains, warns = read(lines, frames)
    show(drains, warns, hz, sys.stdout, frames, a.open_questions)
    return 0 if drains else 1


if __name__ == "__main__":
    sys.exit(main())
