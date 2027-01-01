#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Tables of the glmark2 image's per-kick log (CONFIG_GLMARK2_KICK_SERIES).

    python3 -I tools/cts/gc_kick_table.py [--frames] CONSOLE...

Reads the "glmark2-kick:" lines of console texts, as the image prints them
(driver/samples/zephyr/glmark2/src/gm_kick_series.h; the Kconfig help of
GLMARK2_KICK_SERIES says what the fields are), with or without an 'HH:MM:SS '
or '<epoch>.<fraction> ' stamp in front. Other lines, and lines that start with
'#', are not read. Each first line of a log ("kicks T stored S ...") starts a
block of its own: one scene of one run, named by its file and line. Blocks are
never merged, as two boots or two arms of a scene are two measurements.

busy is cycles less idle; rd and wr are bytes; mc, sh, tx and ra are the raw
module counters of the block's signal set. Frame 0 of every block is left out
of the tables: it holds the scene's set-up.

Per block:
  1. for each kick number in the frame: median, minimum and maximum over the
     frames of each value, from the kicks with a reading of their own. The
     rows "frame" are the same over the frames' totals, from the frames whose
     total holds all of the frame's kicks and nothing else.
  2. with --frames: one row a frame, its total busy and rd and each kick's.
  3. counts, over every line of the block, frame 0 too: what the log dropped,
     records without a partner, lines marked "shared".

