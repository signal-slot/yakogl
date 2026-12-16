<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: where glmark2 shadow's and refract's frames go (host and code breakdown)

Plan #518 item `shadow-refract-host`, issues #1006 (shadow) and #1198
(refract). The breakdown `am62p-slow-terrain.md` gives terrain, made for the
other two slow PowerVR scenes from host runs of the harness
`tools/hostharness/am62p-scenes/` and from the code. Nothing here ran on a
board and no library or driver code is changed; the board's side is the
glmark2 slices under `tools/cts/log/`, cited by directory, with no figure of
theirs copied here. **Result: each frame carries one clear-only window kick
that nothing needs (shadow 3 kicks a frame, of which this is one; refract
13, of which 10 are the mip chain of a 1600x1200 texture).** glmark2
re-attaches its depth texture every frame, and `glFramebufferTexture2D`
flushes the parked clear of the window even when the attachment does not
change. A scratch build without that flush (not committed) gives 2 and 12
kicks a frame. Shadow's frame is the GPU's (the CPU waits in the swap);
refract's is its kicks, like terrain's.

## The host runs

Written 2026-12-16 at origin/main `97ccd0f5`. glmark2 `22c527cb`
(`$CONNECTED_DEPS_DIR/glmark2-src`, a clean checkout), the harness of
`tools/hostharness/glmark2/` unchanged, through
`tools/hostharness/am62p-scenes/run.sh`, which sets `GM2_WRITE=0
GM2_FRAMES=20` and `GM2_ENTRIES` to the scene's list entries, and runs:

```sh
tools/hostharness/am62p-scenes/run.sh shadow "$GLMARK2_SRC"    # build/am62p-scenes/shadow
tools/hostharness/am62p-scenes/run.sh refract "$GLMARK2_SRC"   # build/am62p-scenes/refract
#  = GM2_PROFILE=1 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" <out>/prof powervr
#    GM2_PERF=1    ... <out>/perf powervr   (skipped here, below)
#    GM2_KICKS=1   ... <out>/kicks powervr, then am62p-scenes/kicks.py on each entry's log
```

`am62p-scenes/kicks.py` is `am62p-terrain/kicks.py` made scene-agnostic.
Terrain's reader ends a frame at every draw into fb 0, which cuts shadow's
frame in two (it draws into the window twice: the ground, then the horse).
The new reader ends a frame at its last draw into fb 0 (a window draw whose
next draw goes elsewhere), counts a frame's kicks from the kick after the
previous frame's last one to the kick the swap submits, and prints the kick
table of one steady frame: each kick, and the draws it holds or the two
draws it was made between.

**perf was not run.** This machine has `kernel.perf_event_paranoid` 4;
`run.sh` says so (`perf skipped: ...`, `perf-skipped.txt`) and goes on. As
for terrain, the split perf would give is of the host's GL time, a small
fraction of either board frame (below), so it ranks nothing.

## shadow (`scene-shadow.cpp`, issue #1006)

### Kicks a frame: 3

