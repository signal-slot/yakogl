#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The glmark2 image's per-kick log (CONFIG_GLMARK2_KICK_SERIES) as one table
per scene.

  python3 -I tools/cts/gc_kick_table.py [--frames] [--addresses] LOG... | -

LOG is a console text (- is stdin). The lines read are the "glmark2-kick:"
lines of driver/samples/zephyr/glmark2/src/gm_kick_series.h and the two
"not printed" lines of src/main.cpp; the option's help in the sample's Kconfig
says what each field is. All other lines are ignored.

rd and wr are the bytes the image printed, not rescaled. Each scene names the
bytes a count of the GPU's byte counters they were made with: a log's first
line ends in ", count C B", and one without it is from an image that used 8,
half of what the GPU moves (gc_render.h GC_HI_COUNT_BYTES). A first line that
goes on with ", ungate G" is from an older image, which could turn clock gating
off for the scene; its kicks also have rb and rl, the read bursts and read
lasts.

For every scene (each first line of a log starts one) and each kick number n
in the frame: the median/min/max over the frames of busy (cyc - idle), rd, wr
the signal set's mc, sh, tx, ra, and rb, rl where the scene has them. Each
scene's first frame (f=0) is skipped.

Kicks that one interrupt retired ("shared=N") have one reading, which each of
their lines repeats. It is no kick's own value: it is left out of the per-kick
figures and counted once in its frame. With --frames, after each table, one
row a frame: busy and rd of each kick ("s": shared, "?": no retire record, or a
line that is or may be missing, "-": the frame has no such kick), the frame's
shared readings ("+" after a sum: lines may be missing, so it may be more),
and its total ("-" when a part of the frame has no reading or may be missing).
A reading shared by two frames cannot be split: it is counted in the later one,
the earlier has no total, and the note says so. A frame that holds a shared
reading one of whose lines may be the missing one has no total either.