Kicks that retired in one interrupt share ONE reading, which each of their
lines repeats (irq=I/M, M above 1). It is no kick's own value: those kicks are
left out of the per-kick rows, and the reading is added once to the total of
the frame of the last of them. A frame's total ends in
  ~  a shared reading of the frame also holds kicks that are not in the frame
     (another frame's, or kicks with no line), or was counted in another one
  ?  a kick of the frame has no reading, or the frame may lack lines: a gap
     in its kick numbers; the block's last frame, when the log dropped kicks
     or stored lines are not in the text; with such missing lines also a frame
     whose last kick's id is not followed by the next line's
and such a frame is not in the "frame" rows.

Exit 0 tables printed, 2 usage, an unreadable file or a refused line (an
unknown field or a broken line, named by file and line number; nothing is
printed for any file then). Stdlib only.
"""
import argparse
import re
import statistics
import sys

MARK = "glmark2-kick: "
STAMP_RE = re.compile(r"(?:\d\d:\d\d:\d\d |\d+\.\d+ )?")
NOT_PRINTED = "not printed (the scene's name does not fit a line)"
DROPPED_RE = re.compile(r"(.+): dropped for lack of room: the scene's last (\d+) kicks and (\d+) "
                        r"retirements \(the store holds (\d+)\)")
HEAD_RE = re.compile(r"kicks (\d+) stored (\d+) dropped (\d+); retired (\d+) stored (\d+) dropped (\d+); (set=.*)")

NUM = r"\d+"
HEX = r"0x[0-9a-f]+"
SET_FIELDS = tuple((k, r"\S+") for k in ("set", "mc", "sh", "tx", "ra"))
# a kick line's fields in the order gm_kick_series_line() prints them
SUBMIT_FIELDS = (("f", NUM + r"\." + NUM), ("id", NUM), ("fence", NUM), ("to", HEX + "/" + NUM + "x" + NUM),
                 ("passes", NUM), ("draws", NUM), ("clears", NUM), ("verts", NUM), ("slot", NUM),
                 ("cmd", HEX + r"\+" + NUM), ("arena", HEX + r"\+" + NUM), ("ring", NUM),
                 ("vs", HEX + "/" + NUM), ("fs", HEX + "/" + NUM))
RETIRE_FIELDS = (("submit", NUM), ("retire", NUM), ("queued", "[01]"), ("irq", NUM + "/" + NUM))
COUNTERS = ("cycles", "idle", "rd", "wr", "mc", "sh", "tx", "ra")
COUNTER_FIELDS = tuple((k, NUM) for k in COUNTERS)
VALUES = ("busy", "rd", "wr", "mc", "sh", "tx", "ra")


class Refused(Exception):
    pass


def fields(words, want):
    """{key: value} of `words`, which must be `want`'s fields, all and in order"""
    out = {}
    for i, (key, pattern) in enumerate(want):
        if i >= len(words):
            raise Refused("broken line: it ends before the field '%s'" % key)
        got, eq, value = words[i].partition("=")
        if not eq or got != key:
            if eq and got not in [k for k, _ in want]:
                raise Refused("unknown field '%s'" % got)
            raise Refused("broken line: '%s' where the field '%s' belongs" % (words[i], key))
        if not re.fullmatch(pattern, value):
            raise Refused("broken line: the value of '%s' is '%s'" % (key, value))
        out[key] = value
    if len(words) > len(want):
        got, eq, _ = words[len(want)].partition("=")
        if eq and got not in [k for k, _ in want]:
            raise Refused("unknown field '%s'" % got)
        raise Refused("broken line: '%s' after the last field" % words[len(want)])
    return out


def parse_kick(text):
    words = text.split(" ")
    shared = words[-1] == "shared"
    if shared:
        words = words[:-1]
    n = len(SUBMIT_FIELDS)
    counters = False
    if words[n:] == ["retire=absent"]:
        f = fields(words[:n], SUBMIT_FIELDS)
    elif words[n + len(RETIRE_FIELDS):] == ["counters=absent"]:
        f = fields(words[:-1], SUBMIT_FIELDS + RETIRE_FIELDS)
    else:
        f = fields(words, SUBMIT_FIELDS + RETIRE_FIELDS + COUNTER_FIELDS)
        counters = True
    frame, nr = (int(x) for x in f["f"].split("."))
    kick = {"frame": frame, "nr": nr, "id": int(f["id"]), "retired": "irq" in f, "shared": shared, "value": None, "group": None}
    of = 1
    if kick["retired"]:
        index, of = (int(x) for x in f["irq"].split("/"))
        if not 1 <= index <= of:
            raise Refused("broken line: irq=%s" % f["irq"])
    if shared != (counters and of > 1):
        raise Refused("broken line: 'shared' does not fit irq= and the counters")
    if counters:
        c = {k: int(f[k]) for k in COUNTERS}
        c["busy"] = c["cycles"] - c["idle"]
        kick["value"] = tuple(c[k] for k in VALUES)
        if shared:
            # what the lines of one interrupt have in common
            kick["group"] = (int(f["retire"]), of) + tuple(c[k] for k in COUNTERS)
    return kick


def parse(path):
    """the blocks of one console text, and the number of scenes it says it did not print"""
    try:
        with open(path, encoding="utf-8", errors="replace", newline="") as fh:
            lines = fh.read().split("\n")
    except OSError as e:
        raise Refused("%s: %s" % (path, e.strerror))
    blocks, block, not_printed = [], None, 0
    for number, line in enumerate(lines, 1):
        line = line.rstrip("\r")
        at = line.find(MARK)
        if at < 0 or line.startswith("#"):
            continue
        try:
            if number == len(lines):
                raise Refused("broken line: the text ends inside it (no newline)")
            if not STAMP_RE.fullmatch(line[:at]):
                raise Refused("broken line: text before '%s'" % MARK.strip())
            body = line[at + len(MARK):]
            if body == NOT_PRINTED:
                not_printed += 1
                block = None
                continue
            m = DROPPED_RE.fullmatch(body)
            if m:
                if block is None or m.group(1) != block["name"]:
                    raise Refused("a 'dropped' line with no first line of its log before it")
                if (int(m.group(2)), int(m.group(3))) != (block["dropped"], block["retires_dropped"]):
                    raise Refused("the 'dropped' line's counts are not the first line's")
                continue
            name, sep, rest = body.rpartition(": ")
            if not sep or not name:
                raise Refused("broken line: no scene name")
            if rest.startswith("kicks "):
                m = HEAD_RE.fullmatch(rest)
                if not m:
                    raise Refused("broken line: the counts of a log's first line")
                total, stored, dropped, r_total, r_stored, r_dropped = (int(x) for x in m.groups()[:6])
                if total != stored + dropped or r_total != r_stored + r_dropped:
                    raise Refused("stored and dropped do not add up")
                block = {"path": path, "line": number, "name": name, "stored": stored, "dropped": dropped,
                         "retires": r_stored, "retires_dropped": r_dropped,
                         "set": fields(m.group(7).split(" "), SET_FIELDS), "kicks": {}}
                blocks.append(block)
            elif rest.startswith("f="):
                if block is None or name != block["name"]:
                    raise Refused("a kick's line with no first line of its log before it")
                kick = parse_kick(rest)
                key = (kick["frame"], kick["nr"])
                if key in block["kicks"]:
                    raise Refused("kick f=%d.%d a second time" % key)
                if len(block["kicks"]) >= block["stored"]:
                    raise Refused("more kick lines than the log's %d stored kicks" % block["stored"])
                block["kicks"][key] = kick
            else:
                raise Refused("broken line: neither a log's first line nor a kick's")
        except Refused as e:
            raise Refused("%s: line %d: %s" % (path, number, e))
    return blocks, not_printed


def frames_of(block):
    """{frame: {"kicks": {nr: kick}, "total": [..] or None, "other": bool, "lacks": bool}} and the
    shared readings in the order of their first kick: [{"value", "members": [(frame, nr)]}]"""
    frames, groups = {}, {}
    for key in sorted(block["kicks"]):
        kick = block["kicks"][key]
        fr = frames.setdefault(key[0], {"kicks": {}, "total": [0] * len(VALUES), "read": False,
                                        "other": False, "lacks": False})
        fr["kicks"][key[1]] = kick
        if kick["value"] is None:
            fr["lacks"] = True
        elif kick["group"] is None:
            fr["total"] = [a + b for a, b in zip(fr["total"], kick["value"])]
            fr["read"] = True
        else:
            groups.setdefault(kick["group"], {"value": kick["value"], "members": []})["members"].append(key)
    for group, g in groups.items():
        touched = {f for f, _ in g["members"]}
        last = frames[g["members"][-1][0]]
        last["total"] = [a + b for a, b in zip(last["total"], g["value"])]
        last["read"] = True
        if len(touched) > 1 or len(g["members"]) != group[1]:
            for f in touched:
                frames[f]["other"] = True
    for fr in frames.values():
        if sorted(fr["kicks"]) != list(range(len(fr["kicks"]))):
            fr["lacks"] = True
        if not fr["read"]:
            fr["total"] = None
    missing = len(block["kicks"]) < block["stored"]
    if frames and (block["dropped"] or missing):
        frames[max(frames)]["lacks"] = True
    if missing:
        keys = sorted(block["kicks"])
        for a, b in zip(keys, keys[1:]):
            if block["kicks"][b]["id"] != block["kicks"][a]["id"] + 1:
                frames[a[0]]["lacks"] = True
    return frames, list(groups.values())


def number(x):
    return "%d" % x if x == int(x) else "%.1f" % x


def table(rows):
    widths = [max(len(r[i]) for r in rows) for i in range(len(rows[0]))]
    for r in rows:
        print("  " + "  ".join(c.rjust(w) for c, w in zip(r, widths)))


def stats_rows(label, samples):
    """a row a value over `samples`, tuples in VALUES' order"""
    if not samples:
        return [[label, v, "0", "-", "-", "-"] for v in VALUES]
    return [[label, v, str(len(s)), number(statistics.median(s)), str(min(s)), str(max(s))]
            for v, s in zip(VALUES, zip(*samples))]


def print_kicks(frames):
    rows = [["kick", "value", "n", "median", "min", "max"]]
    nrs = sorted({nr for f, fr in frames.items() if f for nr in fr["kicks"]})
    left_out = []
    for nr in nrs:
        kicks = [fr["kicks"][nr] for f, fr in sorted(frames.items()) if f and nr in fr["kicks"]]
        own = [k["value"] for k in kicks if k["value"] is not None and not k["shared"]]
        rows += stats_rows(str(nr), own)
        if len(own) != len(kicks):
            shared = sum(k["shared"] for k in kicks)
            left_out.append("kick %d: left out: %d shared, %d with no reading"
                            % (nr, shared, len(kicks) - len(own) - shared))
    whole = [fr["total"] for f, fr in sorted(frames.items())
             if f and fr["total"] is not None and not fr["other"] and not fr["lacks"]]
    rows += stats_rows("frame", whole)
    table(rows)
    for line in left_out:
        print("  " + line)


def letters(i):
    """0 -> A, 25 -> Z, 26 -> AA"""
    return (letters(i // 26 - 1) if i >= 26 else "") + chr(ord("A") + i % 26)


def print_frames(frames, groups):
    later = [f for f in sorted(frames) if f]
    nrs = sorted({nr for f in later for nr in frames[f]["kicks"]})
    names, shown = {}, []
    for g in groups:
        if any(f for f, _ in g["members"]):
            name = letters(len(shown))
            shown.append((name, g))
            names.update((m, name) for m in g["members"])
    rows = [["frame", "busy", "rd"] + ["k%d %s" % (nr, v) for nr in nrs for v in ("busy", "rd")]]
    for f in later:
        fr = frames[f]
        mark = ("~" if fr["other"] else "") + ("?" if fr["lacks"] else "")
        row = [str(f)]
        row += [("-" if fr["total"] is None else str(fr["total"][i])) + mark for i in (0, 1)]
        for nr in nrs:
            kick = fr["kicks"].get(nr)
            if kick is None:
                row += [".", "."]
            elif kick["shared"]:
                row += ["shared " + names[(f, nr)]] * 2
            elif kick["value"] is None:
                row += ["-", "-"]
            else:
                row += [str(kick["value"][0]), str(kick["value"][1])]
        rows.append(row)
    table(rows)
    for name, g in shown:
        print("  shared %s, one reading of kicks %s: busy %d, rd %d"
              % (name, " ".join("%d.%d" % m for m in g["members"]), g["value"][0], g["value"][1]))


def print_counts(block):
    kicks = block["kicks"].values()
    retired = sum(k["retired"] for k in kicks)
    missing = block["stored"] - len(kicks)
    print("  dropped by the log: %d kicks, %d retirements" % (block["dropped"], block["retires_dropped"]))
    print("  stored kicks with no line in this text: %d" % missing)
    print("  records without a partner: %d kicks with no retirement, %s retirements with no kick line"
          % (len(kicks) - retired, "unknown" if missing else str(block["retires"] - retired)))
    print("  lines marked shared: %d" % sum(k["shared"] for k in kicks))
    print("  lines with no earlier interrupt to count from: %d"
          % sum(k["retired"] and k["value"] is None for k in kicks))


def print_block(block, with_frames):
    s = block["set"]
    frames, groups = frames_of(block)
    print("== %s (%s: line %d)" % (block["name"], block["path"], block["line"]))
    print("set %s: mc=%s sh=%s tx=%s ra=%s" % (s["set"], s["mc"], s["sh"], s["tx"], s["ra"]))
    first = len(frames[0]["kicks"]) if 0 in frames else 0
    print("frame 0, the scene's first, is skipped (%d kicks); frames read after it: %d"
          % (first, len([f for f in frames if f])))
    if any(frames):
        print("per kick number in the frame:")
        print_kicks(frames)
        if with_frames:
            print("per frame:")
            print_frames(frames, groups)
    print("counts (frame 0 too):")
    print_counts(block)


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--frames", action="store_true", help="also one row a frame")
    ap.add_argument("console", nargs="+")
    args = ap.parse_args(argv)
    blocks, not_printed = [], 0
    try:
        for path in args.console:
            b, n = parse(path)
            blocks += b
            not_printed += n
        if not blocks:
            raise Refused("no '%s' log's first line in %s" % (MARK.strip(), ", ".join(args.console)))
    except Refused as e:
        print("gc_kick_table: %s" % e, file=sys.stderr)
        return 2
    for i, block in enumerate(blocks):
        if i:
            print()
        print_block(block, args.frames)
    if not_printed:
        print("\nlogs the image says it did not print (the scene's name does not fit a line): %d" % not_printed)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