`kicks.py`: `frames 1..18: 3.00 draws and 3.00 kicks a frame`; every steady
frame is `fb1+1 fb0+1 fb0+0` (frame 0, the setup's, has 4). The table of
frame 10, read with `scene-shadow.cpp` (`ShadowPrivate::draw` `:404-464`,
`DepthRenderTarget::enable` `:141-152`) and the backend:

| kick | target, size | load / store | what draws into it |
|---:|---|---|---|
| 1 | the window, 800x600, RGBA8 + D24S8 | clear (background object), no load; stores colour and depth/stencil (not a swap, so `swap_drops_zs` is off) | nothing: glmark2's `canvas.clear()` (`canvas-generic.cpp:95-104`, `glClear(COLOR \| DEPTH)`) parked on the window (`src/gl/draw.rs:3498`), then flushed by `glFramebufferTexture2D` (below) |
| 2 | fb 1: the shadow map, 1600x1200 depth texture only (`width_ = canvas * 2`, `:85-86`), no colour target | depth cleared (`glClear(DEPTH)`, fused), no colour load (`load_color` false for a z-only frame, `src/pvr/backend.rs:7139`); stores depth (the buffer the next draw samples) | the horse from the light, one `glDrawArrays` |
| 3 | the window, 800x600 | **loads colour and depth/stencil** that kick 1 stored (`load_color`, `load_depth`, `src/pvr/backend.rs:7139`, `:7206`); stores colour; the swap drops depth/stencil (`:11862`) | the ground (samples the shadow map straight from kick 2's depth buffer, `pvr_depth_sampled` `:6662`, no CPU resolve) and the horse |

**Kick 1 is dead.** `DepthRenderTarget::enable` calls
`glFramebufferTexture2D(GL_DEPTH_ATTACHMENT, tex_)` every frame with the
texture already attached. `replace_attachment` (`src/gl/framebuffer.rs:2064`)
starts with `flush_parked_clear` (`:2065`, "to the images it was recorded
for"), which emits the window's parked clear as a clear-only kick
(`src/gl/draw.rs:3550`, `emit_parked_clear`). The fix of terrain's dead clear
(`pvr-extra-kick.md`, `gl: a full pending clear stays on its framebuffer
across a bind to another`) parks the clear at the bind; this re-attach
undoes it. Terrain re-attaches nothing in its frame, so it does not meet it.
The window's own draw then loads what the dead kick stored instead of
clearing in its background object: per frame, 800x600 x (4 + 4) bytes stored
and the same loaded again, 3.84 MB each way.

Checked on the host: a scratch tree at `97ccd0f5` whose `replace_attachment`
skips the flush when neither the old nor the new image is a renderbuffer (a
parked clear is the window's or private renderbuffers', `parkable`,
`src/gl/draw.rs:3484`) gives `frames 1..18: 3.00 draws and 2.00 kicks a
frame`, 0 GL errors. Not committed (`src/gl` is product code); the fix is
candidate 1 below.

### CPU's GL work (`GM2_PROFILE=1`)

`build/am62p-scenes/shadow/prof/profile-powervr.md`, 19 counted frames:

> 0.049 ms wall, 0.049 ms cpu a frame; in GL and EGL calls 0.024 ms (48%),
> in glmark2 itself 0.025 ms.

```text
gm2: gl-frames swaps=20 counted=19 wall_ns=937125 cpu_ns=937110 gl_wall_ns=452773 gpu_jobs=0 gpu_ns=0
gm2: draw-steps counted=19 scopes=57 untimed=0 ns=17790,6489,9587,20782,4858,0,0,0,0,0,0,0
```

| entry point | calls a frame | wall ms a frame | share of GL wall |
|---|---:|---:|---:|
| `glDrawArrays` | 3.0 | 0.018 | 73.6% |
| `glFramebufferTexture2D` | 1.0 | 0.003 | 12.5% (it records and submits kick 1) |
| `eglSwapBuffers` | 1.0 | 0.001 | 2.4% |
| the other 17 (`glUniformMatrix4fv` 5, `glBindBuffer` 6, `glClear` 2, ...) | 46.2 | 0.003 | 11.5% |

Draw steps: 3.0 draws a frame, 1.04 us a draw (`GlProgram` 0.31, `GlUniforms`
0.11, `GlAttribs` 0.17, `GlTextures` 0.37, `GlState` 0.09). No logging in a
counted frame (the two `pvr_backend:` lines are setup's). This host is
faster than terrain's note's machine; read shares, not milliseconds.

### CPU waits on the GPU, by call site

On the host every fence is complete, so no wait is counted
(`Backend::wait_fence`, `src/pvr/backend.rs:2962`, returns at once). From the
code, with 3 kicks a frame:

| call site | per frame | met on the board |
|---|---:|---|
| the frame set: kick N waits for kick N - 4 (`src/pvr/backend.rs:7172`, `PVR_BACKEND_FRAME_SETS` = 4 at `:277`) | 3 | not met: the swap below has already waited for the kick before the last, so N - 4 is complete |
| the swap: `eglSwapBuffers` -> `pvr_backend_finish_previous` (`:11900`) -> `wait_fence(last_fence - 1)` (`:11916`) | 1 | every frame: `last_fence - 1` is this frame's kick 2, the shadow map, posted just before; so the CPU waits for the shadow pass, and the window kick runs while glmark2 builds the next frame |
| the depth sample (`pvr_depth_sampled`, `:6662`) | 0 | "no submit and no wait here": the GPU runs kicks in order |
| `glGenerateMipmap`, `settle_texture`, the render service | 0 | none in this frame |

The slices agree: `tools/cts/log/2026-12-11-am62p-glmark2-bd0aa741/GM.console.txt`
(and the three earlier `*-am62p-glmark2-*` slices) give shadow as many waits
as frames and the host's kicks a frame in `glmark2-counters: [shadow]`, and
almost all of the frame in the swap column of `glmark2-frame: [shadow]`
with the GL column small. That is the swap's wait above. No re-post in
shadow's run.

### The five parts of the frame

| part | share of the board frame | from |
|---|---|---|
| CPU time in GL calls | small | host 0.024 ms; the slice's `gl` column and `glmark2-steps` sum are small beside its `swap` |
| glmark2's own CPU time | small | host 0.025 ms; the slice's `other` column |
| logging | none | no line in a counted frame on the host; on the board no re-post line in shadow's run |
| CPU waits on the GPU | nearly all of it | the swap's one wait a frame (above): the CPU waits for the shadow pass, so the frame is the GPU's three kicks back to back |
| the 20 ms fence (re-post) | none | the slices count no re-post for shadow |

So shadow is GPU-bound, or bound by the firmware's take-up of its three
kicks: the CPU is idle in the swap. What the GPU does in the frame is
1600x1200 of depth (kick 2: the horse from the light into a 7.68 MB
depth store), 800x600 of window with the ground and the horse (kick 3: plus
the 3.84 MB of loads kick 1 forces), and kick 1's 800x600 clear and 3.84 MB
of stores. The slice's `tiles` counter over its frames is the three kicks'
tiles: the 1600x1200 kick and two 800x600 ones. No host run can say how the
board's frame splits between them; HWPerf on shadow's frames can
(`pvr-hwperf.md`, and the per-scene drain item of plan #518).

## refract (`scene-refract.cpp`, issue #1198)

### Kicks a frame: 13

`kicks.py`: `frames 1..18: 2.00 draws and 13.00 kicks a frame`; every
steady frame is `fb1+1 fb0+11` (frame 0 has 14). Read with
`scene-refract.cpp` (`RefractPrivate::draw` `:394-476`,
`DistanceRenderTarget::enable` `:244-256`) and the backend:

| kick | target, size | load / store | what draws into it |
|---:|---|---|---|
| 1 | the window, 800x600, RGBA8 + D24S8 | clear, no load; stores colour and depth/stencil | nothing: the window's parked clear, flushed by the first of `enable`'s two `glFramebufferTexture2D` calls (as shadow's kick 1) |
| 2 | fb 1: 1600x1200, colour the RGBA8 texture `tex_[COLOR]` (11 levels, `GL_LINEAR_MIPMAP_LINEAR`), depth the depth texture `tex_[DEPTH]` | colour and depth cleared (`glClear(DEPTH \| COLOR)`, fused), no load; stores colour level 0 (7.68 MB) and depth (the buffer kick 13 samples) | the horse's back faces from the light (`glCullFace(GL_FRONT)`), one `glDrawArrays` |
| 3-12 | levels 1 to 10 of the colour texture's chain: 800x600, 400x300, 200x150, 100x75, 50x37, 25x18, 12x9, 6x4, 3x2, 1x1 | each a render of level 1's size (`hwrt = (lv[1].w, lv[1].h)`, `src/pvr/backend.rs:8706`) with a background clear, its store clipped to the level; no depth/stencil | `glGenerateMipmap` -> `mip_chain_gpu` (`:8672`), one `record_mip_level` a level (`:8509`): the log's `the GPU made levels 1..=10 of the 11-level chain of a 1600x1200 texture` |
| 13 | the window, 800x600 | loads colour and depth/stencil that kick 1 stored; stores colour; the swap drops depth/stencil | the horse, sampling the depth buffer of kick 2 (unit 0, no CPU resolve), the mip chain (unit 1) and the image (unit 2) |
| **13** | 1 pass + 10 levels + 1 window, and 1 dead clear | | |

The tiles the frame's kicks walk, at 16x16 a tile: 7,500 for kick 2, 1,900
for each of kicks 1 and 13, and 1,900 for every level kick (the render is
level 1's size whatever the level): 19,000 for the chain, against 2,560 if
each level walked only its own tiles (1,900 + 475 + 130 + 35 + 12 + 4 +
4 x 1). A frame is 30,300 tiles, 63% of them the chain's. The same
arithmetic gives shadow 11,300 (7,500 + 2 x 1,900).

The scratch tree without the re-attach flush (shadow, above) gives refract
`frames 1..18: 2.00 draws and 12.00 kicks a frame`, 0 GL errors.

Three levels a render (`MIP_THREE_LEVELS_DEFAULT`, `src/pvr/backend.rs:3303`,
off) takes the chain to 4 kicks; `pvr-mip-three-levels.md` ("Measured on the
Verdin AM62P") measured it on refract and the frame got slower, with the
swap's wait taking what the GL calls gave back. It is not a candidate here.

### CPU's GL work (`GM2_PROFILE=1`)

`build/am62p-scenes/refract/prof/profile-powervr.md`, 19 counted frames:

> 0.059 ms wall, 0.059 ms cpu a frame; in GL and EGL calls 0.038 ms (65%),
> in glmark2 itself 0.020 ms.

```text
gm2: gl-frames swaps=20 counted=19 wall_ns=1115794 cpu_ns=1115818 gl_wall_ns=729547 gpu_jobs=0 gpu_ns=0
gm2: draw-steps counted=19 scopes=38 untimed=0 ns=9997,3284,3736,8005,2136,0,0,0,0,0,0,0
```

| entry point | calls a frame | wall ms a frame | share of GL wall |
|---|---:|---:|---:|
| `glDrawArrays` | 2.0 | 0.018 | 45.8% |
| `glGenerateMipmap` | 1.0 | 0.016 | 41.7% (records the 10 level kicks, about 1.6 us a kick) |
| `glFramebufferTexture2D` | 2.0 | 0.002 | 5.6% (the first records and submits kick 1) |
| `eglSwapBuffers` | 1.0 | 0.000 | 0.9% |
| the other 17 | 52.2 | 0.002 | 6.0% |

Draw steps: 2.0 draws a frame, 0.72 us a draw (`GlProgram` 0.26,
`GlUniforms` 0.09, `GlAttribs` 0.10, `GlTextures` 0.21, `GlState` 0.06).
No logging in a counted frame.

### CPU waits on the GPU, by call site

| call site | per frame | met on the board |
|---|---:|---|
| the frame set: kick N waits for kick N - 4 (`src/pvr/backend.rs:7172`) | 13 | nearly every one past the first few of the frame: the chain's 10 level kicks are recorded in microseconds each and the GPU retires them one at a time, so the CPU runs into kick N - 4 at each, as in terrain |
| the swap: `wait_fence(last_fence - 1)` (`:11916`) | 1 | the last level kick, posted before the window kick; usually complete or nearly, as the frame-set waits drained the queue |
| `glGenerateMipmap` | 0 | the whole chain on the GPU (`MipChain::Whole`), no tail wait (`OSAL_WAIT_SITE_MIP_TAIL`, `:8734`, only with `mip_cpu_tail`) |
| the depth sample, `settle_texture`, the render service | 0 | none in this frame |

The slices agree: `glmark2-counters: [refract]` in each glmark2 slice has
the host's kicks a frame and a little under one wait a kick, and the frame
is in the `gl` column of `glmark2-frame: [refract]`, not in the swap: the
CPU waits inside `glGenerateMipmap` and the draws, kick by kick.

### The five parts of the frame

| part | share of the board frame | from |
|---|---|---|
| CPU time in GL calls | small | host 0.038 ms; the slice's `glmark2-steps` sum is small |
| glmark2's own CPU time | small | host 0.020 ms; the slice's `other` column |
| logging | none | no line in a counted frame on the host |
| CPU waits on the GPU, kick to kick | nearly all of it | 13 kicks, nearly one frame-set wait each: the kick period is the frame, as terrain's |
| the 20 ms fence (re-post) | none a frame | each slice has one re-post over all of refract's frames, not one a frame |

So refract is terrain's case with fewer kicks: its price is what a queued
kick costs, 10 of the 13 being the mip chain of one texture, and one being
the dead clear.

## What the board's slices imply

The four glmark2 slices of the AM62P
(`tools/cts/log/2026-12-09-am62p-glmark2-07d901c6/`,
`2026-12-10-am62p-glmark2-f9a924b2/`, `2026-12-11-am62p-glmark2-a3fc1fae/`,
`2026-12-11-am62p-glmark2-bd0aa741/`, each `GM.console.txt` and `cases.tsv`)
have for both scenes the `glmark2-frame:`, `glmark2-steps:` and
`glmark2-counters:` lines. Read against the host:

- **Kicks.** Each slice's kicks over frames for shadow and for refract is
  the host's count (3 and 13), so the host's kick tables above are the
  board's frames, dead clear included.
- **Where the CPU spends the frame.** Shadow's is in the swap, refract's in
  GL calls; the host puts both scenes' own GL work far below either. So
  neither scene's cost is the CPU's work: shadow's is the GPU behind one
  swap wait, refract's is the waits of its kicks, as terrain's.
- **Waits.** Shadow: one a frame (the swap). Refract: nearly one a kick,
  the frame-set waits of a chain posted faster than the GPU takes it, as in
  terrain.
- **The 20 ms fence.** Shadow has no re-post; refract has one over its
  whole run, not one a frame. Terrain's once-a-frame stall (its
  candidate 1) is not in these two scenes' frames.
- **Tiles.** Each slice's `tiles` over frames for both scenes is the sum of
  the host's kick targets as the tables give them (1600x1200 kicks, 800x600
  window and level kicks), with the dead clear's 800x600 in it.

## Fix candidates, ranked

Expected effects are a frame of glmark2 shadow or refract on the AM62P,
from the host counts and the per-kick price terrain's records give (about
1.1 ms a queued kick, `am62p-slow-terrain.md`, "What a mip-level kick
pays"; three levels a render measured 0.25 ms a kick removed,
`pvr-mip-three-levels.md`); they are predictions. "Pictures" is the column
`am62p` of `tools/cts/glmark2-pictures.txt`.

1. **The texture re-attach that flushes the parked window clear (both
   scenes).** `replace_attachment` should flush the parked clear only when
   the attachment it changes can be one of the parked clear's images: the
   old or the new image is a renderbuffer (a parked clear is the window's
   or private renderbuffers', `parkable`). A texture attach, or a re-attach
   of the image already there, then leaves it parked, and the window's own
   draw carries it in its background object.
   - Files: `src/gl/framebuffer.rs` (`replace_attachment`, `:2064-2065`),
     `src/gl/draw.rs` (`flush_parked_clear`, `parkable`, `:3484-3550`), a
     new host test (kicks a frame of the shadow and refract call sequences,
     as `tests/pvr_terrain_kicks.rs` does for terrain; its gate row in its
     own header). No open plan named in plan #518 owns `src/gl/`; it is the
     GL core, so the V3D, GC7000 and Mali frames change the same way
     (`gc-slow-shadow-refract.md` counts the same 3 and 13 kicks on the
     GC7000), and their host kick tests must be rerun.
   - Expected: shadow 3 -> 2 kicks, refract 13 -> 12 (host, measured on the
     scratch tree); on the board one 800x600 kick a frame (the price
     `am62p-slow-terrain.md` candidate 5 gives a window clear kick that
     stores depth/stencil) plus the window kick's 3.84 MB of colour and
     depth/stencil loads. For shadow, whose frame is the GPU's, this is the
     largest change the host can show; for refract it is one kick of 13.
   - Pictures: none expected (the same clear, carried by the window's draw;
     the parked clear still goes out before any read, copy or change of the
     window). ES 2.0: the parked clear's rules are the check, dEQP-GLES2
     `fbo.render.recreate_*` and `fbo.render.rebind_*` (the cases the
     comment in `replace_attachment` cites) and the clear and read-back
     groups. The mip chain does not change, so `texture.mipmap.2d.generate.*`
     need no rerun.
   - Confirms it: a GM slice whose `glmark2-counters: [shadow]` and
     `[refract]` lines have one kick a frame fewer than the slices above,
     their `tiles` 1,900 a frame fewer, `glmark2-frame:` for both, and the
     two scenes' `glmark2-picture:` lines against the `am62p` column of
     `tools/cts/glmark2-pictures.txt`.
2. **Each level's own render area (refract).** Terrain's candidate 6 for
   refract's one chain: the 10 level kicks walk 19,000 tiles a frame where
   the levels have 2,560.
   - Files: `src/pvr/backend.rs` (`mip_chain_gpu` `:8706`,
     `record_mip_levels`, the frame's TE and ISP size); if the screen
     region has to go into the render service's HWRT words, also
     `driver/rust/src/gpu/pvr/render.rs`, which plan #250 works in: then a
     separate item after #250's open item.
   - Expected: 16,440 fewer tiles of background clear a frame on the
     GPU; the frame gains only the part of it in series with the kicks'
     take-up, between nothing and the tile price `am62p-slow-terrain.md`
     gives times 16,440. A HWRT set per level size is not the way (the
     pair recycling `record_mip_level`'s doc records).
   - Pictures: none expected (the tiles past a level store nothing today).
     ES 2.0: the chain is rendered differently, so rerun dEQP-GLES2
     `texture.mipmap.2d.generate.*`.
   - Confirms it: refract's `tiles` a frame in `glmark2-counters` down by
     the same 16,440 (terrain's by its 11,691), its `glmark2-frame:` gl
     column; gl_test case 216's `TA|3D` a frame.
3. **The price of a queued kick (refract's 13, shadow's 3).** Terrain's
   open questions and plan #518's wait items are refract's too: whatever
   the re-ring, the early re-post, the interrupt wait or a transfer-queue
   blit take off a level kick, refract gets about ten times a frame. The
   20 ms fence is not in either scene's frame, so the re-ring and re-post
   halves of terrain's candidate 1 should leave both unchanged; the
   interrupt wait (terrain's candidate 7) can take only the poll's
   granularity off each of refract's waits; the transfer queue (terrain's
   candidate 8) replaces the 10 level renders if a TQ blit is the cheaper.
   - Files and owners: as terrain's candidates 1, 7 and 8
     (`driver/rust/src/gpu/pvr/render.rs`, `driver/src/pvr_render.c`:
     plan #250's files; the items `wait-knobs`, `irq-wait`, `tq-probe` of
     plan #518).
   - Expected: refract only; nothing for shadow from candidate 1.
   - Confirms it: the A/B glmark2 session of plan #518 (item
     `am62p-wait-ab`) reads refract's and shadow's `glmark2-frame:` and
     `glmark2-counters:` lines beside terrain's: arm B moving refract and not
     shadow is this reading; shadow moving too would say its GPU frame
     waits on the firmware, not on the GPU.
4. **Shadow's GPU frame: measure before fixing.** With the CPU idle in the
   swap, shadow's frame is its kicks on the GPU: the 1600x1200 depth pass
   of the horse and the window kick. Which of them holds the frame, and
   whether the depth pass's 7.68 MB store or its geometry is the cost, the
   host cannot tell.
   - Files: none to change first; the glmark2 sample's HWPerf drain around
     a named scene (plan #518's `gm-hwperf-drain` item,
     `driver/samples/zephyr/glmark2/`) run on `shadow`.
   - Expected: a split, not a gain. A fix follows from it: a depth-only
     store for a depth texture nothing reads the stencil of, or a smaller
     shadow map is glmark2's choice and not ours.
   - Confirms it: the HWPerf TA and 3D times of shadow's three (after
     candidate 1, two) kicks a frame, in a `-hwperf` suffixed glmark2 slice.

Not candidates:

- **The CPU's GL work**: 0.024 ms (shadow) and 0.038 ms (refract) a frame on
  the host, and the slices' step sums are small beside their frames.
- **The CPU depth resolve**: gone since `pvr-depth-sample.md` (both scenes'
  logs: `a 1600x1200 depth texture is sampled from its depth buffer ...:
  no CPU resolve`).
- **Three levels a render for refract**: measured slower
  (`pvr-mip-three-levels.md`).
- **Logging**: no line in a counted frame.

## Open

- How shadow's frame splits between its three kicks on the GPU (TA and 3D
  time of the 1600x1200 depth pass against the window kick): HWPerf on
  shadow's frames, which the glmark2 sample cannot drain yet (plan #518's
  per-scene drain item).
- Whether refract's level kicks cost what terrain's do: the same HWPerf
  drain on refract's frames, beside terrain's.
