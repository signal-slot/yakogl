<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000: the CPU depth resolve works on whole rows

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `6e0c2263`, `0d21ab47`, `c5f10ea9`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

> `src/vivante/ds_cache.rs`, the back end's table of depth/stencil surfaces,
> is deleted (issue #24), with `resolve_depth`, `seed_depth` and its other
> functions: every depth and stencil image is its GL object's own owned
> resource, read and written on the CPU through the texel hooks
> (`gc-tiled-storage.md` section 6). What this note says of `ds_cache` is
> history, and so is the resolve itself with its test
> `tests/gc_depth_resolve.rs`: the GC7000UL samples the owned D24S8 resource in
> place (`src/vivante/owned_desc.rs`).

History: `ds_cache::resolve_depth` (`src/vivante/ds_cache.rs`, deleted since)
turned the D24S8 depth surface of a depth texture into the texture's floats on
the CPU. glmark2 `shadow` and `refract` did it once a frame
(`docs/notes/imx8mp-glmark2-cpu.md`, "Fix items, in order", item 2).

## What was wrong

The surface is row-linear at its row stride (not tiled: the doc comment of
`resolve_depth` has the 2026-09-30 board measurement). The old loop called
`ds_retention::write_depth_texels` with a closure that, for every texel,
compared `x`/`y` with the surface, did `px[o..o + 4].try_into().expect(..)`
(a checked slice) and returned an `Option<f32>`. The conversion itself is one
shift and one divide.

## The change

One loop per row on plain slices: `src.chunks_exact(4)` zipped with the
destination row slice. No closure, no checked index per texel. The columns are
`min(w, stride / 4)` and the rows `min(h, rows)`: a texel past the surface is
left as it was, as before. The clear-value path (`fill`) is unchanged.

## Bit-exact

`tests/gc_depth_resolve.rs` fills a surface made by the real
`ds_cache::select` with a fixed xorshift pattern (plus the extremes
`0x000000ff`, `0xffffff00`, `0x80000000`) and checks every float's bits
against `((word >> 8) as f64 / 16_777_215.0) as f32`. It covers six
(w, h, pitch) cases, among them a pitch with padding, a request larger than
the surface and 1 x 1. Written and run against the old loop first (passes),
then against the new one (passes): the output is bit-identical. The 90 x 70
surface in the test is 128 words wide and 128 rows tall.

## Host numbers

Micro-benchmark: `time_one_1024_square_resolve` in the same file, one
1024 x 1024 resolve, 40 runs, release build, x86-64 host, nothing else running:

| | best | mean |
|---|---|---|
| per-texel closure (before) | 1.100 ms | 1.25 - 1.33 ms |
| per row, chunks_exact (after) | 0.556 ms | 0.655 ms |

About 2x. What is left is the f64 divide per texel (`unorm24_depth`, in
`src/core/ds_retention.rs`, which this change does not touch; a reciprocal
multiply was not tried, it is not bit-exact by construction and would need an
exhaustive check over the 2^24 values).

The 2.1 ms a frame per scene that the note above measured is the host harness
number for the old loop on a different machine and build; the 1.1 ms is
this micro-benchmark's own.

**`tools/hostharness/glmark2` (`GM2_PROFILE=1`, vivante) for shadow and
refract.** "Before" is `6e0c2263`, the parent of the change, "after" is
`0d21ab47`, the change itself; each is a separate checkout, built and run on
the same x86-64 host, one run each, 20 frames per entry of which 19 are
counted (`GM2_FRAMES=20`). Per checkout, with `$GLMARK2_SRC` glmark2 at the
commit `tools/hostharness/glmark2/README.md` names:

```sh
GM2_PROFILE=1 GM2_WRITE=0 GM2_FRAMES=20 GM2_ENTRIES='^(shadow|refract)$' \
  tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/gm-<tag> vivante
```

`profile-vivante.md` has no row of its own for `resolve_depth`: it runs inside
the `glDrawArrays` that samples the depth texture, so that row is the figure
for the resolve (with the draws of the frame: 3 calls a frame in shadow, 2 in
refract). The total is the "in GL and EGL calls" figure of the scene. All in
wall ms a frame:

| scene | before `6e0c2263`: `glDrawArrays` / total GL | after `0d21ab47`: `glDrawArrays` / total GL |
|---|---|---|
| shadow | 6.805 / 6.838 | 3.088 / 3.121 |
| refract | 4.851 / 38.826 | 2.382 / 28.901 |

`glDrawArrays` (resolve included) is 3.7 ms a frame less in shadow and 2.5 ms
less in refract. Refract's total GL time is dominated by `glGenerateMipmap`
(the CPU box filter of its chain, which this change does not touch and which
moves between runs: 33.9 ms before, 26.5 ms after), so its 9.9 ms drop in
total is not all this change. One run each: a reading, not a measurement series. Whether the board
frame changes is read from a board slice under `tools/cts/log/`, not from
this note; a change this small is below what the integer FPS of the SNVS
record can show.

## The real fix (not done)

No CPU read at all: sample the D24S8 surface with the texture unit.
`src/gl/texture.rs` (around line 680) says reading a depth surface through the
TPU was "not tried on either board". It needs a board check first that the
GC7000's texture unit reads the depth surface (format, tiling, the stencil
byte) before any code relies on it. Until then the CPU resolve stays, and this
change only makes it cheaper.

## 2026-11-07: unorm24_depth without the f64 divide

`ds_retention::unorm24_depth` is the f64 multiply by the reciprocal
`1.0 / 16_777_215.0`, rounded to f32 (the first row of
`docs/notes/gc-unorm24.md`'s table). It is bit-identical to
`((word & 0xff_ffff) as f64 / 16_777_215.0) as f32` for all 2^24 inputs:
`tests/gc_unorm24_exhaustive.rs` compares them one by one (about a second at
the test profile's opt-level 3, so it runs in every `cargo test` row, not
`#[ignore]`d) and asserts that the crate's function is the reference.

`time_one_1024_square_resolve` (release build, x86-64 host, 40 runs, two runs
each, best of the 40):

| `unorm24_depth` | best | mean |
|---|---|---|
| f64 divide (before) | 0.201 - 0.202 ms | 0.305 - 0.320 ms |
| f64 reciprocal multiply (after) | 0.206 - 0.215 ms | 0.330 - 0.336 ms |

The host shows no gain (its pipelined, vectorised `divpd` is as fast as the
multiply; the difference is noise), as `gc-unorm24.md` predicted. The saving
is for the Cortex-A53, whose f64 divide is many cycles and not pipelined; it
is not measured here (no board run in this item). These 0.2 ms differ from the
0.556 ms of the table above because that table is from an earlier build and
machine.
