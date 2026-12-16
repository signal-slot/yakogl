#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The kicks of one glmark2 host run with GM2_KICKS=1 on the PowerVR, any scene.

Reads the `gm2: draw <n> fb <fb> kick <k> submitted <s>` lines shim.c logs
after every draw (tools/hostharness/glmark2/README.md, GM2_KICKS), the
`gm2: scene-end ... frames=<f> draws=<d>` line and the `pvr_backend:` lines
of the same log. am62p-terrain/kicks.py is the terrain-only reader: it ends
a frame at every draw into fb 0, which splits a scene that draws into the
window more than once (shadow: the ground, then the horse).

Frames. A frame ends at its last draw into fb 0 (the window), that is at a
draw into fb 0 whose next draw goes to another framebuffer, or at the last
draw. A scene that draws into the window only has no such boundary; its
draws are then cut into frames of draws/frames (scene-end) counted back from
the last draw, the leftover first draws being setup's.

Kicks. A kick is numbered by the backend (`kick` is the one holding the
draw). Frame i's kicks are those after the kick of frame i-1's last draw up
to and including the kick of frame i's last draw (which the swap submits):
so a kick submitted between the swap and the next frame's first draw (a
clear-only kick, say) counts in the frame it precedes. A kick that holds no
logged draw is a glGenerateMipmap level or a clear-only kick; the table
says between which draws it was made, and the `pvr_backend:` lines of the
log name the mip chains.

Output: one line a frame (draws, kicks, and per draw its fb and the kicks
made since the draw before, as am62p-terrain/kicks.py prints), the kick
table of one steady frame (the middle one), and the means over every frame
but the first (setup) and the last (teardown may cut it).

usage: kicks.py <log>
"""
import re
import sys

DRAW = re.compile(r"^gm2: draw (\d+) fb (-?\d+) kick (\d+) submitted (\d+)$")
END = re.compile(r"^gm2: scene-end .* frames=(\d+) draws=(\d+)")
BACKEND = re.compile(r"^pvr_backend: (.*)$")


def read(path):
    draws, frames_draws, backend = [], None, []
    with open(path, encoding="utf-8", errors="replace") as f:
        for raw in f:
            # glmark2's own output can run into a line without a newline
            # ("[shadow] <default>:gm2: draw ..."): read from the marker
            line = raw.strip()
            for marker in ("gm2: draw ", "gm2: scene-end ", "pvr_backend: "):
                at = line.find(marker)
                if at > 0:
                    line = line[at:]
                    break
            m = DRAW.match(line)
            if m:
                draws.append(tuple(int(x) for x in m.groups()))
                continue
            m = END.match(line)
            if m:
                frames_draws = (int(m.group(1)), int(m.group(2)))
                continue
            m = BACKEND.match(line)
            if m and m.group(1) not in backend:
                backend.append(m.group(1))
    return draws, frames_draws, backend


def cut(draws, frames_draws):
    """The frames (lists of draws) and the rule that cut them."""
    ends = [i for i, d in enumerate(draws) if d[1] == 0 and (i + 1 == len(draws) or draws[i + 1][1] != 0)]
    if any(d[1] != 0 for d in draws) and ends:
        frames, start = [], 0
        for e in ends:
            frames.append(draws[start:e + 1])
            start = e + 1
        if start < len(draws):
            frames.append(draws[start:])
        return frames, "a frame ends at its last draw into fb 0"
    if frames_draws and frames_draws[0] > 0 and len(draws) >= frames_draws[0]:
        per = len(draws) // frames_draws[0]
        lead = len(draws) - per * frames_draws[0]
        frames = ([draws[:lead]] if lead else []) + [draws[lead + i * per:lead + (i + 1) * per] for i in range(frames_draws[0])]
        return frames, f"window-only scene: {per} draws a frame (scene-end frames={frames_draws[0]}), {lead} setup draws"
    return [draws], "one frame: no fb 0 boundary and no scene-end line"


def main(path):
    draws, frames_draws, backend = read(path)
    if not draws:
        sys.exit(f"kicks.py: no 'gm2: draw' lines in {path} (GM2_KICKS=1, PowerVR)")
    frames, rule = cut(draws, frames_draws)
    print(f"{len(draws)} draws, {len(frames)} frames ({rule})")
    rows = []
    prev_kick = 0
    for i, fr in enumerate(frames):
        last_kick = fr[-1][2]
        kicks = last_kick - prev_kick
        seq, last_sub = [], prev_kick
        for _, fb, _, s in fr:
            seq.append(f"fb{fb}+{s - last_sub}")
            last_sub = s
        rows.append((i, len(fr), kicks, " ".join(seq), prev_kick, fr))
        prev_kick = last_kick
    for i, nd, kicks, seq, _, _ in rows:
        print(f"frame {i}: {nd} draws, {kicks} kicks; per draw (its fb, kicks submitted since the draw before): {seq}")
    body = rows[1:-1] if len(rows) > 2 else rows
    k = sum(r[2] for r in body) / len(body)
    d = sum(r[1] for r in body) / len(body)
    span = f"frames {body[0][0]}..{body[-1][0]}"
    print(f"{span}: {d:.2f} draws and {k:.2f} kicks a frame")
    # the kick table of the middle steady frame
    i, _, kicks, _, first, fr = body[len(body) // 2]
    print(f"kick table, frame {i} ({kicks} kicks; kick numbers relative to the frame):")
    print("  kick  holds")
    held = {}
    for n, fb, kk, _ in fr:
        held.setdefault(kk, []).append((n, fb))
    for kk in range(first + 1, first + kicks + 1):
        if kk in held:
            ds = held[kk]
            fbs = sorted({fb for _, fb in ds})
            what = f"{len(ds)} draw(s) into fb {','.join(map(str, fbs))} (draws {ds[0][0]}..{ds[-1][0]})"
            if kk == fr[-1][2]:
                what += ", submitted by the swap"
        else:
            before = [(n, fb) for n, fb, k2, _ in fr if k2 < kk]
            after = [(n, fb) for n, fb, k2, _ in fr if k2 > kk]
            b = f"draw {before[-1][0]} (fb {before[-1][1]})" if before else "the previous frame's swap"
            a = f"draw {after[0][0]} (fb {after[0][1]})" if after else "the swap"
            what = f"no draw: made between {b} and {a} (a mip level or a clear-only kick)"
        print(f"  {kk - first:4d}  {what}")
    if backend:
        print("pvr_backend lines of the run (each once):")
        for b in backend:
            print(f"  {b}")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(sys.argv[1])