With --addresses, one row for each kick number and address set its kicks name
(the "ad=" lines: what the kick's largest draw read and tested): in how many
frames, the median/min/max of busy and rd over the own readings, and the
addresses: vertex streams, index buffer, vertex and fragment textures, depth
target. "N:" before a list is how many there are; "+K" after it says that the
image left K of them out. "?" is a set whose own line is not here. A console
from an image that did not log addresses says so; its other tables are as ever.

A lost console line is found by id: the backend numbers its kicks one by one
(src/vivante/backend.rs), so a jump in id is that many lines that are not here,
and n says how many of them began the next line's frame. Lines that are
stored, are not here and are not in a jump leave the scene's last frame in the
console without a total.

The values are differences to the interrupt before, so idle time before a kick
is in its cyc (not in busy). After a GPU reset within a scene the next
difference means nothing; the log's lines do not show that.

Exit: 0; 1 no "glmark2-kick:" line in the input; 2 usage, or a broken line or
an unknown field (named with its file and line number; no table is printed).
"""
import re
import statistics
import sys

TAG = "glmark2-kick:"
NO_RECORD = " no retire record"
HEAD = re.compile(
    r"(?P<name>.*): set (?P<set>\S+) \(mc=(?P<mc>\w+) sh=(?P<sh>\w+) tx=(?P<tx>\w+) "
    r"ra=(?P<ra>\w+)\) kicks (?P<kicks>\d+) stored (?P<stored>\d+) left out (?P<lost>\d+), "
    r"retired (?P<retired>\d+) left out (?P<rlost>\d+)(?:, count (?P<unit>\d+) B"
    r"(?:, ungate (?P<ungate>[12]))?)?")
UNGATED = {"1": "module clock gating off", "2": "module clock gating and the pulse eater off"}
# a first line that names no unit: an image that took one count of the GPU's
# byte counters for 8 bytes, where it is 16 (gc_render.h GC_HI_COUNT_BYTES)
OLD_UNIT = "8 B a count (none named: an old image; the GPU counts 16, so rd and wr are half)"
NO_NAME = "not printed (the scene's name does not fit a line)"
NO_LINE = re.compile(r"kick (\d+) not printed \(it does not fit a line\)")

NUM = r"\d+"
HEX = r"0x[0-9a-f]{8}"
# the fields of a kick's line in the order the image prints them
KICK_FIELDS = (
    ("f", NUM), ("n", NUM), ("id", NUM), ("to", HEX + r"/\d+x\d+"), ("targets", NUM),
    ("draws", NUM), ("clears", NUM), ("verts", NUM), ("slot", NUM), ("cmd", HEX + r"\+\d+"),
    ("arena", HEX + r"\+\d+"), ("ring", NUM), ("vs", HEX + r"/\d+"), ("fs", HEX + r"/\d+"))
# after fs, from an image that logs the address sets
SET_FIELD = ("ad", NUM)
LIST = r"\d+(?::" + HEX + "(?:," + HEX + ")*)?"
# an address set's line after "NAME: ", and the heads of its columns
SET_LINE = re.compile(r"ad=(?P<ad>\d+) vb=(?P<vb>%s) ib=(?P<ib>%s) vt=(?P<vt>%s) ft=(?P<ft>%s) zs=(?P<zs>%s)"
                      % (LIST, HEX, LIST, LIST, HEX), re.A)
SET_COLUMNS = (("vb", "vertex streams"), ("ib", "index"), ("vt", "vertex textures"),
               ("ft", "fragment textures"), ("zs", "depth"))
# absent from a kick with no retire record; "shared" follows them when set
RETIRE_FIELDS = (
    ("sub", NUM), ("ret", NUM), ("busy", r"[01?]"), ("cyc", NUM), ("idle", NUM), ("rd", NUM),
    ("wr", NUM), ("mc", NUM), ("sh", NUM), ("tx", NUM), ("ra", NUM))
# after ra in a scene whose first line says "ungate"
BURST_FIELDS = (("rb", NUM), ("rl", NUM))
VALUES = ("busy", "rd", "wr", "mc", "sh", "tx", "ra")


class Broken(Exception):
    pass


def values(s):
    return VALUES + tuple(k for k, _ in BURST_FIELDS if s["ungate"])


def fields(text, ungated):
    """The fields of a kick's line after "NAME: ", as a dict."""
    record = not text.endswith(NO_RECORD)
    if not record:
        text = text[:-len(NO_RECORD)]
    bursts = BURST_FIELDS if ungated else ()
    want = list(KICK_FIELDS + (RETIRE_FIELDS + bursts if record else ()))
    got = text.split(" ")
    if got[len(KICK_FIELDS):] and got[len(KICK_FIELDS)].startswith("ad="):
        want.insert(len(KICK_FIELDS), SET_FIELD)
    if record and len(got) == len(want) + 1:
        want.append(("shared", NUM))
    known = {k for k, _ in KICK_FIELDS + RETIRE_FIELDS + bursts} | {"ad", "shared"}
    out = {}
    for i, word in enumerate(got):
        key, eq, value = word.partition("=")
        if eq and key not in known:
            raise Broken("unknown field '%s'" % key)
        if i >= len(want) or not eq or key != want[i][0] or not re.fullmatch(want[i][1], value, re.A):
            raise Broken("broken line at '%s'" % word)
        out[key] = value if key in ("to", "cmd", "arena", "vs", "fs", "busy") else int(value)
    if len(got) < len(want):
        raise Broken("broken line: no field '%s'" % want[len(got)][0])
    if not record:
        return out
    if out.get("shared", 2) < 2:
        raise Broken("broken line: shared=%d" % out["shared"])
    out["busy"] = out["cyc"] - out["idle"]
    return out


def address_list(text):
    """A list of an address set's line, with what the image left out."""
    count, _, gpu = text.partition(":")
    left_out = int(count) - len(gpu.split(",") if gpu else [])
    if left_out < 0 or (left_out and not gpu):
        raise Broken("broken line at '%s'" % text)
    return text + ("+%d" % left_out if left_out else "")


def address_set(s, text):
    """Take an address set's line (after "NAME: ") into scene s."""
    m = SET_LINE.fullmatch(text)
    if not m:
        raise Broken("broken line: not a whole address set")
    ad = int(m["ad"])
    if s["sets"] and ad <= max(s["sets"]):
        raise Broken("broken line: ad=%d does not follow ad=%d" % (ad, max(s["sets"])))
    s["sets"][ad] = tuple(address_list(m[k]) if k in ("vb", "vt", "ft") else m[k]
                          for k, _ in SET_COLUMNS)


def parse(text, source, scenes):
    """Append the scenes of one console text; returns its nameless scenes."""
    cur = None
    nameless = 0
    for number, line in enumerate(text.split("\n"), 1):
        line = line.strip()
        if TAG not in line:
            continue
        try:
            if not line.startswith(TAG + " "):
                raise Broken("broken line: text before '%s'" % TAG)
            rest = line[len(TAG) + 1:]
            if rest == NO_NAME:
                nameless += 1
                cur = None
                continue
            m = NO_LINE.fullmatch(rest)
            if m:
                if cur is None:
                    raise Broken("a kick's line with no log's first line before it")
                cur["unprinted"] += 1
                check_count(cur)
                continue
            m = HEAD.fullmatch(rest)
            if m:
                cur = {k: m[k] for k in ("name", "set", "mc", "sh", "tx", "ra", "ungate")}
                cur["unit"] = "%s B a count" % m["unit"] if m["unit"] else OLD_UNIT
                cur.update({k: int(m[k]) for k in ("kicks", "stored", "lost", "retired", "rlost")})
                if cur["kicks"] != cur["stored"] + cur["lost"] or cur["rlost"] > cur["retired"]:
                    raise Broken("broken line: the counts do not add up")
                cur.update(source=source, kicks_total=cur["kicks"], kicks=[], unprinted=0, sets={})
                scenes.append(cur)
                continue
            at = line.rfind(": f=")
            is_set = at < 0 and ": ad=" in line
            if is_set:
                at = line.rfind(": ad=")
            if at < 0:
                raise Broken("broken line: neither a log's first line nor a kick's")
            name = line[len(TAG) + 1:at]
            if cur is None or cur["name"] != name:
                raise Broken("a kick's line with no log's first line of '%s' before it" % name)
            if is_set:
                address_set(cur, line[at + 2:])
                continue
            kick = fields(line[at + 2:], cur["ungate"])
            last = cur["kicks"][-1] if cur["kicks"] else None
            if last and ("ad" in kick) != ("ad" in last):
                raise Broken("broken line: only some of the scene's kicks name an address set")
            if last and (kick["f"], kick["n"]) <= (last["f"], last["n"]):
                raise Broken("broken line: f=%d n=%d does not follow f=%d n=%d"
                             % (kick["f"], kick["n"], last["f"], last["n"]))
            if last:
                step = kick["id"] - last["id"]
                same = kick["f"] == last["f"]
                if (step != kick["n"] - last["n"]) if same else (step <= kick["n"]):
                    raise Broken("broken line: id=%d n=%d does not follow id=%d n=%d"
                                 % (kick["id"], kick["n"], last["id"], last["n"]))
            cur["kicks"].append(kick)
            first = cur["kicks"][0]
            if first["n"] + kick["id"] - first["id"] >= cur["stored"]:
                raise Broken("broken line: id=%d is past the %d kicks the first line says are "
                             "stored" % (kick["id"], cur["stored"]))
            check_count(cur)
        except Broken as e:
            raise Broken("%s: line %d: %s" % (source, number, e)) from None
    return nameless


def check_count(s):
    if len(s["kicks"]) + s["unprinted"] > s["stored"]:
        raise Broken("more kick lines than the %d the first line says are stored" % s["stored"])


def holed_frames(s):
    """The frames of the console's lines that may not have all their lines."""
    kicks = s["kicks"]
    if not kicks:
        return set()
    first = kicks[0]
    holed = {first["f"]} if first["n"] else set()
    located = first["n"]  # missing lines known to be before a line that is here
    for a, b in zip(kicks, kicks[1:]):
        gone = b["id"] - a["id"] - 1
        located += gone
        if a["f"] == b["f"]:
            if gone:
                holed.add(a["f"])
            continue
        # b's n says how many of them began b's frame; any more may be a's end
        if b["n"]:
            holed.add(b["f"])
        if gone > b["n"]:
            holed.add(a["f"])
    # the store is full, or a stored line is missing at a place nothing shows:
    # the last frame here cannot be told whole
    if s["lost"] or s["stored"] - len(kicks) > located:
        holed.add(kicks[-1]["f"])
    return holed


def partner_lost(s, groups):
    """The frames whose shared reading may cover a kick whose line is missing."""
    ids = {k["id"] for k in s["kicks"]}
    out = set()
    if len(s["kicks"]) == s["stored"]:
        return out
    for g in groups:
        if len(g) == g[0]["shared"]:
            continue
        # the kicks of one interrupt follow each other: a missing one is a
        # neighbour of the lines that are here, or between them
        low, high = g[0]["id"], g[-1]["id"]
        if any(i not in ids for i in range(low - 1, high + 2)):
            out.update(k["f"] for k in g)
    return out


def readings(s):
    """The shared readings of a scene: each once, with the kicks that repeat it."""
    groups = {}
    for k in s["kicks"]:
        if "shared" in k:
            key = tuple(k[x] for x in ("ret", "shared", "cyc", "idle") + values(s)[1:])
            groups.setdefault(key, []).append(k)
    for g in groups.values():
        if len(g) > g[0]["shared"]:
            raise Broken("%s: %s: %d lines repeat one reading marked shared=%d"
                         % (s["source"], s["name"], len(g), g[0]["shared"]))
    return list(groups.values())


def counts(s):
    records = sum(1 for k in s["kicks"] if "cyc" in k)
    stored = s["retired"] - s["rlost"]
    if records > stored:
        raise Broken("%s: %s: %d kick lines have a retire record, the first line says %d are stored"
                     % (s["source"], s["name"], records, stored))
    return {"kicks left out": s["lost"], "retirements left out": s["rlost"],
            "kicks with no retire record": len(s["kicks"]) - records,
            # the set-up's kicks, and those of lines that are not here
            "retire records with no kick line": stored - records,
            "lines marked shared": sum(1 for k in s["kicks"] if "shared" in k),
            "kick lines not printed": s["unprinted"],
            "stored kicks with no line": s["stored"] - len(s["kicks"]) - s["unprinted"]}


def number(x):
    return "%d" % x if x == int(x) else "%.1f" % x


def table(rows):
    width = [max(len(r[i]) for r in rows) for i in range(len(rows[0]))]
    return ["  ".join(c.rjust(w) for c, w in zip(r, width)).rstrip() for r in rows]


def spread(got):
    if not got:
        return "-"
    return "/".join(map(number, (statistics.median(got), min(got), max(got))))


def kick_table(s):
    kicks = [k for k in s["kicks"] if k["f"] != 0]
    if not kicks:
        return ["no kick after the first frame"]
    rows = [["n", "frames", "own", "shared", "no record"]
            + ["busy", "rd", "wr"] + ["%s:%s" % (x, s[x]) for x in ("mc", "sh", "tx", "ra")]
            + list(values(s)[len(VALUES):])]
    for n in sorted({k["n"] for k in kicks}):
        at = [k for k in kicks if k["n"] == n]
        own = [k for k in at if "cyc" in k and "shared" not in k]
        shared = sum(1 for k in at if "shared" in k)
        row = [str(n), str(len(at)), str(len(own)), str(shared),
               str(len(at) - len(own) - shared)]
        for v in values(s):
            row.append(spread([k[v] for k in own]))
        rows.append(row)
    return table(rows)


def address_table(s):
    if not any("ad" in k for k in s["kicks"]):
        return ["no address sets (the image did not log them, or no kick is here)"]
    groups = {}
    for k in s["kicks"]:
        if k["f"] != 0:
            groups.setdefault((k["n"], k["ad"]), []).append(k)
    if not groups:
        return ["no kick after the first frame"]
    rows = [["n", "ad", "frames", "own", "busy", "rd"] + [head for _, head in SET_COLUMNS]]
    for (n, ad), at in sorted(groups.items()):
        own = [k for k in at if "cyc" in k and "shared" not in k]
        rows.append([str(n), str(ad), str(len(at)), str(len(own))]
                    + [spread([k[v] for k in own]) for v in ("busy", "rd")]
                    + list(s["sets"].get(ad, ("?",) * len(SET_COLUMNS))))
    return table(rows)


def frame_table(s, groups):
    frames = {}
    for k in s["kicks"]:
        frames.setdefault(k["f"], {})[k["n"]] = k
    frames.pop(0, None)
    if not frames:
        return []
    holed = holed_frames(s)
    lost = partner_lost(s, groups)
    shared, elsewhere, notes = {}, set(), {}
    for g in groups:
        of = sorted({k["f"] for k in g})
        shared.setdefault(of[-1], []).append(g[0])
        for f in of[:-1]:
            elsewhere.add(f)
            notes.setdefault(f, []).append("shared reading counted in frame %d" % of[-1])
            notes.setdefault(of[-1], []).append("shared reading includes frame %d" % f)
    columns = 1 + max(n for f in frames.values() for n in f)
    head = ["frame"]
    for n in range(columns):
        head += ["busy%d" % n, "rd%d" % n]
    rows = [head + ["shared busy", "shared rd", "total busy", "total rd", "note"]]
    for f, kicks in sorted(frames.items()):
        row = [str(f)]
        own = []
        whole = f not in holed and f not in elsewhere and f not in lost
        for n in range(columns):
            k = kicks.get(n)
            if k is None:
                # below the frame's highest it is a lost line; above, it may be
                mark = "?" if n < max(kicks) or f in holed else "-"
                row += [mark, mark]
            elif "shared" in k:
                row += ["s", "s"]
            elif "cyc" in k:
                own.append(k)
                row += [str(k["busy"]), str(k["rd"])]
            else:
                whole = False
                row += ["?", "?"]
        once = shared.get(f, [])
        note = notes.get(f, [])
        if f in lost:
            note = note + ["a line of a shared reading may be missing"]
        if f in holed:
            note = note + ["lines may be missing"]
        more = "+" if f in holed else ""
        for v in ("busy", "rd"):
            row.append(str(sum(k[v] for k in once)) + more if once else "?" if more else "-")
        for v in ("busy", "rd"):
            row.append(str(sum(k[v] for k in own + once)) if whole else "-")
        rows.append(row + ["; ".join(note)])
    return table(rows)


def render(scenes, nameless, frames, addresses):
    out = []
    total = {}
    for i, s in enumerate(scenes, 1):
        groups = readings(s)
        c = counts(s)
        for k, v in c.items():
            total[k] = total.get(k, 0) + v
        out.append("== scene %d: %s (%s, set %s)" % (i, s["name"], s["source"], s["set"]))
        out.append("rd and wr made at " + s["unit"])
        if s["ungate"]:
            out.append("ungate %s: %s" % (s["ungate"], UNGATED[s["ungate"]]))
        out.append("kicks %d, stored %d, lines %d; first frame (f=0) skipped: %d lines"
                   % (s["kicks_total"], s["stored"], len(s["kicks"]),
                      sum(1 for k in s["kicks"] if k["f"] == 0)))
        out.append("median/min/max over the frames' own readings:")
        out.extend(kick_table(s))
        if frames:
            out.append("")
            out.extend(frame_table(s, groups))
        if addresses:
            out.append("")
            out.append("by address set of the kick's largest draw:")
            out.extend(address_table(s))
        out.extend("%s: %d" % kv for kv in c.items())
        out.append("")
    out.append("== all scenes: %d" % len(scenes))
    out.extend("%s: %d" % kv for kv in total.items())
    out.append("scenes not printed (the name does not fit a line): %d" % nameless)
    return "\n".join(out)


def main(argv):
    frames = addresses = False
    paths = []
    for a in argv:
        if a in ("-h", "--help"):
            print(__doc__)
            return 0
        if a == "--frames":
            frames = True
        elif a == "--addresses":
            addresses = True
        elif a.startswith("-") and a != "-":
            paths = []
            break
        else:
            paths.append(a)
    if not paths:
        sys.stderr.write("usage: gc_kick_table.py [--frames] [--addresses] LOG... | -\n")
        return 2
    scenes = []
    nameless = 0
    try:
        for path in paths:
            if path == "-":
                text = sys.stdin.buffer.read().decode("utf-8", "replace")
            else:
                with open(path, encoding="utf-8", errors="replace") as f:
                    text = f.read()
            nameless += parse(text, path, scenes)
        if not scenes and not nameless:
            sys.stderr.write("gc_kick_table: no '%s' line\n" % TAG)
            return 1
        print(render(scenes, nameless, frames, addresses))
    except (OSError, Broken) as e:
        sys.stderr.write("gc_kick_table: %s\n" % e)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
