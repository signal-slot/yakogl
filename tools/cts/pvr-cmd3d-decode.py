#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Name the words of the AM62P render stall dump's 3D (and geometry) command.

driver/rust/src/gpu/pvr/render.rs prints the last fragment command as 80 raw
dwords when a render stops (`dump_last_frag_cmd`), eight to a line:

    render.rs:1834  " c3d[{:2}]: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}"

(preceded by "render: last FRAG cmd3d (seq N), fence F:"), and in verbose
mode at kick time (render.rs:1445) as

    render.rs:1445  "render: cmd3d[{:2}]: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}"

The same shape with a `cgeom[` prefix is accepted for a geometry command (the
tree prints none today). Read a serial log (file or stdin); each record (the
lines from index 0 on) is printed one word per line: dword number, value and
field name.

Where the names come from. The vendored DDK headers define only the shared
block of the command (CMDTA3D_SHARED, CMD_COMMON) and the size/offset checks
of RGXFWIF_CMD3D (rgx_fwif_alignchecks.h:88-90); the 3D register block and
its flag word belong to a DDK user-mode struct they do not define. Those
offsets are the ones the driver writes (render.rs, cited per field, taken from
the DDK capture: driver/docs/gpu-recipes/coeff_base_analysis.md section 1).
A dword no source places prints as `(unplaced)`; a flag bit no source names
prints as `unnamed 0x...`.

Command kind (3D, or 3D_PR: the partial render's fragment command, render.rs
`dk_pr`, built from PvrRenderKick.frag_pr). Only the log says it: the header
line "render: pr: 3D: <n> words" or "render: pr: 3D_PR: <n> words" before a
record's "render: pr: c3d[..]" lines. The scratch flag (dword 76 bit 19,
0x80000) does not: render.rs sets it on both commands of a kick with a filled
frag_pr. A flagged record with no such header prints "command kind unknown".
A 3D_PR's partial-render words are named in addition (PR_WORDS below:
event_pixel_pds_data = the PR EOT data address, the PR PBE words, the Z/S
words).

Background triples (pds_bgnd, the clear; pds_pr_bgnd, the load of the SPM
scratch; three lo/hi pairs each). Where a flagged record carries them depends
on the placement (render.rs `pr_bgnd_dw`, the table BGND below), taken from
--placement or, without it, from the latest "render: frag_pr filled
(placement N)" line before the record. With neither, the triples are named by
their dword ranges (64..69, 70..75) and the placement is printed as unknown.
A record without the scratch flag had no frag_pr filled, so no placement
moved anything: pds_bgnd is at 70..75. No DDK header and no ddk_abi_pins.h
PIN places pds_pr_bgnd or the flag bit (RGXFWIF_CMD3D is a DDK user-mode
struct), so pds_pr_bgnd and a moved pds_bgnd print "(unpinned)".

    pvr-cmd3d-decode.py [--placement 0|A|B|C|D] [LOG]
