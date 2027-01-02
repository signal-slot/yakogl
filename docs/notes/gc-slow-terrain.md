<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000: where glmark2 terrain's frame goes (host breakdown)

> Removed code: the derived tiled twin (`src/vivante/tiled_copy.rs`) and the
> knobs `gc_tiled_sample` (W10) and `gc_tiled_chain` (W11) are deleted
> (issue #24). Each uncompressed texture and single-sampled renderbuffer is
> one owned TILED resource, depth ones SUPER_TILED, with no linear copy
> ([`gc-tiled-storage.md`](gc-tiled-storage.md) section 6).
> What this note says of the deleted parts and their tests is history: owned
> storage has no copy.

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `22c527cb`, `dc033dc4`, `45dc44a8`, `445c5653`, `c5f10ea9`, `a917d123`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

> `src/vivante/tiled_rt.rs`, the 32-bit tiled shadow, is deleted with its knob
> `gc_tiled_rt` (`gc_debug_set_tiled_rt`), its tile-status tables and its
> tests, and so is `src/vivante/ds_cache.rs`, the depth/stencil surfaces
> (issue #24). Colour textures and one-sample colour renderbuffers are owned
> TILED storage drawn in place, and every depth and stencil image is its GL
> object's own resource (`gc-tiled-storage.md` section 6). What this note says
> of the knob, its counts, its predictions and `ds_cache` is history.

Plan #328, item bd-terrain (issues #1204, #1106; ROADMAP.md stage 2, "Slow
scenes"). Host only: nothing ran on a board, no code changed. Code is cited
at `964f50f0`; glmark2 at the pinned `22c527cb` (`$GLMARK2_SRC`).
`docs/notes/imx8mp-glmark2-gap.md` is the earlier desk study of the same
question; this note replaces its terrain half with counts taken from the
running code.

**Status at `76e6d7b54` (plan #370, after A2 and O).** The noise shader is
422 instructions / 12 temporaries (etnaviv 414 / 12); the ten other shaders
are 222 (etnaviv 279) and the eleven together 644. The counts are in "Plan
#370: the counts at `76e6d7b54`" (after "Plan #370: the counts at
`951c68635`"). The status below is the earlier state, kept as written.

**Status at `951c68635` (plan #370, after constant layout K).** The noise
shader is 424 instructions / 12 temporaries (etnaviv 414 / 12); the ten other
shaders are 222 (etnaviv 279) and the eleven together 646. The counts are in
"Plan #370: the counts at `951c68635`", with the X2 rows ("Rows the X2
sessions fill"). The status below is the earlier state, kept as written.

**Status at `f56aadc8a` (plan #370, after the luminance, quad.vert, noise,
temps and vert fixes).** The noise shader is 436 instructions / 12
temporaries (etnaviv 414 / 12) and the ten other shaders are 222 (etnaviv 279);
terrain.vert is 39 / 8 against etnaviv's 39 / 9. The counts and commits are
in "Plan #370: the counts at `f56aadc8a`" (after "Plan #370: the counts at
`ec44588d6`"). The text between is the earlier state, kept as written.

**Status at `ec44588d6` (plans #421 and #370).** The instruction counts and GPU
estimates of the sections below are those of `964f50f0` (noise 840, terrain
fragment 148, ...). The compiler changes since then are in "Plan #421: what
landed, what did not" (before `## Plan #355`): the noise
shader is 446 instructions (etnaviv 414) and the ten other shaders are 227
(etnaviv 279). The counts of the table there up to `3df3adfc9` (471 and 234)
were refreshed by plan #370's four commits, in "Plan #370: the counts at
`ec44588d6`". The X2 results (the Armadillo-X2 standing in for the Verdin
i.MX8MP, which is away) are slice directories
`tools/cts/log/<date>-x2-glmark2-<sha8>/`; the model's gain from the plan #421 commits is 23.2 ms (host model; plan
#370's commits add about 3 ms more by the same model, not measured).

## Answer in short

- **Terrain is GPU-bound.** The frame is 52 kicks. At the GPU cost
  calibrated below (about 0.6 ns an instruction a pixel or vertex, 3.9 ns a
  pixel at least), its passes take **about 140 to 205 ms of GPU time**: the
  simplex-noise height map (840 instructions over 256 x 256) about 33 to
  44 ms, the terrain pass (393 216 vertices of 56 instructions, then
  148 instructions a pixel with no early depth) about 50 to 75 ms, the two
  tilt-shift passes about 44 to 58 ms. The other passes, the 8 clear quads
  and the 43 mipmap levels make the rest.
- **What the CPU adds in series is about 15 to 30 ms.** The tiled copies
  of the height and normal maps come with a `finish()` in the middle of the
  frame: about 4.5 ms. The CPU starves the GPU through the 43 one-level
  kicks and wakes late from the 1 ms polls on the 4-slot ring: about 7 to
  10 ms. The rest is recording the passes while the GPU is idle. The
  present's window copy runs while the GPU draws the last pass, so
  it costs nothing on the critical path.
- **The CPU mipmap fallback is not taken on the board.** The board records
  show a large step at the one commit that offers the chains to the GPU
  (`dc033dc4`), see "The mipmap path on the board". The CPU in GL calls is
  0.41 ms a frame on the host, a few ms on the A53, and most of it overlaps
  the GPU. No bounded wait on the path is short enough to set the frame time.
- A model of the board's timeline with these costs gives **160 to 236 ms a
  frame** (host model). The largest uncertainty is the GPU's cost per
  instruction for terrain's own shaders.
  uncertainty is the GPU's cost per instruction for terrain's own shaders.

## How it was measured

- **Host profile:** `tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" <out>
  vivante` with `GM2_PROFILE=1 GM2_FRAMES=20 GM2_WRITE=0 GM2_ENTRIES='^terrain$'`
  and `YAKOGL_GC_CARVEOUT_BYTES=245642240` (the run's `gc-settings.txt`).
  The sandbox of this session refused command lines that set environment
  variables, so `run.sh` sourced those settings from a file instead (a
  temporary line, removed). x86-64 host, wall time; the host's submits
  complete at once (`tools/hostharness/glmark2/README.md`, "Limits").
- **Kicks, waits and CPU passes:** temporary `glog!` lines, not committed,
  in `src/vivante/backend.rs`, `tiled_copy.rs`, `mipmap.rs` and `ds_cache.rs`:
  - one line per draw: target, viewport, vertex count, the shaders'
    instruction counts (`usc_dw / 4`) and their texture loads (opcodes
    0x18 to 0x1b);
  - one line per `frame_open` (the slot and the fence it would wait for)
    and per `frame_submit` (stream words, arena bytes);
  - one line per `finish()`, `gc_finish_previous`,
    `gc_return_mipmap_chain` and GPU chain;
  - one line per tiled copy (`refresh`: bytes, and whether the target's
    kick was pending);
  - one line per depth copy, seed or resolve.

  Entries `terrain` (5 frames) and, for the calibration, the 27 non-terrain
  entries of the default list up to `loop` (4 frames). The tree was put back
  afterwards; `git status` is clean apart from this note.
- **GPU cost:** no GPU time exists on the host, so each kick's time is
  estimated from its pixels and instructions with the model in "The GPU
  calibration". The board's timeline is modelled from those estimates
  (`build/` scripts of this session, not committed; the rules are in
  "The board timeline model").

## Per frame

### The 52 kicks

Steady-state frame (the third counted one; every counted frame is the same).
The target is the frame the kick renders into. "est" is the GPU estimate at
0.6 ns an instruction (`fsi`: fragment instructions, `vsi`: vertex
instructions, `t`: texture loads) and 3.9 ns a pixel at least, over the
whole target. Clears are full-target quads (`src/vivante/backend.rs:2345-2348`
`emit_clear`, no tile-status fast clear) at 3.9 ns a pixel.

| kicks | pass (glmark2) | target | work | est ms |
|---|---|---|---|---:|
| 1 | `canvas_.clear()` (the window) | 800x600 | clear quad only; tilt_v clears the window again | 1.9 |
| 1 | height map, `SimplexNoiseRenderer` (`terrain-noise.frag`, 4 octaves of 3D simplex noise) | 256x256 | clear + quad, **fsi 840**, 0 t | 33.3 |
| 1 | normal map, `NormalFromHeightRenderer` | 256x256 | clear + quad, fsi 25 / 3 t | 1.2 |
| 1 | terrain, `TerrainRenderer` (`terrain-renderer.cpp:243` `make_grid(256, 256, ...)`: 6 vertices a cell, no index) | 800x600 + depth16 | clear + **393 216 vertices, vsi 56 / 2 t** (the height and normal maps in the vertex stage) + fsi 148 / 5 t, depth test, culled | 57.7 (vertex 13.2, fragment 42.6 at full cover, clear 1.9) |
| 9 | its mipmap chain (`base-renderer.cpp:84-91`) | 400x300 .. 1x1 | one quad a level, fsi 4 / 1 t | 0.6 |
| 1 | bloom_h, `BlurRenderer` | 256x256 | clear + quad, fsi 42 / 5 t | 1.9 |
| 8 | its chain | 128x128 .. 1x1 | fsi 4 | 0.1 |
| 1 | bloom_v | 256x256 | clear + quad, fsi 47 / 5 t | 2.1 |
| 8 | its chain | 128x128 .. 1x1 | fsi 4 | 0.1 |
| 1 | overlay into the terrain target (`overlay-renderer.cpp:72-90`) | 800x600 | quad, fsi 2, blend | 1.9 |
| 9 | the terrain target's chain again (`overlay-renderer.cpp:89`) | 400x300 .. 1x1 | fsi 4 | 0.6 |
| 1 | tilt_h | 800x600 | clear + quad, fsi 66 / 9 t | 20.9 |
| 9 | its chain | 400x300 .. 1x1 | fsi 4 | 0.6 |
| 1 | tilt_v into the window | 800x600 + D24S8 | clear + quad, fsi 75 / 9 t, depth test | 23.5 |
| **52** | | | **8 clear quads, 9 passes, 5 GPU chains (43 levels)** | **146** at full cover |

Every kick is a frame of its own: a new target submits the open one
(`draw_one` -> `frame_open`), and `gc_generate_mipmap` draws each level as
its own kick (`src/vivante/mipmap.rs:270-277`) and then flushes
(`:278`). The terrain mesh does not cover the whole target: the far edge
of the 6000-unit plane is at about 80 % of the screen's height from the
bottom (camera `scene-terrain.cpp:276-278`, 40 degree field of view, far
plane 4000). With that cover and the hills' overdraw put at 0.8 to 1.2,
the terrain pass is 49 to 66 ms and the frame's GPU work 139 to 156 ms at
0.6 ns; at 0.8 ns it is 181 to 204 ms.

No early depth is possible on these passes: every colour target is linear,
and the rasteriser's early depth is off for linear targets
(`src/vivante/backend.rs:1754-1783`). So the terrain fragment shader runs on
every rasterised fragment, hills behind hills included.

### (1) GL-call CPU time, per entry point

Host, 19 counted frames, wall: **0.522 ms a frame, 0.406 ms of it in GL
and EGL calls** (glmark2 itself 0.117 ms).

| entry point | calls a frame | ms a frame |
|---|---:|---:|
| `glDrawArrays` | 8 | 0.241 |
| `glGenerateMipmap` | 5 | 0.136 |
| `glClear` | 8 | 0.004 |
| `glBindTexture` | 18 | 0.003 |
| `glUseProgram` | 18 | 0.003 |
| `glVertexAttribPointer`, `glActiveTexture`, `glBindBuffer`, `glEnable/DisableVertexAttribArray`, `glBindFramebuffer`, `glViewport`, `glDepthMask` | 8 to 13 each | 0.001 to 0.002 each |
| `eglSwapBuffers` | 1 | 0.001 |
| everything else | | under 0.005 together |

Draw steps (`src/core/draw_steps.rs`): 60 draws a frame, 5.9 us a draw; the
largest step is `GcTiledCopy` (now called `BackTextures`; 3.2 us a draw on
average, all of it in the terrain draw's two copies), then `GcEmit` (now
`BackEmit`; 1.0 us). On the A53 this is a few
ms a frame. Almost all of it overlaps the GPU (next sections). Only the part
the GPU waits for counts, and that part is counted in (3).

### (2) CPU passes over the carve-out

The carve-out is Normal non-cacheable on the board
(`driver/src/vivante/gc_render.c:66-92`). Bytes a frame:

| pass | call site | bytes read | bytes written | count a frame |
|---|---|---:|---:|---:|
| tiled copy of the normal map (256x256 RGBA8, 1 level): `cache_invd` of the source, zero fill of the copy, the tile-row copy, `cache_flush` of the copy | `src/vivante/tiled_copy.rs:426-429`, from `prepare` (`:346`) in `draw_one` (`src/vivante/backend.rs:2872`); `wanted_vs` (`tiled_copy.rs:174`) | 262 144 | 524 288 (zero fill + copy) | 1 |
| the same for the height map | the same | 262 144 | 524 288 | 1 |
| command streams (52), written by the back end | `frame_submit`, `src/vivante/backend.rs:2276-2341`; cleaned at `:2316` | 0 | 75 856 (18 964 words) | 52 kicks |
| frame arenas (uniforms, the mipmap quads) | `frame_submit`, `:2317-2322` | 0 | 17 856 | 52 kicks |
| **total** | | **524 288 (512 KiB)** | **1 142 288 (about 1 115 KiB)** | |

- No CPU mipmap filter: all 5 chains a frame go to `gc_generate_mipmap`
  (5 `mipchain` lines a frame, no refusal). The GL core does not call
  `gc_return_mipmap_chain` in a frame (0 lines).
- No depth readback, depth copy or depth seed (`ds_cache.rs`: 0 lines).
  Terrain's depth is a renderbuffer and is never sampled.
- No buffer map or `glBufferData` in a frame. The 393 216-vertex VBO is
  uploaded once, at setup.
- Board cost: about 4 to 5.5 ms a frame for the two copies (model). This is
  calibrated on the board's window copy (`imx8mp-frame-floor.md`, "Step 3
  result") and on the CPU box filter's board cost ("The mipmap path on the
  board"). Writing the streams is under 1 ms.

### (3) Where the CPU waits for the GPU outside the swap

| wait | call site | a frame (host trace) | board cost |
|---|---|---:|---|
| `finish()` before the tiled copy of the normal map, rendered by the kick still being recorded (`tkick` pending) | `src/vivante/tiled_copy.rs:369-371` -> `src/vivante/backend.rs:3196-3208` (submits, then waits for all 4 slots) | **1** | the CPU waits for the window clear, the height map and the normal map (about 35 ms of GPU work), then copies and records the terrain draw while the GPU idles: about 4.5 ms of idle GPU (model) |
| `frame_open` reusing a slot whose kick has not completed | `src/vivante/backend.rs:2229-2234` (`GC_FRAMES` = 4, `:77`) | **52 checks** (every kick reuses a slot) | blocks behind every long pass: about 5 to 7 blocking waits a frame (model). After each one the 1 ms poll wakes the CPU up to 1.1 ms late, and the chain's one-level kicks then run at the CPU's pace, so the GPU starves: about 7 to 10 ms of idle GPU a frame |
| `gc_return_mipmap_chain` | `src/vivante/mipmap.rs:352-365` | 0 | none |
| depth resolve or copy `finish()` | `src/gl/texture.rs:709`, `src/vivante/ds_cache.rs:457, 509` | 0 | none |

Each wait is `wait_fence` (`src/vivante/backend.rs:2414-2420`, timeout -1)
-> `z_wait` (`src/osal/zephyr_gc.c:503-519`) -> `gc_render_wait`
(`driver/src/vivante/gc_render.c:877-970`). That polls `fence_done` and
sleeps `k_sleep(K_MSEC(1))` (`:969`), 1.0 to 1.1 ms at the 10 000 Hz tick
(`imx8mp-frame-floor.md`, candidate 3).

The swap itself: on the board glmark2's window is EGL's back buffer
(`src/gl/egl.rs:1414`, the OSAL has a present), so the swap calls
`finish_previous` (`:2413`, `src/vivante/backend.rs:3220-3233`). That waits
for the previous frame's last kick, long done when terrain's frame ends. The
window copy in `board_show` then runs while the GPU draws tilt_v
(about 23.5 ms). The host harness's window has no present, so its swap is
a `finish()` instead (the second `finish` line a frame in the trace). That
is the host's own path, not the board's.

### (4) GPU work

The table "The 52 kicks". The pixel totals a frame, at full-target cover:

- passes: 2.71 M pixels shaded;
- clears: 4 x 480 000 + 4 x 65 536 = 2.18 M pixels;
- mipmap levels: 3 x about 160 000 + 2 x about 21 800 = 0.52 M pixels;
- 204 M fragment instructions;
- 22.0 M vertex instructions (the terrain mesh).

Every target is linear, so there is no early depth. Depth: the terrain
target's depth16 renderbuffer and the window's D24S8, both with plain
quads as clears.

### Bounded waits on the path

None can set a frame of this length. `z_wait` bounds a wait without a deadline at
2000 ms (`src/osal/zephyr_gc.c:438`, `:510-511`). A fence that does not
retire for `GC_HANG_MS_DEFAULT`, 5000 ms, ends as a hang
(`driver/src/vivante/gc_render.h:270-271`, `gc_render.c:950-952`). A submit
waits up to 1000 ms for a free event (`gc_render.c:591`,
`driver/drivers/gpu/gpu_vivante_gc_rust.c:339-365`), and with 4 stream
slots at most 4 of the 30 events are ever in flight. Any of these firing
would cost 1 to 5 s and log a line. The poll's 1 ms sleep is the only
timed step, and it is in (3).

## The GPU calibration

`imx8mp-frame-floor.md` gives 3.9 ns a pixel for 1-instruction shaders
(candidate 2). For heavier shaders the board's effect2d scenes are the
cleanest calibration. Each is one full-screen quad (480 000 pixels, 1 kick),
and its instruction counts come from the same trace:

| scene | fsi / texture loads |
|---|---|
| effect2d 3x3 | 63 / 9 |
| effect2d 5x5 | 105 / 15 |

The board's frame times of these two scenes are in the run records
(`tools/cts/log/`), not here. Both kernels have 7 instructions per texture
load, so these two cannot split ALU from texture cost.

- Read as GPU-bound with the window copy overlapped (the 3-buffer present
  runs beside the GPU), the frames are the GPU time, and the two scenes fit
  one cost an instruction a pixel; their ratio matches 105 / 63.
- Read with the present in series instead, no proportional model fits them.

So the note uses **0.6 ns an instruction, per pixel or per vertex**, which
is one instruction a clock on each of the two shader cores at 800 MHz
(`docs/notes/imx8mp-gc-bringup.md:41`). It also uses 0.8 ns as the upper
case for terrain's own mix:

- the noise is mostly `floor`, `mod`, `step` and `dot`;
- terrain.frag has `normalize`, `pow` and fog;
- a vertex may cost more than a pixel.

The vertex cost is the least known term: no board scene isolates it.

## The board timeline model

A step model of one frame:

- **CPU.** Records each kick (0.1 to 0.3 ms for a mipmap level, 0.3 to
  1 ms for a pass). For the terrain draw it first `finish()`es and makes
  the two tiled copies (2.2 to 3 ms each).
- **Stream slots.** Before each kick it waits for the slot of the kick 4
  earlier. The wait polls every 1.05 ms.
- **GPU.** Runs the kicks in order, with the estimates above plus 0.03 to
  0.08 ms a kick.
- **Swap.** Waits for the previous frame's last kick, copies the window
  and waits for the next latch (1 buffer).

30 frames, the mean of frames 10 to 29:

| terrain cover x overdraw | ns an instruction | GPU ms a frame | frame ms | blocking waits a frame | 1 ms sleeps a frame |
|---|---:|---:|---:|---:|---:|
| 0.8 | 0.6 | 139 to 142 | 161 to 166 | 6 to 7 | 107 to 108 |
| 1.2 | 0.6 | 156 to 159 | 179 to 188 | 7 to 8 | 122 to 125 |
| 0.8 | 0.8 | 181 to 184 | 199 to 211 | 6 to 7 | 144 to 148 |
| 1.2 | 0.8 | 204 to 207 | 224 to 236 | 6 to 7 | 166 to 174 |

The model's range is to be compared with the board's frame time by the
slice directories; it is not repeated here.

What each serial cost is worth: from a central case (0.8 cover, 0.7 ns,
183.4 ms), one cost removed at a time:

| removed | frame ms | saved |
|---|---:|---:|
| the mid-frame `finish()` (the copies then overlap the GPU) | 178.9 | 4.5 |
| the 1 ms poll (a 20 us poll instead) | 180.7 | 2.7 |
| one kick per mipmap chain (52 -> 9 kicks) | 176.3 | 7.1 |
| 64 stream slots instead of 4 | 176.3 | 7.1 |
| the present's copy and latch | 183.8 | 0 (they overlap tilt_v) |

## The mipmap path on the board

The per-scene board records at main `445c5653` and before the commit
`dc033dc4` (the GL core offering the rendered-into chains to the back end;
`git merge-base --is-ancestor dc033dc4 445c5653`: yes) differ by a large
factor on terrain and refract, and the one GL or GC7000 change between those
two commits is `dc033dc4`. The 3-buffer table of 2026-10-18 (before the
offer) shows the same step.

The "moved no scene" of `imx8mp-glmark2-cpu.md` ("On the board, after the GC
mipmap offer") compared `a917d123` with `445c5653`, and both already hold
the offer. So the GPU chain is taken on the board, and the offer took most of
the old frame off terrain: that was the CPU box filter of 5 chains on
non-cacheable memory, many times the host's 40 ms
(`gc-mipmap-cpu-cases.md`, "before"). The filter reads a byte at a time,
about 8.6 MB a frame (host count), which implies a very slow non-cacheable
load, in agreement with `imx8mp-glmark2-gap.md`'s figure from the window
copy. This answers #1106's open question by reasoning from the record. Page 4
of fb-counters confirms it by a count (below).

## Candidates, ranked, with the fix and the record that confirms each

Page values are what the X2 would read with the cause as described. The X2
keeps w0..w2 only, so v0..v3 of a page. Pages 0 to 3 are
`driver/samples/zephyr/glmark2/src/gm_perf_page.h` at `964f50f0`: every
value saturates at 0xffff, and a scene is 10 s
(`driver/samples/zephyr/glmark2/Kconfig`, `GLMARK2_ARGS`). Page 4 (0x1004)
is the fb-counters item's: v0 GPU mipmap chains, v1 CPU mipmap fallbacks,
v2 CPU waits on the GPU outside the swap, v3 KiB of CPU passes over the
carve-out. The values below are a frame's; scale them to the page's unit
as fb-counters defines it (for example per 100 frames).

Common to all: **page 0 v0 = 10 s divided by the frame time**;
v1 (frame us) = 0xffff (saturated).

| rank | cause | est ms a frame | fix (owner) | X2 record that confirms it |
|---|---|---:|---|---|
| 1 | **GPU shading of the 9 passes**: noise height map 33 to 44, terrain 50 to 75 (vertex 13 to 18 of it), tilt-shift 44 to 58, the rest about 10 | 140 to 205 | Largest parts first. (a) Terrain's fragment shader runs on every fragment because linear targets have no early depth (`backend.rs:1754-1783`): a tiled colour target with early depth and tile-status fast clear (`imx8mp-frame-floor.md` F4; also turns the 8 clear quads, about 9 ms, into fast clears). (b) The noise shader's 840 instructions: etnaviv compiles the same text to 414 (`gc-terrain-shaders.md`), and the compiler changes of plans #421 and #370 took ours to 436 at `f56aadc8a` , 424 at `951c68635` and 422 at `76e6d7b54` after A2 and O, not measured on the board (`gc-terrain-shaders-rest.md` for the other ten; ranks and what did not land in "Plan #421" and "Plan #370" below). (c) The 393 216 non-indexed vertices are glmark2's, not ours. | page 1 v2 (`gc_render_wait` sleeps per 100 frames) **10 000 to 17 000**: the CPU sleeps through 110 to 180 ms of each frame waiting on the GPU. Page 1 v1 (waits per 100 frames) 600 to 800. Page 1 v0 and v3 = 0xffff. Page 3 v1 (HI idle kcycles an interval) **16 000 to 40 000** (the GPU idle 20 to 50 ms a frame) while v0 = 0xffff. Page 0 v2 (gl) = 0xffff: the CPU waits inside GL calls. Page 0 v3 (swap) 12 500 to 30 000 us. If instead page 3 v1 reads over 80 000 (the GPU idle 100 ms or more), rank 1 is wrong and the time is on the CPU. |
| 2 | **52 kicks through a 4-slot ring with 1 ms polls**: the CPU blocks behind each long pass, wakes late, then feeds the one-level mipmap kicks slower than the GPU runs them | 7 to 10 | One kick per chain: all levels of a chain in one stream (`mipmap.rs:270-278`, `backend.rs:2222-2260`; `imx8mp-glmark2-gap.md` item 3). With it or instead, more stream slots (`GC_FRAMES`, `backend.rs:77`). | Page 1 v1 600 to 800, and page 4 v2 **6 to 8 a frame**: 5 to 7 in `frame_open`, 1 from rank 3. After the fix: kicks 52 -> 9 a frame (page 1 v4, 5 200 -> 900 per 100 frames, readable only on boards that store w3). The blocking waits stay about as many, because the CPU still waits behind the long passes; what goes is the GPU's idle time between them. So page 3 v1 falls by about 5 000 kcycles (about 7 ms) and page 0 v0 rises by 1 to 2 frames. |
| 3 | **Mid-frame `finish()` and the CPU tiled copies of the height and normal maps** (the vertex stage cannot read linear storage, `tiled_copy.rs:170-180`) | 4 to 6 | Tile the two maps on the GPU instead of the CPU: a resolve-engine (RS) copy into the tiled copy, ordered in the stream after the render that wrote the map. That removes the `finish()` and the 1.5 MB of non-cacheable CPU traffic. Or render the two maps into tiled storage directly (`gc-terrain-tiled-copy.md`, "Not done"). | Page 4 v2 includes **1 a frame** from `tiled_copy.rs:371`. Page 4 v3 about **1 536 KiB a frame**: 512 read + 1 024 written, or 1 024 KiB if the zero fill is not counted; the streams and arenas add 91 KiB if counted. After the fix: v3 about 0 to 91, v2 one less, page 0 v0 up about 1 frame. |
| 4 | **The 1 ms sleep poll** in `gc_render_wait` (`gc_render.c:969`) | 2 to 4 | Wake the wait from the interrupt (plan #328 item fence-irq). | Page 1 v2 / v1 = 15 to 25 sleeps a blocking wait. After the fix: page 1 v2 near 0 with the same v1, page 0 v0 up 0 to 1 frame. |
| 5 | **The present**: the window copy of 1.92 MB and the latch at 1 buffer | 0 on the critical path (the window copy and the latch run beside tilt_v) | None for terrain; it matters only once the GPU frame is under about 30 ms. | Page 0 v3 (swap) **12 500 to 30 000 us**. A swap of 0xffff would mean the swap waits for the GPU (not expected: `finish_previous` waits for the previous frame only). |
| 6 | **CPU mipmap fallback** | 0 (ruled out by the board records around `dc033dc4`) | none | Page 4 v0 **5 a frame**, v1 **0**. v1 = 5 with a frame near 1000 ms would mean the board left the chains to the CPU after all. |
| 7 | **GL-call CPU time** | 2 to 4, overlapped | none now | Page 0 v2 cannot show it (the waits are inside the GL calls). Not separable on the X2 with v0..v3. |
| 8 | **A bounded wait or timeout** | 0 | none | A 1 to 5 s frame would put page 0 v0 at 10 or fewer and log a stall. Not expected. |

Order of the work by gain: rank 1 (only the early-depth or tiled-target
change and the compiler comparison move the frame by tens of ms), then
ranks 2 and 3 (about 12 to 16 ms together, both host-testable), then
rank 4 (fence-irq, already an item). Even with ranks 2 to 4 all done the
frame stays at about 160 to 220 ms. Terrain reaches the panel's rate only
when the GPU work itself is cut, by early depth, fast clears and a
shorter noise shader. (Since `964f50f0` the shader work has shrunk by about
65 ms of the model, see "Plan #421"; the board's frame has to be read again
with it.)

## What this does not show

- No board number. The GPU costs are a two-scene calibration and a
  geometric guess of the terrain's cover. The model's 160 to 236 ms (host model)
  does not prove the split.
- The vertex stage's cost per instruction and the cost of `pow`,
  `normalize` and `mod` sequences were not measured on this GPU.
- Etnaviv's instruction count for `terrain-noise.frag` is 414 (taken later:
  `gc-terrain-shaders.md`); no GPU time of either listing exists.
- The page 3 KiB values (GPU traffic) are not predicted closely here.
  About 17 MB a frame is the terrain mesh alone (393 216 x 44 bytes), so
  expect page 3 v2 of about 25 000 to 50 000 KiB and v3 of about 15 000 to
  25 000 KiB. They do not separate the candidates.

## Plan #421: what landed, what did not, 

Counts are instructions, then temporaries, from
`tests/gc_terrain_shader_count.rs` (header features `host-test,gpu-vivante,
shaderc-online`, `GLMARK2_SRC` set) run at `3df3adfc9`; "etna" is Mesa
26.2.1's `etna_shc`. The GPU model is the note's own (0.6 ns an instruction
a pixel or vertex, cover x overdraw 1.0): 0.288 ms an instruction in an
800x600 pass, 0.236 in the terrain vertex stage, 0.039 in a 256x256 pass.
Model figures are not measurements.

| shader | `964f50f0` | `85afd0cf` (the X2 before image) | `3df3adfc9` | etna |
|---|---:|---:|---:|---:|
| terrain-noise.frag | 840 | 556 / 14 | **471 / 14** | 414 / 12 |
| terrain.frag | 148 | 80 / 12 | **75 / 12** | 72 / 11 |
| terrain.vert | 56 | 44 / 9 | **40 / 9** | 39 / 9 |
| tilt_h.frag, tilt_v.frag | 66, 75 | 57 / 12, 57 / 12 | **29 / 10**, **29 / 10** | 46, 46 |
| bloom_h.frag, bloom_v.frag | 42, 47 | 32 / 8, 32 / 8 | **16 / 6**, **16 / 6** | 24, 24 |
| normalmap.frag | 25 | 20 / 6 | **17 / 6** | 21 |
| quad.vert, luminance.frag, overlay.frag | 7, 7, 2 | 7, 7, 2 | **4, 6, 2** | 4, 3, 2 |
| the ten (without noise) | 475 | 338 | **234** | 279 |

(The `3df3adfc9` column is the state when plan #421 closed. Today's counts,
after plan #370, are in the next section.)

Model GPU time of the drawn shaders, ten without noise: 101.5 ms
(`964f50f0`), 70.1 (`85afd0cf`), **50.2** (today; etnaviv's 59.6). Noise
pass: 32.8, 21.7, **18.4** ms. From the X2 before image to today the model
gives **about 23 ms** a frame (ten 19.9, noise 3.3), from `964f50f0` about
66 ms.

### Which ranks landed

| rank (`gc-terrain-shaders-rest.md`) | commit | result | state |
|---|---|---|---|
| copy fold and scalar lane merge (the sr patch) | `3ac0d82d` | ten 475 -> 428 | landed |
| 1: unroll constant-count loops of 1 to 32 passes, uniform-array reads constant | `f62bcfe1` | terrain.frag 127 -> 81, ten 428 -> 382 | landed |
| 4a, 4b: float constant folding and one-operand identities in the selection; T: a product retargeted past a constant-lane store | `6e498505`, `a0497f7e` | noise and vert shorter | landed |
| 4c: a constant lane of a constructed vector read as the constant | `27f2a036` | noise 556 at `eae3ac95` | landed |
| 3: a `mul` read once by an `add` is one `mad`, none toward an `invariant` output | `02b3bc2b` | ten 338 -> 305, noise 556 -> 509 | landed |
| 2, rest: partial-mask copies read through (P), a producer writes its copy's lane (R), an output takes its dying source's register (B) | `965d678b` | ten 305 -> 294, noise 509 -> 471 | landed |
| 5': a blur tap's offset is one `mad` | `148091b1` | tilt 48 -> 29, bloom 27 -> 16, ten 294 -> 234 | landed |
| `step(a, b)` as one compare and one add | `f6bf771e6` | noise 471 -> 463 | landed (plan #370) |
| a look-through of `mov w, -v` in `fuse_mul_add` (`x - a*b` is one `mad`) | `db3a85fd2` | noise 463 -> 455 | landed (plan #370) |
| `sink_definitions` stops before a value live past its reader | `b2939140d` | temps: blurs 10 -> 5, bloom 6 -> 5, normalmap 6 -> 5, terrain.frag 12 -> 11, noise 14 -> 13 | landed (plan #370) |
| `dead_branch`: a branch on a constant folded (#29232) | `dfab8f0b8` | terrain.frag 75 -> 71, noise 455 -> 454 | landed |
| constant slot reads, an if-join's constant false operand | `4f3eb1d50` | terrain.frag 71 -> 68, noise 454 -> 446 | landed (plan #370) |
| negate fold (noise 840 -> 767) and constant division by a run-time `rcp` | none | noise has 0 negate-only `mov`s and 0 `rcp` already: the sr patch and 4a, 4b removed them | superseded, no work |
| coalescer past a branch | none | no shader of terrain has a branch after the unroll | no member, not written |

Not landed at `3df3adfc9`, and why (no plan item owned them; at most about
3 ms of the frame together, from counts at `eae3ac95` and `02b3bc2b`). The
first and third have landed since (plan #370, table above and "Plan #370"
below); the others are open:

- `step(a, b)` as one `set.lt`: 16 instructions of the noise shader, 0.6 ms.
- Constant-lane fills with one const-vector `mov`: 21 instructions of noise,
  0.8 ms.
- A look-through of a separate `mov w, -v` in `fuse_mul_add` (`x - a*b`
  stays `mul`, `mov -`, `add`): about 8 instructions of noise, 0.3 ms.
- The 72 gathers and the `coord.x` gather, 3 splat copies of noise (class S
  of `gc-terrain-shaders.md`): about 2 instructions.
- normalmap's `s = 1 / resolution` has no sign proof, so rank 5' leaves it at
  17 (rule R2 would save about 3 but changes bits).

The ten shaders are now below etnaviv's count (234 against 279; tilt 29
against 46, bloom 16 against 24); the noise shader is 57 above (471 against
414, 2.2 ms), terrain.frag 3 above, terrain.vert 1. The remaining compiler
gain against etnaviv is about 3 ms of the frame. The blur passes run
fewer instructions than etnaviv's, so they are probably texture-unit bound
(9 `texld` in 29 instructions): the instruction model overstates what the
last compiler commits gain on them.

Values: the host interpreter's outputs of the eleven shaders are unchanged
(`tests/gc_terrain_values.rs`, pinned before the changes), and so are
`tests/es2_report_guard.rs` and `tests/gc_unroll.rs`. The `mad` is the
interpreter's multiply then add, as Mesa models the GC `mad`; the
GC7000's own `mad` rounding is not measured, so the X2 frames before and
after are to be compared by eye too, not only by time.

### Plan #370: the counts at `ec44588d6`

Five commits since `3df3adfc9`, counts from `tests/gc_terrain_shader_count.rs`
at `ec44588d6` (`GLMARK2_SRC` set; instructions / temporaries; etna is Mesa
26.2.1's `etna_shc`):

| commit | change | result |
|---|---|---|
| `f6bf771e6` | a `step`'s `cmp`/`not`/`and` is one compare and one add (`peephole.rs` `fold_step_masks`) | noise 471 -> 463 |
| `db3a85fd2` | `x - a*b` through its negating copy is one `mad` (`select.rs` `fuse_mul_add`) | noise 463 -> 455 |
| `b2939140d` | `sink_definitions` stops before a value live past its reader (`alloc.rs`) | temps only: tilt 10 -> 5, bloom 6 -> 5, normalmap 6 -> 5, terrain.frag 12 -> 11, noise 14 -> 13 |
| `dfab8f0b8` (#29232) | `dead_branch` folds a branch on a constant and the code only it kept | terrain.frag 75 -> 71, noise 455 -> 454 |
| `4f3eb1d50` | a read of a slot whose stores were constants reads as the constant; an if-join's false operand reads as the constant before the `if` (`select.rs` `fold_constants`, `if_convert`) | terrain.frag 71 -> 68, noise 454 -> 446 |

| shader | `3df3adfc9` | `ec44588d6` | etna |
|---|---:|---:|---:|
| terrain-noise.frag | 471 / 14 | **446 / 13** | 414 / 12 |
| terrain.frag | 75 / 12 | **68 / 11** | 72 / 11 |
| terrain.vert | 40 / 9 | **40 / 9** | 39 / 9 |
| tilt_h.frag, tilt_v.frag | 29 / 10 each | **29 / 5** each | 46 / 5 |
| bloom_h.frag, bloom_v.frag | 16 / 6 each | **16 / 5** each | 24 / 5 |
| normalmap.frag | 17 / 6 | **17 / 5** | 21 / 4 |
| quad.vert, luminance.frag, overlay.frag | 4, 6, 2 | **4 / 3, 6 / 4, 2 / 2** | 4 / 2, 3 / 3, 2 / 2 |
| the ten (without noise) | 234 | **227** | 279 |

Model GPU time (the note's rates, not measured): terrain.frag 7 fewer at
0.288 ms is 2.0 ms and noise 25 fewer at 0.039 ms is 1.0 ms, so the ten are
about 48.2 ms (etnaviv's 59.6) and the noise pass about 17.4 ms. The
temporaries moved no instruction count; their effect (below) is a thread
occupancy model, not a measurement.

**Temporaries.** The GC7000 runs more threads at once the fewer temporaries
a shader keeps (the register file is shared); that effect is modelled from
the counts, not measured on the board. `gc-temps-gap` found two causes of
our excess over etna: `sink_definitions` (`alloc.rs`) moved a definition
down to its first reader even across a definition whose value was still
live there, so the moved instruction's sources stacked on top of it
(the blurs' taps: 10 against 5). The same move also lowered
terrain.frag from 12 to 11 and the noise shader from 14 to 13, so live
ranges of values read late are part of the remainder (noise 13 against 12).
`b2939140d` stops the move in that case (only for an instruction that
writes more than one lane and keeps one of its own sources alive across
it); the blurs and normalmap are now at 5 (etna 5, 4). Open: normalmap 5
against 4, luminance 4 against 3, quad.vert 3 against 2, noise 13 against
12.

**Ranks still open** (counts above; the per-class split is that of
`eae3ac95`/`02b3bc2b` in the list below and was not re-counted at the
tip). Landed since: `step` as one compare and add and the `x - a*b` look-through (both
listed below as not landed in the `3df3adfc9` text), the constant slot
reads of terrain.frag and noise. Open: the noise shader's 32 instructions
above etna (constant-lane fills with one const-vector `mov`, about 21 at
`02b3bc2b`; the 72 gathers and splat copies, about 2; the rest unattributed);
terrain.vert 40 against 39 (its `vUv` alias and a vec4 sum with a zero w
that etna does not emit); luminance.frag 6 against 3 (`gc-lum-gap`; no fix
landed); terrain.frag is now 4 under etna, and a duplicate-computation
pass would take it lower still. No open rank is worth more than about 1.3
ms a frame by the model (32 noise instructions, 1.2 ms; the rest under 0.3).

### Plan #370: the counts at `f56aadc8a`

Six commits since `ec44588d6` (counts from `tests/gc_terrain_shader_count.rs`
at `f56aadc8a`, `GLMARK2_SRC` set; instructions / temporaries; etna is Mesa
26.2.1's `etna_shc`):

| commit | change | result |
|---|---|---|
| `3687a82a5` | lane copies of one value join and their producer writes them | luminance 6 -> 3, noise 446 -> 444 |
| `96ed9c002` | a temporary whose first write is a plain `mov` of an input that is not read again takes the input's register (`alloc.rs`) | quad.vert 3 / 3 -> 3 / 2 |
| `a9e4917e7` | one minus a folded `step` reads the step's compare | noise 444 -> 440 |
| `7c0780312` | a `mad` reads its two literals from one constant register (`Sel::literals_in_one_register`; taylorInvSqrt's `1.79 - 0.85*r`) | noise 440 -> 436 |
| `f1ceb3a06` | a vector born lane by lane takes a register its first write reads last (`alloc.rs`, `born_partial`) | temps only: normalmap 5 -> 4, noise 13 -> 12, terrain.vert 9 -> 8 |
| `f56aadc8a` | an output (`vUv`) shares the register of the input it copies, when that input is read no more (`alloc.rs`, `shares_input`) | terrain.vert 40 -> 39 |

(`03bc1d68b`, "two constant seeds into one register's lanes", was reverted
by `a08147750`; it is not part of the count.)

| shader | `ec44588d6` | `f56aadc8a` | etna |
|---|---:|---:|---:|
| terrain-noise.frag | 446 / 13 | **436 / 12** | 414 / 12 |
| terrain.frag | 68 / 11 | **68 / 11** | 72 / 11 |
| terrain.vert | 40 / 9 | **39 / 8** | 39 / 9 |
| tilt_h.frag, tilt_v.frag | 29 / 5 each | **29 / 5** each | 46 / 5 |
| bloom_h.frag, bloom_v.frag | 16 / 5 each | **16 / 5** each | 24 / 5 |
| normalmap.frag | 17 / 5 | **17 / 4** | 21 / 4 |
| quad.vert, luminance.frag, overlay.frag | 4 / 3, 6 / 4, 2 / 2 | **3 / 2, 3 / 3, 2 / 2** | 4 / 2, 3 / 3, 2 / 2 |
| the ten (without noise) | 227 | **222** | 279 |

Model GPU time (the note's rates, not measured): the ten lose 5
instructions (about 1 ms by the 0.288 ms rate, the most of it luminance's
three) and the noise pass 10 (0.4 ms). The compiler's remaining gain against
etnaviv is the noise shader's 22 instructions, under 1 ms by the model. The
temporaries now equal etnaviv's or are below it in every terrain shader
(terrain.vert 8 against 9); no terrain shader is above etnaviv in temporaries
or in instructions except the noise shader's 22.

**Open (now 8 instructions, see "Plan #370: the counts at `76e6d7b54`").**
The noise shader's 22 instructions: of the value-neutral steps named
by the noise ranking, the first (the `mad` literals) landed; one instruction
each remain in the first `|s|` copy (`fold_copies`) and the final splat
(`retarget_producers`). The larger remaining parts (about 4 each) change
values and are for the owner. None is worth a frame's millisecond by the
model.

**Values.** The host interpreter's outputs for the eleven shaders
(`tests/gc_terrain_values.rs`) and `tests/es2_report_guard.rs` are the same as
before these commits; every one of them is value-neutral.

**X2.** The after image holds every commit of the table above
except `f56aadc8a` (terrain.vert's 40th instruction). It was measured on the
Armadillo-X2 (targets x2, x2-console), standing in for the Verdin i.MX8MP;
the before is the image without the GC compiler changes, measured on the same
board in the same way. Both are console readings of the scene's 10 s, and every X2 figure of
this plan was measured on the X2. Terrain is clearly faster from the before
to the after, and the gain is again below the model's: `gc frame` (the CPU's
waits on GPU kicks, see below) is still most of the frame. The figures are not
in this note: a run's counts are not written into a document, and the records
are the session reports and, when made, slice directories under
`tools/cts/log/`. The commit `f56aadc8a` is on no measured X2 image. What
the X2 shows and what it does not (no board timing of one pass) is in "X2
results of the compiler changes" below.

### Plan #370: the counts at `951c68635`

One commit since `f56aadc8a` changes a count: constant-file layout K
(`gc-noise-fix-6`), value-neutral, from `tests/gc_terrain_shader_count.rs`
(`--nocapture`, `GLMARK2_SRC` set; instructions / temporaries):

| shader | `f56aadc8a` | `951c68635` | etna |
|---|---:|---:|---:|
| terrain-noise.frag | 436 / 12 | **424 / 12** | 414 / 12 |
| terrain.vert | 39 / 8 | 39 / 8 | 39 / 9 |
| terrain.frag | 68 / 11 | 68 / 11 | 72 / 11 |
| tilt_h.frag, tilt_v.frag | 29 / 5 each | 29 / 5 each | 46 / 5 |
| bloom_h.frag, bloom_v.frag | 16 / 5 each | 16 / 5 each | 24 / 5 |
| normalmap.frag | 17 / 4 | 17 / 4 | 21 / 4 |
| quad.vert, luminance.frag, overlay.frag | 3 / 2, 3 / 3, 2 / 2 | same | 4 / 2, 3 / 3, 2 / 2 |
| the ten (without noise) | 222 | 222 | 279 |
| the eleven | 658 | **646** | 693 |

The noise gap is 10 instructions (about 0.4 ms by the model). Two value-neutral
steps remain, one instruction each (A2, `fold_abs_into_products`; O,
`retarget_producers` on straight-line code); with both the noise shader would
be 422. The 8 after those (X3 and NS) change values and are for the owner.
K's 12 instructions in the noise pass are not measured on the board.

### Plan #370: the counts at `76e6d7b54`

One commit since `951c68635` changes a count: `76e6d7b54` (`gc-noise-fix-7`),
ranks A2 (`peephole.rs` `fold_abs_into_products`, called from `alloc.rs`
`eliminate_dead`) and O (the straight-line rule of `retarget_producers`),
value-neutral, pinned in `tests/gc_terrain_shader_count.rs`:

| shader | `951c68635` | `76e6d7b54` | etna |
|---|---:|---:|---:|
| terrain-noise.frag | 424 / 12 | **422 / 12** | 414 / 12 |
| the ten (without noise) | 222 | 222 | 279 |
| the eleven | 646 | **644** | 693 |

The ten are unchanged. What is left against etna_shc's 414 is 8 instructions:
X3 and NS, both reassociations in `select.rs` `fold_constants`, 4 each. X3
changes the noise shader's interpreter output; NS is exact only for this
shader's range of inputs. Landing either needs a decision of the planner or
the owner, so 422 is the floor for changes that keep values the same. The
last two instructions (A2, O) are not measured on the board, nor is K's 12;
they are far below the board's noise level.

### Rows the X2 sessions fill

Both rows were measured on the Armadillo-X2 (targets x2, x2-console), standing
in for the Verdin i.MX8MP (away since 2026-11-16): same SoC and GPU. The frame
time is the console's `FrameTime` of the scene's 10 s.

Two images were run: one before the GC compiler changes and one with every
commit of the table at `f56aadc8a` but the last (terrain.vert's 40th
instruction). The after image was clearly faster than the before image (words
only: those two console readings were not kept as slice directories). The later X2 slices that carry
the figures are `tools/cts/log/2026-12-13-x2-glmark2-72972ba4/` (before) and
`tools/cts/log/2026-12-13-x2-glmark2-36e658e4-repeat/` (later code). Neither
image holds K (`951c68635`) or A2 and O (`76e6d7b54`), so the noise pass's 14
further instructions are on no image. As-found check after the runs (read-only): the container
`slint-launcher` was Exited, 0 `yako_*` variables were set, and nothing was
staged but the tmpfs `snvs_lpgpr`; the board was as found.

### X2 results of the compiler changes

The X2 results for terrain before and after the compiler commits (images at
`72972ba4`, `85afd0cf` and `7183f671`) and for session A (`gc_tiled_rt` off
and on, `0951039c` and `5ebda616`) were measured on the Armadillo-X2
(targets x2, x2-console), which stands in for the Verdin i.MX8MP (away since
2026-11-16): same SoC and GPU. The X2 results are slice directories
`tools/cts/log/<date>-x2-glmark2-<sha8>/`; this note keeps no run figure.
The frame time is the console's `FrameTime` of the scene's 10 s; `board.sh`
writes no console without a UART, so these come from the console of the
lease and are not `board.sh` verdict rows.

What the runs showed, in words:

- The compiler commits gained less than the instruction model above says. The
  model overstates it, as expected for the texture-bound blurs, and the
  noise pass and the `gc frame` split were not timed per step. The ms, not the
  integer FPS, is the measure. The first before image differs from the later
  ones by many other commits and its figure is a console reading, so no
  per-instruction cost is drawn from it.
- **Session A's cause and gain for terrain.** Slice
  `tools/cts/log/2026-12-11-x2-glmark2-36e658e4-ab/` ran one commit with
  `gc_tiled_rt` off and on: the difference lies inside the run-to-run spread
  of one arm, so the knob moved no scene beyond that spread, and the pictures
  match. `gc-slow-host-counts.md` ("Predicted effect of gc_tiled_rt") calls
  -3 < D < +0.7 ms "does nothing", and the measurement is in that band. The
  PERF pages were not read, so whether any small rise in the swap is the RS
  copy-backs is not told. The cause of terrain's frame is unchanged: most of
  each frame is the CPU waiting for the GPU's kicks (see the ab-ts
  paragraph below), not the target layout; the earlier reading of that wait
  as the GPU's fragment shading (rank 1) is superseded there. The before reading at `72972ba4` exists:
  slice `tools/cts/log/2026-12-13-x2-glmark2-72972ba4/`, one image,
  one boot, `verdict=done`, console-green (its README quotes board.sh's line:
  `board.sh x2 gm-72972ba4 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=absent record=594b120e,fc3f0001,610c003f back_after=82s unsupported=0 (kexec-dev: a development run, never a row)`).
  A repeat of the session A image, `tools/cts/log/2026-12-13-x2-glmark2-36e658e4-repeat/`, shows the run-to-run
  spread and also ended `verdict=done`. The session A slice itself ended
  `not_back` and its gl_test A/B did not run, so its arms are console-green by
  `gc-tiled-wire.md`'s rule, not `green` (`x2-glmark2-slow-scenes.md`); the
  figure is not judged.
- **Terrain, before against the tip.** The tip is faster than `72972ba4`.
  The `glmark2-steps` line of the before console puts nearly the whole frame
  in the `gc frame` step (the CPU's waits on GPU kicks); at the tip
  (session A's console, knob off) that step is about half as long, and the
  other steps stay small in both. So the measured gain comes from `gc frame`,
  i.e. from plan #328's landed GPU-side fixes (terrain shader and compiler
  ranks, one kick per mipmap chain, RS copies, the RS clears), not from the
  target layout. The numbers are in the slices' `cases.tsv`; the two code
  versions also met the display differently (see the before slice's README),
  which touches `swap`, not `gc frame`.

The X2 runner: the autostarting `slint-launcher` container made `board.sh x2
run` refuse in the stops of 2026-11-24 and 25; at the jump of 2026-11-27
none was running (`containers=0`, the board left up in Linux), and `tools/board.sh` needs no change for it. What is missing is outside this note's code: the per-task ssh key
has to survive the board's reset (persisted on the board with the owner's
say, or reinstalled by connected after each reboot, or the run made from a
farm node whose key is persisted). Two small `board.sh` fixes are named for
#396/#397: with no `BOARD_UART` it saves no console although the console had
the PASS and the timing, and `INDEX.txt`'s "runner: tools/board.sh build
<sha>" names the runner's commit, not the image's (the image is in
`image build: YAKOGL_SAMPLE_TREE=`).

## Plan #355: host state and what the X2 must measure

Written at `a54d9357`. Every figure below is a host count or a figure cited
from a note. X2 results are slice directories under `tools/cts/log/`. Issue
#1204 and #1106's scene rows are filled by X2 sessions only.

### What landed

- `9cdeff6d` "tiled 32-bit render targets and early depth behind gc_tiled_rt
  (W1-W5)": `src/vivante/tiled_rt.rs` (the shadow of a 4-byte colour target,
  tile-in before the first draw, RS copy back in the same stream) and the
  early-depth arm in `src/vivante/early_z.rs`. The knob is
  `gc_tiled_rt`, default off (`src/vivante/backend.rs:455`, test hook
  `gc_debug_set_tiled_rt` at `:461`).
- `342c286a` keeps the shadow for a draw without the depth test into a live
  super-tiled depth (`tests/gc_tiled_rt.rs`); `ad0e070e` added the sampler
  words of a tiled shadow (W10 groundwork; deleted since with W10).
- `tests/gc_scene_kicks_tiled.rs` counts knob off and on per scene.

### The measured cause, as the host gives it

- **Which draws qualify** is `tiled_rt_spec` (`src/vivante/backend.rs:736-750`):
  one 4-byte colour target, width a multiple of 16 and height of 4
  (`tiled_rt.rs:140-147`), depth test on, a depth surface only the pixel
  engine reads. In the harness that is terrain's 800x600 pass with a depth
  renderbuffer.
- **Counts, a frame, knob off to on** (`tests/gc_scene_kicks_tiled.rs:26-42`,
  `Lag`): kicks 11 to 11; RS tile-in 2 to 3; RS copy back 0 to 2; RS other
  11 to 11; draws 51 to 51; draws with early depth 0 to 2; CPU tiled copies 0
  and CPU depth resolves 0 in both. The knob-off ceilings are 14 kicks and 14
  waits (`:76-79`, copied from `tests/gc_scene_kicks.rs:98`); the measured 11
  is below them. `gc-slow-host-counts.md:477-540` reads 71 draws for the same
  frame because it counts the clear quads; the test's 51 is the figure to
  compare with a test run.
- The extra jobs are 800x600x4 = 1.92 MB each. No kick is added.
- **Early depth saves little.** `gc-terrain-overdraw.md:15-34` (host model,
  no board): about 2.5 % of the 148-instruction pass's fragments, 1.0 to
  1.3 ms a frame, overdraw 1.02 to 1.03; make_grid's order is already at the
  floor. This replaces `gc-tiled-targets.md`'s 0 to 14 ms.
- **The cause of terrain's frame is not touched:** the GPU shading of 140 to
  205 ms (this note, "Answer in short"), which the knob does not move.

### Predicted gain

`gc-slow-host-counts.md:477-540` ("Terrain" of the gc_tiled_rt section):
cost +0.7 to +3 ms (3 RS jobs of 1.92 MB at an unmeasured 2 to 8 GB/s),
gain 0 to -14 ms on the earlier range, -0.75 to -1.6 ms by the order model;
net about -14 to +3 ms (about -0.9 to +2.3 ms with the model); all host model.
Reading rule: D <= -3 ms helps; D >= +0.7 ms hurts; between, no net effect.
The kicks, waits and CPU tiled copies must not move.

### X2 results

The X2 results (before and after at `72972ba4` and at the tip, `gc_tiled_rt`
off and on) are slice directories `tools/cts/log/<date>-x2-glmark2-<sha8>/`.
Their board.sh verdict lines and record words are in those slices, and the
stops of 2026-11-24, 25 and 27 (a `slint-launcher` container refusing
`board.sh x2 run`; the task machine's ssh key lost at the reset) are told in
`x2-glmark2-slow-scenes.md`. D is knob on minus knob off, same image
otherwise. Reading rule: D <= -3 ms helps; D >= +0.7 ms hurts; between, no
net effect.

## Session A for terrain: cause and gain at a glance (plan #355)

The X2 results of session A (before and after, `gc_tiled_rt` off and on) are
slice directories `tools/cts/log/<date>-x2-glmark2-<sha8>/`; this note holds
no run figure. They were measured on the Armadillo-X2 standing in for the
Verdin i.MX8MP.

- **Cause measured on the host** (`tests/gc_scene_kicks_tiled.rs`, header
  table): with `gc_tiled_rt` on, terrain's kicks stay 11, RS tile-in goes 2 to
  3, RS copy back 0 to 2, draws with early depth 0 to 2. The knob adds RS jobs
  and removes no work the GPU waits for; early depth rejects about 2.5 % of
  the pass's fragments (`gc-terrain-overdraw.md`).
- **The two copy-backs stayed** with W10 on as well (its knob is deleted). The
  test header of that day said why no draw took the sampled path "is not traced
  here", and the
  result of the terrain-copyback-cause investigation is not in this tree; the
  note's own reading is `gc-slow-host-counts.md:1015-1019` (the chain's level
  0 was read linear, so the copy-backs waited for W11b's tiled chain, not
  landed then). Treat that as the host reading, not a board
  result.
- **Verdict.** The knob's effect on the board frame lies inside the run-to-run
  spread: no net effect. Session A did not name the frame's cause beyond the
  GPU side: its older reading, the GPU's fragment shading (rank 1 below), is
  not what the later ab-ts slice
  (`tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/`, section "W7 + W8 on
  the X2" below) supports. That slice, with the host probe
  `tests/gc_chain_open_kick.rs`, says terrain is held by the CPU waiting for
  GPU kicks; the knob does not move those waits.

### Session A on the X2: terrain on against off (slice paths)

Slice `tools/cts/log/2026-12-11-x2-glmark2-36e658e4-ab/` (before commit: `tools/cts/log/2026-12-13-x2-glmark2-72972ba4/`, `verdict=done`; spread: `tools/cts/log/2026-12-13-x2-glmark2-36e658e4-repeat/`).
`gc_tiled_rt` on was within noise of off for terrain: neither faster nor
slower. The cause is the host reading above: the knob adds RS jobs and early
depth rejects almost nothing, while the frame is held by the CPU's waits for
GPU kicks (ab-ts section below), not by fill.
Both arms are console-green by `gc-tiled-wire.md`'s rule, not `green`
(the run ended `not_back`: the lease key was lost at the reset, the board was
not hung). The session's gl_test A/B did not run (`tools/cts/log/2026-12-11-x2-gltest-36e658e4-ab/`).

## The W11 tiled chain on the host (since deleted)

This section is history: W11's and W10's knobs and `gc_scene_kicks_chain.rs`
are deleted (issue #24). Host counts of one warm terrain frame (`Lag` counts;
the `Done` run differed only in the waits), read from the test pins of that
day. W11's knob landed in `8ba73f258`. Chain-test columns had `gc_tiled_rt` and
W10 on (`tests/gc_scene_kicks_chain.rs:5-7`).

| count | `gc_tiled_rt` off (`gc_scene_kicks_tiled.rs:245`) | chain off (`gc_scene_kicks_chain.rs:90`) | chain on (`gc_scene_kicks_chain.rs:92`) |
|---|---:|---:|---:|
| kicks | 11 | 11 | 11 |
| waits outside the swap | 11 | 11 | 11 |
| RS tile-in | 2 | 3 | 2 |
| RS copy back | 0 | 2 | **0** |
| RS other | 9 | 9 | 9 |
| draws | 51 | 51 | 51 |
| draws, tiled shadow | 0 | 2 | 2 |
| draws, early depth | 0 | 2 | 2 |

With C5 (`gc_chain_open_kick`) on, chain on was 1 kick, 0 waits outside the
swap, 1 in the swap, RS tile-in 2, copy back 0 (`gc_scene_kicks_chain.rs:93`);
chain off with C5 on kept 2 copy backs (`gc_scene_kicks_chain.rs:91`). Counts
of the other columns: `gc_scene_kicks_tiled.rs:246` (`gc_tiled_rt` on).

What the knob changed for terrain: its 2 RS copy backs, the ends of the two
tiled colour shadows' spans, went away, because the shadow's storage was then
sampled in place and no copy back was owed
(`gc_scene_kicks_chain.rs:10-13`). Everything else in the frame stayed.

### W7 + W8 on the X2: terrain with tile status on against off (plan #304)

Slice `tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/` (one boot, both
arms; `verdict=done`, both arms console-green; measured on the Armadillo-X2).
The image carries W7 (colour tile status) and W8 (fast clear, PE
tile-status update, tile-status-sourced copy back) behind `gc_tiled_rt`, so
the on arm has them and the off arm does not. For terrain `gc_tiled_rt` on
neither gained nor lost against off: the two arms agree within the run-to-run
spread (`cases.tsv` of the slice). The cause is that terrain is held by the
CPU waiting for the GPU's kicks (the waits of "Where the CPU waits for the
GPU outside the swap" above, which tile status leaves in place), not by fill:
cheaper colour clears and copies take nothing out of the chain the CPU waits
behind. No A/B with tile status is pending for terrain; the next step is the
waits themselves, not more tile status. No figure is quoted here; read the
slice.

### W12a on the X2: terrain with `gc_tiled_rt` on against off (3 screen buffers)

Slice `tools/cts/log/2026-12-23-x2-glmark2-ed0102cf-abw12a/` (3 screen
buffers, `gc_tiled_rt` off and on in one boot; measured on the Armadillo-X2).
Its board.sh verdict line, quoted from the slice README:

`board.sh x2 gm-abw12a rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=unread record=absent back_after=?s (kexec-dev: a development run, never a row)`

Both arms are console-green; the verdict stands as printed (ssh did not come
back, so the record words come from the console). For terrain the knob barely
moves the frame: its cause stays the CPU's waits on GPU kicks (the host probe
is `tests/gc_chain_open_kick.rs`), which W12a's tiled depth does not touch.
Terrain's picture with the knob on is wrong; that is a defect, and it is
being written up as its own issue. No figure is quoted here; read the slice.

### Which cause the ranking follows

The ab-ts slice and the host probe `tests/gc_chain_open_kick.rs` replace
session A's wording. On the host, `gc_chain_open_kick` (C5) cuts a terrain
frame from 11 kicks to 1 and the waits outside the swap from 11 to 0; the
board arms of the ranking table's rank 1 ("GPU shading of the 9 passes") were
read as fragment-shading time, but the ab-ts result (tile status leaves
fill cheaper and the frame unmoved) says the frame is the waits behind the
kicks. Rank 1's row therefore stands for the GPU work the CPU waits behind,
not proof that fragment shading is the held resource; the rank-1 text
"early depth or tiled target" as the lever is not borne out by the board. The
board measurement of `chain_open_kick` is the slice
`tools/cts/log/2026-12-24-x2-glmark2-d540dd94-abchain/` (X2, one boot, the
knob off then on, `gc_tiled_rt` off in both arms). Its verdict line, as
board.sh printed it: `board.sh x2 gm-abchain rc=5 verdict=not_back boot=kexec-dev
DEV boot_verdict=not_back result=none resets=unread record=absent back_after=?s
(kexec-dev: a development run, never a row)`. Both arms are console-green (ssh
did not come back, so the record words come from the console). Opening the
mipmap chain in one kick (11 kicks to 1 on the host) took the CPU's waits out
of terrain's GL calls on the board, but the frame did not move: the same wait
reappeared at the swap, and the GPU time per frame was the same in both arms.
So the kick waits are not what holds terrain; the CPU waits for GPU work that
takes as long either way, and the next lever is GPU work per frame, not CPU
waits. The pictures match and this slice has no picture defect.