"""
import argparse
import re
import sys

PBE_STRIDE_DW = 4  # render.rs:57
MAX_RT = 4  # render.rs:61

# (dword, name, citation). CMDTA3D_SHARED is 16 bytes (ddk_abi_pins.h:236):
# sCmn (CMD_COMMON, one dword ui32FrameNum, rgx_fwif_shared.h:151-155) at 0
# (:169), sHWRTData at 4 (ddk_abi_pins.h:237; fwif.rs:351; shared.h:170),
# asPRBuffer at 8, two slots (ddk_abi_pins.h:238,242; shared.h:174-175;
# ZSBUFFER 0, MSAABUFFER 1: ddk_abi_pins.h:239-241, shared.h:123-125).
SHARED = [
    (0, "sCmn.ui32FrameNum", "rgx_fwif_shared.h:155"),
    (1, "sHWRTData", "ddk_abi_pins.h:237; fwif.rs:351"),
    (2, "asPRBuffer[ZSBUFFER]", "ddk_abi_pins.h:238-239"),
    (3, "asPRBuffer[MSAABUFFER]", "ddk_abi_pins.h:240,242"),
]

# RGXFWIF_CMD3D after the shared block, as render.rs writes it.
CMD3D = SHARED + [
    (4, "usc_pixel_output_ctrl", "render.rs:1407"),
    (5, "usc_clear_register[0]", "render.rs:1408"),
    (6, "usc_clear_register[1]", "render.rs:1408"),
    (7, "usc_clear_register[2]", "render.rs:1408"),
    (8, "usc_clear_register[3]", "render.rs:1408"),
    (9, "isp_bgobjdepth", "render.rs:1409"),
    (10, "isp_bgobjvals", "render.rs:1410"),
    (11, "isp_aa", "render.rs:1411"),
    (12, "isp_ctl", "render.rs:1412"),
    (13, "event_pixel_pds_info", "render.rs:1413"),
    (14, "view_idx", "coeff_base_analysis.md:47"),
    (15, "event_pixel_pds_data", "render.rs:1414"),
    (16, "isp_oclqry_stride", "coeff_base_analysis.md:49"),
    (76, "flags", "render.rs:1437"),
    (77, "(zls stride, RTAs only)", "render.rs:1437"),
    (78, "(sls stride, RTAs only)", "render.rs:1437"),
    (79, "execute_count", "render.rs:1438"),
]
# 64-bit bases at dw18.. (render.rs:1421-1426)
for _i, _n in enumerate(("isp_scissor_base", "isp_dbias_base", "isp_oclqry_base",
                         "isp_zlsctl", "isp_zload_store_base",
                         "isp_stencil_load_store_base")):
    CMD3D += [(18 + 2 * _i, _n + ".lo", "render.rs:%d" % (1421 + _i)),
              (19 + 2 * _i, _n + ".hi", "render.rs:%d" % (1421 + _i))]
# pbe_word[i][0] at 30 + i*PBE_STRIDE_DW, [1] two dwords on (render.rs:1430-1432)
for _i in range(MAX_RT):
    for _k, _h in enumerate(("lo", "hi")):
        CMD3D += [(30 + _i * PBE_STRIDE_DW + _k, "pbe_word[%d][0].%s" % (_i, _h), "render.rs:1431"),
                  (32 + _i * PBE_STRIDE_DW + _k, "pbe_word[%d][1].%s" % (_i, _h), "render.rs:1432")]
# The background triples move with the placement: BGND below, not this table.

# RGXFWIF_CMDTA, as render.rs writes it.
CMDTA = SHARED[:2] + [
    (4, "vdm_ctrl_stream_base.lo", "render.rs:1371"),
    (5, "vdm_ctrl_stream_base.hi", "render.rs:1372"),
    (8, "ppp_ctrl", "render.rs:1373"),
    (9, "te_psg", "render.rs:1374"),
    (12, "flags", "render.rs:1375"),
    (13, "partial-render fence address", "render.rs:1376,1386"),
    (14, "partial-render fence value", "render.rs:1377,1387"),
]

# render.rs FRAG_FLAGS_SPMSCRATCHBUFFER (Linux ROGUE_FRAG_FLAGS_SCRATCHBUFFER,
# bit 19), set on both commands of a kick with a filled frag_pr. Unpinned: no
# vendored header names it.
FLAG_PR = 0x80000

# The 3D_PR's partial-render words: dword -> what the PR uses it for. The
# offsets are the ones render.rs writes into `dk_pr` (render.rs:1532-1539):
# event_pixel_pds_data dk[15] = frag_pr.eot_pds_data (docs/notes/
# pvr-pr-eot.md); the PR PBE words at 30 + i*PBE_STRIDE_DW, two dwords each
# (the CMD3D table above); the Z/S words are that table's isp_zlsctl,
# isp_zload_store_base and isp_stencil_load_store_base at 24..29 (docs/notes/
# pvr-pr-zs.md). None is a DDK-header or PIN offset (user-mode struct): the
# driver's own, capture-derived ones.
PR_WORDS = {15: "PR EOT data address"}
for _i in range(MAX_RT):
    for _k in range(4):
        PR_WORDS[30 + _i * PBE_STRIDE_DW + _k] = "PR PBE"
for _dw in range(24, 30):
    PR_WORDS[_dw] = "PR Z/S"

# render.rs pr_bgnd_dw: placement -> command -> (first dword of the clear,
# first dword of the scratch load), None where the command does not carry it.
# A value outside 0..4 is laid out as 0, as there.
PLACEMENTS = ("0", "A", "B", "C", "D")
BGND = {
    0: {"3D": (70, None), "3D_PR": (70, None)},
    1: {"3D": (70, 64), "3D_PR": (70, 64)},
    2: {"3D": (70, 62), "3D_PR": (70, 62)},
    3: {"3D": (None, 70), "3D_PR": (70, None)},
    4: {"3D": (64, 70), "3D_PR": (64, 70)},
}

# Flag bits. CMD3D.flags: DEPTHBUFFER and STENCILBUFFER from the DDK capture
# (backend.rs:728,732; driver/src/pvr_drv.h:63-64), GETVISRESULTS
# (backend.rs:739), FLAG_PR above. Geometry flags: render.rs:89-90.
FLAGS_3D = [(0x20, "GETVISRESULTS"), (0x80, "DEPTHBUFFER"), (0x100, "STENCILBUFFER"),
            (FLAG_PR, "SPMSCRATCHBUFFER(PR)")]
FLAGS_GEOM = [(0x1, "FIRSTKICK"), (0x2, "LASTKICK")]

LINE = re.compile(r"\b(c3d|cmd3d|cgeom)\[\s*(\d+)\]:((?: [0-9a-fA-F]{8}){8})\s*$")
# render.rs's line when a kick's frag_pr is first filled (once per boot).
FILLED = re.compile(r"render: frag_pr filled \(placement (\d+)\)")
# The header of one command of the completed kick's dump (pr_diag.rs
# fmt_pr_cmd): "<n> words", or "no longer in the client CCB".
PR_HDR = re.compile(r"render: pr: (3D|3D_PR): (\d+ words)?")


def flags_text(v, table):
    names = [n for b, n in table if v & b]
    rest = v & ~sum(b for b, _ in table)
    if rest:
        names.append("unnamed 0x%x" % rest)
    return "+".join(names) if names else "none"


def flagged(rec):
    w = rec["words"]
    return rec["tag"] != "cgeom" and len(w) > 76 and bool(w[76] & FLAG_PR)


def triple(names, dw, what, note):
    for j in range(6):
        names[dw + j] = "%s[%d].%s%s" % (what, j // 2, ("lo", "hi")[j % 2], note)


def bgnd_names(names, rec):
    """Name the background triples of a 3D or 3D_PR record."""
    if not flagged(rec):
        triple(names, 70, "pds_bgnd", "")
        return
    p, cmd = rec["placement"], rec["cmd"]
    if p is None:
        for dw in (64, 70):
            triple(names, dw, "bgnd@dw%d..%d" % (dw, dw + 5), "  (placement unknown)")
        return
    layout = BGND.get(p, BGND[0])
    if cmd is None and layout["3D"] != layout["3D_PR"]:
        triple(names, 70, "bgnd@dw70..75", "  (3D: scratch load; 3D_PR: clear)")
        return
    clear, load = layout[cmd or "3D"]
    if clear is not None:
        triple(names, clear, "pds_bgnd", "  (clear)" if clear == 70 else "  (clear)  (unpinned)")
    if load is not None:
        triple(names, load, "pds_pr_bgnd", "  (scratch load)  (unpinned)")


def decode(rec):
    words = rec["words"]
    geom = rec["tag"] == "cgeom"
    names = {dw: name for dw, name, _ in (CMDTA if geom else CMD3D)}
    if not geom:
        if rec["cmd"] == "3D_PR":
            for dw, what in PR_WORDS.items():
                names[dw] = "%s  (%s)" % (names[dw], what)
        bgnd_names(names, rec)
    out = []
    for i, w in enumerate(words):
        name = names.get(i, "(unplaced)")
        extra = ""
        if name == "flags":
            extra = "  [%s]" % flags_text(w, FLAGS_GEOM if geom else FLAGS_3D)
        elif name.startswith("asPRBuffer"):
            extra = "  [%s]" % ("none" if w == 0 else "set")
        out.append("  dw%-2d %08x  %s%s" % (i, w, name, extra))
    return out


def records(lines, override):
    """The command records of a log: tag (the word lines' kind), words, cmd
    ("3D", "3D_PR" or None) and placement (int or None) with its source."""
    recs, logged, header = [], None, None
    for line in lines:
        line = line.rstrip("\r\n")
        m = FILLED.search(line)
        if m:
            logged = int(m.group(1))
            continue
        m = PR_HDR.search(line)
        if m:
            header = m.group(1) if m.group(2) else None
            continue
        m = LINE.search(line)
        if not m:
            continue
        tag, idx = m.group(1), int(m.group(2))
        if idx == 0 or not recs or recs[-1]["tag"] != tag or len(recs[-1]["words"]) != idx:
            cmd = None
            if idx == 0 and "render: pr: c3d[" in line:
                cmd, header = header, None
            recs.append({"tag": tag, "words": [], "cmd": cmd,
                         "placement": logged if override is None else override,
                         "source": "from the log" if override is None else "from --placement"})
        recs[-1]["words"].extend(int(x, 16) for x in m.group(3).split())
    return recs


def title(rec):
    t = "%s, %d words" % (rec["tag"], len(rec["words"]))
    if rec["tag"] == "cgeom":
        return t
    if rec["cmd"]:
        t += ", " + rec["cmd"]
    elif flagged(rec):
        t += ", command kind unknown (3D or 3D_PR)"
    if not flagged(rec):
        return t
    p = rec["placement"]
    if p is None:
        return t + ", placement unknown"
    name = PLACEMENTS[p] if p < len(PLACEMENTS) else "?"
    return t + ", placement %s (%d, %s)" % (name, p, rec["source"])


def placement(s):
    u = s.upper()
    if u in PLACEMENTS:
        return PLACEMENTS.index(u)
    if s in ("1", "2", "3", "4"):
        return int(s)
    raise argparse.ArgumentTypeError("placement %r is not 0..4 or A..D" % s)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("log", nargs="?", help="serial log (default stdin)")
    ap.add_argument("--placement", type=placement, default=None,
                    help="background placement, 0..4 or A..D; overrides the log's line")
    a = ap.parse_args()
    f = open(a.log, errors="replace") if a.log else sys.stdin
    recs = records(f, a.placement)
    if not recs:
        print("pvr-cmd3d-decode: no c3d/cmd3d/cgeom word lines found", file=sys.stderr)
        return 1
    for n, rec in enumerate(recs, 1):
        print("record %d: %s" % (n, title(rec)))
        print("\n".join(decode(rec)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
