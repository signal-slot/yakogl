<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: where glmark2 terrain's 83 ms frame goes (host and code breakdown)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `6a7021ec`, `22c527cb`, `074492c5`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #329 item am62p-breakdown, issue #1199. Written 2026-11-07 from main
`4370107f` and checked at `aaf8e53e`, which changes none of the code cited
(line numbers are both commits'). Host runs and code reading
only: no library or driver code changed, no board run. The board figures are
the records the cited notes and commits give; each is marked with its commit.

**The figures of about 80 ms are old.** The early board figures here (the 83
ms of the title among them) describe the commits they name. Later slices of
builds from main are faster, for example
`tools/cts/log/2026-12-30-am62p-glmark2-4cccf859/`. The transfer-queue mip
chain (candidate 8) is faster again on the board and is the default on the
AM62P: see "Before and after the transfer-queue default".

**Result.** Terrain's frame is 52 kicks, and the CPU spends it waiting for
them. On the host (PowerVR build, every submit complete at once) the frame
costs 0.73 ms of CPU, 0.44 ms of it in GL calls; the board's 83.06 ms
(`6a7021ec`) has 81.9 ms in GL calls. Of the 52 kicks, 43 are mipmap levels
(three 800x600 chains of 9, two 256x256 chains of 8), 8 are the scene's
passes and 1 is a window clear that the scene overwrites before anyone
reads it. The board record of `ce3354ac` (the same mipmap path) splits the
83 ms into about 52.7 kicks at about 1.1 ms each (59 ms), one fence a frame
that does not move for 20 ms until the render service re-posts the kick,
and 3 to 4 ms of CPU work. A queued kick costs about 1.1 ms while the GPU
is busy for about 0.19 ms of it (gl_test case 216's TA|3D counters), and a
mip kick alone on an idle GPU would cost about 0.35 to 0.5 ms by the
window-size sweep's fit. Nothing the host or the CPU does explains the rest:
it is the firmware's take-up of a queued kick (post to geometry done about
1 ms). The two levers with the most milliseconds are the 20 ms fence (up
to -19 ms, driver only) and fewer renders a chain (-25 ms with three levels
a render); both are ranked at the end with the board record value that
confirms each.

## Current state: figures at `dfabc888` (recorded, not judged)

Stage-2 one-commit run of plan #413 (item run-am62p-2) on origin/main
`dfabc888`, Toradex Verdin AM62P: glmark2-es2 800x600 score 488, 33
scenes, 0 failed, 0 GL errors, 0 out-of-memory scenes, gl_test 50/50. GM
image sha256 begins `4289899f`, GT `8e9b491b`. Record:
`records/am62p/common-dfabc888/` (gitignored, on the node that ran it; not
readable where this note was written, so the figures are cited from the
run-am62p-2 result of plan #413, not re-checked against the files).

| Scene | ms per frame | Issue |
|---|---|---|
| terrain | 79.99 | #1199 |
| shadow | 10.58 | #1006 |
| refract | 34.90 | #1198 |

These are recorded only; this note does not say whether any of the three
scenes is fixed. They sit beside the earlier figures above: terrain 83.06
ms at `6a7021ec`. Pictures at this commit: 27 of 33 match
`tools/cts/glmark2-pictures.txt`, 6 differ (judged elsewhere).

A second session of the same one-commit run (item am62p-common-pictures-3)
re-ran this commit on the same board: score 489, terrain 79.96, shadow
10.58 and refract 34.90 ms a frame, gl_test 50 of 50, 27 of 33 pictures.
Recorded, not judged, as above.

## The host runs

glmark2 `22c527cb` (`$CONNECTED_DEPS_DIR/glmark2-src`), the harness of
`tools/hostharness/glmark2/` unchanged, through the wrapper
`tools/hostharness/am62p-terrain/run.sh`, which sets
`GM2_WRITE=0 GM2_ENTRIES='^terrain$' GM2_FRAMES=20` and runs:

```sh
tools/hostharness/am62p-terrain/run.sh "$GLMARK2_SRC" build/am62p-terrain profile
#  = GM2_PROFILE=1 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/am62p-terrain/prof powervr
tools/hostharness/am62p-terrain/run.sh "$GLMARK2_SRC" build/am62p-terrain perf
#  = GM2_PERF=1 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/am62p-terrain/perf powervr
tools/hostharness/am62p-terrain/run.sh "$GLMARK2_SRC" build/am62p-terrain kicks
#  = GM2_KICKS=1 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/am62p-terrain/kicks powervr
#    then tools/hostharness/am62p-terrain/kicks.py build/am62p-terrain/kicks/logs/powervr/0.log
```

`kicks.py` reads the `gm2: draw <n> fb <fb> kick <k> submitted <s>` line
shim.c writes after every draw with `GM2_KICKS=1`, cuts the frames at the
draw into fb 0 (the window), and prints the kicks submitted between two
draws.

### Profile (`GM2_PROFILE=1`): the CPU's GL calls

`profile-powervr.md`, 19 counted frames (frames 2 to 20):

> 19 counted frames: 0.729 ms wall, 0.729 ms cpu a frame; in GL and EGL
> calls 0.440 ms (60%), in glmark2 itself 0.289 ms.

and the raw lines:

```text
gm2: scene-end [terrain] <default>: ok frames=20 draws=161 refused=0 gl_errors=0 incomplete_draws=0
gm2: gl-frames swaps=20 counted=19 wall_ns=13860055 cpu_ns=13859869 gl_wall_ns=8368210 gpu_jobs=0 gpu_ns=0
gm2: draw-steps counted=19 scopes=152 untimed=0 ns=197716,157418,103308,247555,57727,0,0,0,0,0,0,0
```

| entry point | calls a frame | wall ms a frame | share of GL wall |
|---|---:|---:|---:|
| `glGenerateMipmap` | 5.0 | 0.221 | 50.1% |
| `glDrawArrays` | 8.0 | 0.154 | 35.0% |
| `glClear` | 8.0 | 0.010 | 2.2% |
| `glUseProgram` | 18.0 | 0.007 | 1.7% |
| `glBindTexture` | 18.0 | 0.007 | 1.6% |
| `glBindBuffer` | 11.0 | 0.007 | 1.5% |
| `glActiveTexture` | 13.0 | 0.004 | 0.9% |
| `glVertexAttribPointer`, `glEnable`/`glDisableVertexAttribArray` | 11.0 each | 0.011 | 2.5% |
| `glBindFramebuffer`, `glViewport`, `glDepthMask` | 8.0 each | 0.009 | 2.0% |
| `eglSwapBuffers` | 1.0 | 0.003 | 0.7% |
| the other 9 (`glUniform2fv`, `glDisable`, `glEnable`, `glClearColor`, ...) | 18.4 | 0.009 | 2.0% |

The draw steps (`src/core/draw_steps.rs`): 8.0 draws a frame, 5.02 us a draw
(`GlProgram` 1.30, `GlUniforms` 1.04, `GlAttribs` 0.68, `GlTextures` 1.63,
`GlState` 0.38). `glGenerateMipmap`'s 0.221 ms is the backend recording 43
level kicks (about 5 us a kick on the host: `mip_chain_gpu`,
`src/pvr/backend.rs:6241`, one `record_mip_level` a level, `:6268-6269`).

### perf (`GM2_PERF=1`): not run here

The machine that wrote this note has `kernel.perf_event_paranoid` 4, and the
run's process ended at once (`logs/powervr/0.rc` 255) with perf's
`Failure to open event 'cpu-clock:u' on PMU 'software'` and no counted frame.
The per-function split it would give is of the 0.44 ms above, under 4% of
the board's frame (below), so it ranks nothing; a host with paranoid 2 or
lower runs the same command line.

### Kicks (`GM2_KICKS=1`): 52 a frame, and what each is

`kicks.py`'s summary: `frames 1..18: 8.00 draws and 52.00 kicks submitted
a frame` (frame 0, the setup's, submits 61). Every steady frame is the same:

```text
frame 5: 8 draws, 52 kicks submitted; per draw (its fb, kicks since the draw before): fb1+2 fb2+1 fb4+1 fb5+10 fb6+9 fb4+9 fb7+10 fb0+10
```

Read with glmark2's terrain (`scene-terrain.cpp:332-339`, the renderers of
`:59-173`, `scene-terrain/base-renderer.cpp:84-91` `update_mipmap`):

| kicks | what | target |
|---:|---|---|
| 1 | the window's clear of glmark2's main loop (`canvas-generic.cpp:103`), sent as a kick of its own when the first pass draws into fb 1 (`src/gl/draw.rs:2523-2531`, `settle_pending_clear`): a frame with no draw, so it gets the covering object (`src/pvr/backend.rs:8508-8518`) and, not being a swap, stores its colour and depth/stencil | window 800x600, D24S8 |
| 1 + 1 | height map, normal map (no depth) | fb 1, fb 2, 256x256 |
| 1 + 9 | terrain (depth 16), then its 800x600 chain | fb 4; the levels at 400x300 |
| 1 + 8 | bloom h, then its chain | fb 5 256x256; the levels at 128x128 |
| 1 + 8 | bloom v, then its chain | fb 6 256x256; the levels at 128x128 |
| 1 + 9 | overlay into the terrain texture (loads its colour and depth), then the terrain chain again (`overlay-renderer.cpp:72-89`) | fb 4; the levels at 400x300 |
| 1 + 9 | tilt-shift h, then its chain | fb 7 800x600; the levels at 400x300 |
| 1 | tilt-shift v into the window, submitted by the swap | window 800x600 |
| **52** | 8 passes, 43 mip levels, 1 window clear | |

The 512x512 specular map's chain is made once in setup (`scene-terrain.cpp:300`;
the log's `the GPU made levels 1..=9 of the 10-level chain of a 512x512
texture`), not per frame. The board's 52.7 kicks a frame (`ce3354ac`: 5802
kicks over 110 frames) counts the setup's kicks in too.

The window clear is dead: tilt-shift v clears the window again before it
draws (`texture-renderer.cpp:57`), and nothing reads the window between the
two.

## The five parts of the frame

| part | ms a frame | from |
|---|---:|---|
| CPU time in GL calls | about 2 to 3 | host 0.440 ms; the board runs the draw steps about 6 times slower (0.25 ms a frame at `ce3354ac` against the host's 0.040), so 0.44 x 5 to 6 |
| glmark2's own CPU time | about 1.2 | the board's frame less its GL time (83.06 - 81.9 at `6a7021ec`); host 0.289 ms |
| logging | 0 | no line in a counted frame on the host; on the board the one line on the frame path is the re-post's, rate-limited to the first 8 and every 256th (`driver/rust/src/gpu/pvr/render.rs:2371`) |
| CPU waits on the GPU, from kick to kick | about 57 to 59 | 52 to 52.7 kicks at about 1.1 ms (`ce3354ac`: "kicks completing 1.11 ms apart and every wait about 1 ms"; after it, "the frame is still waits of about 1 ms a kick") |
| the once-a-frame 20 ms fence | about 20 | `ce3354ac`: "every frame now has one frame fence that does not move for 20 ms until the render service re-posts the kick" |
| **sum** | **about 80 to 83** | the board: 83.06 ms (`6a7021ec`), 83.08 ms (`ce3354ac`) |
| GPU time (TA or 3D busy) | taken from the board record, under the waits | the HWPerf slice `tools/cts/log/2026-12-23-am62p-glmark2-b593a1dd-hwperf` (the host estimate, from gl_test case 216's mip chains, is not the frame's GPU busy time) |

The GPU time is not added: it runs while the CPU waits. The kicks are the
waits: the CPU is never more than four kicks ahead of the GPU, so the kick
rate is the frame rate.

### CPU waits on the GPU, by call site

Each backend wait is `Backend::wait_fence` (`src/pvr/backend.rs:2327`): it
returns at once when the fence is complete, else the OSAL's `z_wait`
(`src/osal/zephyr.c:636`) -> `pvr_render_wait` (`driver/src/pvr_render.c:778`,
named "frame fence" in the log) -> `wait_for`
(`driver/rust/src/gpu/pvr/render.rs:2327`). On the host every fence is
complete, so the host counts no wait (`Backend::waits` stays 0); the table
says where terrain's frame meets one on the board, from the code.

| call site | per frame | met on the board |
|---|---:|---|
| the frame set: kick N is recorded into set N mod 4 and waits for kick N - 4 (`src/pvr/backend.rs:5288-5291`, `PVR_BACKEND_FRAME_SETS` = 4 at `:271`) | 52 (one a kick) | nearly every kick: the GPU retires a kick every ~1.1 ms and the CPU records one in tens of us |
| the swap: `eglSwapBuffers` -> `finish_previous` (`src/gl/egl.rs:2413`) -> `wait_fence(last_fence - 1)` (`src/pvr/backend.rs:9174-9190`) | 1 | usually already complete (the frame-set waits drained the queue to 3) |
| the render service: "HWRT member in flight" (`render.rs:752`), "HWRT pair recycle" (`render.rs:790`), "geometry UFO ring throttle" (`render.rs:1397`) | 0 | not met: four members a size (`HWRT_MEMBERS`, `render.rs:85`) and the frame sets cap the kicks in flight at 4; terrain's 4 sizes take 8 of the 16 pairs; 16 UFO slots (`render.rs:54`). Before `ce3354ac` the first was met at every mip kick (999 us a submit) |
| `glGenerateMipmap` | 0 | the default chain (`MipChain::Whole`, `src/gl/texture.rs:4280-4289`) waits for nothing; with `Backend::mip_cpu_tail` the prefix waits for its last kick (`src/pvr/backend.rs:6290-6293`), 5 waits a frame |
| `settle_texture` (`src/gl/texture.rs:900-920`), `pvr_return_mipmap_chain` (`src/pvr/backend.rs:6364`), staging waits | 0 | terrain's frame neither uploads nor reads back a texture |

Which wait meets the 20 ms fence is not in any record. Every backend wait is
logged as "frame fence", and the re-post line prints the fence number only
(`render.rs:2373-2380`). A wait for the kick posted last is the case the
re-post exists for: "the firmware sits on a posted kick until another command
arrives" (`driver/src/pvr_render.c:333-345`, on by default since
2026-09-24). Path B's prefix waits are exactly such waits, and they cost
15.4 ms for 4 kicks (`am62p-pvr-mipmap-kicks.md`, "Measured"), where four
queued kicks cost 4.6 ms. In the default frame no backend wait names the
kick posted last (the frame set waits for N - 4, the swap for N - 1 after N
is posted), so the once-a-frame stall is not explained by the code; it
needs the counter below.

### CPU loops over carve-out memory

None in the default frame: no level is read or written by the CPU, and no
texture is uploaded per frame. With `mip_cpu_tail` on, the GL core filters
levels 4.. of each 800x600 chain and 2.. of each 256x256 chain from the
carve-out, mapped Normal non-cacheable (`driver/src/pvr_fw_boot.c:587-595`):
7.87 ms a prefix call on the board (`efa0170f`), and 90,112 bytes of cache
maintenance a frame.

## What a mip-level kick pays whatever its size

`record_mip_level` (`src/pvr/backend.rs:6138-6202`) draws one quad through
`draw_one`, so every level is a frame and a kick of its own.

| fixed cost | in code | the board figure it ties to (`pvr-fence-wait.md`) |
|---|---|---|
| a render target of level 1's size for every level: a 3x2 level walks the 25 x 19 = 475 tiles of 400x300 (the 256x256 chains: 64 tiles of 128x128); only the store is clipped to the level | `d.target_w/h = hwrt.max(dst)` (`:6151-6152`), `Backend::frame_clip` (`:5228`, `:8901-8916`); one HWRT set a size (`hwrt_get`, `render.rs:703`) | the sweep: fragment phase 121 us + 0.366 us a tile, geometry 196 us + 0.030 us a tile; the clear-only frame 0.26 us a tile. 475 tiles: about 0.12 to 0.17 ms of fragment and 14 us of geometry a level |
| the background clear | `d.do_clear = true` (`:6158`), the frame's `pds_bgnd` | the clear-only 800x600 frame: 495 us, mostly per tile |
| no depth/stencil load, store or init quad | `GlesDraw::ZERO` has `ds_persist` false, so `ds_resolve` answers `NoAttachment` (`:4258-4260`) | nothing to gain: the 1.9 MB ZLS load and store of the window kick (the fence-wait verdict) are not in a mip kick |
| PDS programs re-emitted into the frame set, arenas cleaned | `frame_begin_with` (`:5292-5296`), `cache_flush` of the PDS, general and VDM arenas (`:8987-8989`) | CPU only: about 5 us a kick on the host |
| one frame set of four: waits for kick N - 4 | `:5288-5291` | the kick period below |
| the firmware round trip: GEOM + UPDATE in the geometry CCB, FENCE + 3D + UPDATE in the fragment CCB, one COMBINED_TA_3D_KICK and the doorbell, one cleanup slot | `render.rs:1427-1459`, `:1579-1584`, `:1598-1628` | a 64x64 kick posted to an idle GPU: post -> geometry fence 120-140 us, post -> fragment fence 220-230 us |
| the MMU cache invalidate, only when a mapping changed | `mmu_cache_sync` (`render.rs:1156-1161`, `mmu_gate` on) | `syncs 0` in steady scenes; 4.10 ms median when posted |
| the 1 ms poll: a wait reads the fragment UFO once a millisecond | `WAIT_POLL_US` (`render.rs:2026-2028`), the loop (`:2333-2454`), `k_busy_wait` (`driver/src/pvr_fw_boot.c:109-112`) | a wait ends on the first whole ms; the 20 us poll saved ~100 us a light frame and 1.4 ms a terrain frame (83.08 -> 81.67, `ce3354ac`) |
| the re-post at 20 ms of a fence that does not move | `render.rs:2361-2382` | once a terrain frame (`ce3354ac`); path B's waits for the last kick |

Added up for a 400x300 level on an idle GPU: about 0.2 ms of geometry and
0.12 to 0.3 ms of fragment, 0.35 to 0.5 ms. Queued, as in terrain, a kick
costs about 1.1 ms (`ce3354ac`; case 216: 40 kicks in 46.15 ms), of which
the GPU is busy about 0.19 ms (case 216: TA|3D 7.75 ms a frame) and the host
about 5 us (`submit 5 us a kick`, `ce3354ac`). With the fence read every
20 us, post to geometry done is still about 1 ms a kick (`ce3354ac`), so
neither the poll nor the CPU sets the period. The ~0.9 ms left is between
the post and the geometry fence: the firmware's take-up of a queued kick.
The code does not show what it is; the firmware's own timestamps (HWPerf,
`pvr-fence-wait.md`) would.

Two readings of case 216 cannot be told apart from its record: 40 kicks at
1.15 ms each, or 40 kicks at about 0.65 ms plus one 20 ms fence at its
`glFinish` (the wait for the kick posted last). The re-post count over the
case's frames separates them (below).

## Fix candidates, ranked

Expected milliseconds are a frame of glmark2 terrain on the AM62P, from the
figures above; they are predictions. "Pictures" is the column `am62p` of
`tools/cts/glmark2-pictures.txt`; "ES 2.0" the dEQP-GLES2 answers and the
reported strings (`tests/es2_report_guard.rs`).

1. **The once-a-frame 20 ms fence.** The board found the wait (the heavy
   kick's own GPU time; see "Open"): the re-post is a no-op and re-ringing
   did not change the frame, so the knobs below are not expected to end the
   stall. Ending it means shortening the heavy kick. The original idea: re-ring the doorbell every millisecond of a wait instead of
   every 8th (`wait_rering`), re-post earlier than 20 ms, or post a no-op
   command after a kick nothing follows.
   - Files: `driver/rust/src/gpu/pvr/render.rs` (`wait_for`, `:2356-2382`),
     `driver/src/pvr_render.c` (`pvr_render_wait_rering`,
     `pvr_render_wait_repost`, `:328-348`). Both are **#325's**.
   - Expected: up to -19 ms (83 -> about 64), if the fence is the stall the
     re-post ends. The board session can try it first with no new code but
     the knob: `pvr_render_wait_rering = true` (re-ring every 8 ms) would
     cut the stall to about 8 ms if a doorbell is enough.
   - Pictures and ES 2.0: none (the same commands, sooner).
   - **Board verdict: no win.** The glmark2 wait A/B ran arm A against arm B
     (re-ring every millisecond) and arm C (early re-post) at one commit
     (`tools/cts/log/2026-12-23-am62p-glmark2-*-ab-a`, `-ab-b`, `-ab-c`).
     `tools/cts/am62p-wait-ab-verdict.py` gives each of B and C a "loss"
     against A: terrain's frame time does not move, and the arms' pictures
     differ from A's split on the animated scenes (not yet looked into).
     Arm C removes terrain's re-posts and does not speed it up. The knobs
     stay default off.
   - Confirms it: the `render: fence N (frame fence) not moved at 20 ms,
     re-posted 1 kick(s) (M so far)` lines of the GM record (M over the
     frames run: about 1 a terrain frame now, 0 after); terrain's `FPS:`
     and the `glmark2-frame: [terrain]` line's gl and swap us; with the
     kick-times build, `pvr last completed kick per frame: ... wait`.
   - Board verdict (wait A/B, `tools/cts/log/2026-12-23-am62p-glmark2-11544520-ab-a`
     against `-ab-b`, re-ring every ms, and `-ab-c`, re-post sooner): no win.
     Terrain's frame time did not move in either arm, so neither knob
     shortens the stall, as the "Open" answer predicted. The tool's verdict
     reads loss because the picture split also differs from arm A's.
2. **Fewer renders a chain: three levels a render.** Level 1 from level 0,
   then levels l+1..l+3 from level l in one render with three colour
   targets (each the 2^j box of level l, as bilinear taps), so 4 renders an
   800x600 chain (1; 2-4; 5-7; 8-9) and 4 a 256x256 chain (1; 2-4; 5-7; 8).
   The draw already carries several targets (`GlesDraw::targets`,
   `frame_begin_with` `:5234-5239`), each with its own size and store clip
   (`:8901-8916`), and the end-of-tile programs exist for 1 to 3 targets
   (`PVR_RENDER_MAX_RT` = 3, `driver/src/pvr_render.h:57`). The rejection of
   path C in `am62p-pvr-mipmap-kicks.md` ("a new draw ABI") predates that.
   - Files: `src/pvr/backend.rs` (`mip_chain_gpu`, `record_mip_level`), a
     new internal fragment program (`tools/shaders/internal/es/`) and the
     generated `src/pvr/internal.rs` and `tests/reference/pvr_internal.rs`,
     all **#325's**.
   - Expected: 43 -> 20 mip kicks, -23 kicks x 1.1 ms = about -25 ms.
   - Pictures: at risk. A level made from one two or three levels up
     rounds once, not at each step, and on the NPOT chain's odd steps
     (75 -> 37 and after) the direct sample is not the iterated one. Levels
     4.. of terrain are 50x37 and smaller, so the change is expected within
     the column's tolerance, but only the board can say. ES 2.0: dEQP-GLES2's
     `texture.mipmap.2d.generate.*` take the GPU chain on the board for
     RGBA8; each is a threshold compare, and the whole set must be rerun.
   - Confirms it: gl_test case 216's `per frame: N kicks` (40 now: its
     four chains' 9 + 8 + 9 + 9 levels and 5 passes; 4 + 4 + 4 + 4 + 5 = 21
     after) and `mipchains: ... ms a frame` (46.15 now), its four quadrant
     probes; glmark2 terrain's `FPS:` and probes against the column.
   - **Measured 2026-11-27 on the Verdin AM62P: missed**, and the knob
     stays off. Arm A is origin/main `02a2ed23` (holds `f740f881`), arm E
     `074492c5` (the same plus `MIP_THREE_LEVELS_DEFAULT = true`).
     - Case 216: 40.00 -> 21.00 kicks and PASS, but **44.20 -> 44.20 ms**
       a frame, with TA|3D 7.80 -> 9.01 ms.
     - Case 219: c = 0.35 ms (0.90 - 0.55), not 1.1.
     - Terrain with three levels: **80.011 -> 74.189 ms** (13 -> 14 FPS),
       51.01 -> 28.01 kicks a frame, still 1 re-post a frame
       (`site=frame set`). That is -5.82 ms for 23 kicks: 0.25 ms a kick.
     - Refract: 34.915 -> 36.426 ms, with 13 -> 7 kicks; its swap wait
       rose 0.86 -> 5.05 ms.
     - Pictures: the same 27 / 6 split; terrain's mean `119 129 44` on
       both arms.
     - `verdict=done`, 0 resets and 0 GL errors on both arms.
     - glmark2 verdict lines, copied from `pvr-mip-three-levels.md` (its
       lines 618 and 620):
       arm A `02a2ed23`, terrain 80.011 ms a frame:
       `rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e9,6184003f,00258320 back_after=418s unsupported=0`;
       arm E `074492c5`, terrain 74.189 ms a frame:
       `rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e9,6184003f,00258320 back_after=416s unsupported=0`.
       Records, named as that note names them (a session build tree, not
       kept, so there is no `records/am62p/` path):
       `build/pr/three-a-02a2ed23/run-glmark2/20261127-1443-pr-three-a-glmark2-1acac1c8`
       and
       `build/pr/three-e-074492c5/run-glmark2/20261127-1459-pr-three-e-glmark2-fac00eed`.

     The prediction missed by 4.65 ms on case 216 (19c - 2 at c = 0.35).
     Terrain met 23c - 3 = 5.05 ms at the measured c, by 0.77 ms. It falls
     17.6 ms short of the 23.45 ms the 1.15 ms prior asked for, and of
     "about -25 ms" above.

     Three levels a render **missed** its prediction: terrain fell 5.82 ms
     (80.011 -> 74.189) where about 25 ms was predicted, so 17.6 to 19 ms
     short (17.63 ms against the 1.15 ms prior's 23.45 ms; case 216 missed
     by 4.65 ms), with 23 kicks gone and 0.25 ms a kick back.

     The same, one line each (Verdin AM62P, A `02a2ed23`, E `074492c5`):
     - Three levels measured: terrain A 80.011 ms, 51.01 kicks a frame; E 74.189 ms, 28.01 kicks a frame.
     - Three levels missed: terrain fell 5.82 ms, not about 25 ms; short by 17.63 ms (1.15 ms prior); case 216 missed by 4.65 ms.
     - Three levels, why (inferred, not measured): render latency, not kick count.

     The frame is **not kick-bound** (`am62p-pvr-mipmap-kicks.md`): the
     kick count is no longer the price. Inferred, not measured: what is
     left is render latency, not kick count (case 216 stays at 44.20 ms
     with the GPU busy 7.8 to 9.0 ms of it); no run isolated it.
     Case 216 spends about 35 ms a frame neither on the GPU nor in the
     kicks. The table, the commands and the record paths are in
     `pvr-mip-three-levels.md`, "Measured on the Verdin AM62P
     (2026-11-27)".
3. **Path B again, once a waited kick costs what a queued one does.** The
   code is there (`Backend::mip_cpu_tail`, off). After (1), a prefix's wait
   should cost its 4 kicks (about 4.4 ms), not 15.4. The tail must also stop
   costing 7.9 ms: today it reads the carve-out, Normal non-cacheable, at
   DRAM latency per access; a cacheable CPU view of the texture's pages for
   the tail (invalidate, filter, clean), or wide loads of the few KB into a
   local buffer before filtering.
   - Files: `src/pvr/backend.rs` (`mip_cpu_tail`, `mip_chain_gpu`), the
     tail's reads in `src/gl/texture.rs` (`mip_step_gpu_sample`), the pool's
     mapping (`driver/src/pvr_fw_boot.c:587-595`,
     `driver/rust/src/gpu/pvr/mem.rs`): **#325's** (backend, mem.rs) and
     **#301's** (src/pvr).
   - Expected: 43 -> 11 mip kicks (the 800x600 chains' levels 1-3, the
     256x256 chains' level 1), -32 kicks x 1.1 ms = about -35 ms, less the
     five tails (under 10 KB each). Measured today: +40 ms (83 -> 124), the
     waits for the last kick and the uncached tail. So only after (1).
   - Pictures: the tail is the GPU's sample on the CPU (the probes and the
     mean were the same, `efa0170f`). ES 2.0: the dEQP-GLES2 generate
     cases go through the tail on the board; rerun them.
   - Confirms it: case 216 with the tail on: 15 kicks a frame and ms a
     frame under 46.15 (82.95 now); the measurement build's per-prefix time
     (15.39 ms now) near 4.4 and the tail's (7.87 ms now) under 1.
4. **One submit for a chain (experiment first).** The ~0.9 ms was found to
   be a queued kick waiting for the kick before it, plus fixed hand-offs
   between the lanes' tasks (see "Open"), not a take-up of each KCCB
   command; so this is expected to move only the CPU's post. If a
   two-renders-one-command timing still shows a take-up per command,
   posting a chain's renders behind one command amortises it. It needs the
   renders of one size to reuse HWRT members in order (a geometry fence on
   the fragment UFO of the render that last used the member), a change in
   `render.rs` `submit` (**#325's**; **#301** for the partial-render words
   in it).
   - The experiment that decides it, no product code: a gl_test case that
     posts two renders back to back against one, with the kick times on;
     post -> geometry fence of the second against the first.
   - Expected: between 0 (the price is a render's) and about -40 ms (43
     level kicks down to one take-up a chain).
   - Pictures and ES 2.0: none (the same renders).
   - Confirms it: the `pvr last completed kick per frame` line's
     `kick->geom` and `frag->frag`, case 216's ms a frame.
5. **The window's dead clear kick.** Keep a framebuffer's full pending
   clear pending across a bind to another framebuffer (it is emitted only
   when the framebuffer is drawn into, read, copied from, or swapped), and
   drop it when a later full clear of the same buffers replaces it.
   - Files: `src/gl/draw.rs` (`settle_pending_clear`, `:2523-2540`, and its
     callers), **#325's** and **#310's**.
   - Expected: 52 -> 51 kicks, -1.1 to -1.8 ms (an 800x600 kick that also
     stores the window's depth/stencil); every glmark2 scene that clears the
     window and then renders into a framebuffer first gains the same.
   - Pictures: none if every reader still emits it first: the read paths do
     today (`src/gl/framebuffer.rs:1741`, `:2926`, `:3642`); the swap, and
     the sampling of a texture attached to a framebuffer whose clear is
     pending, would need the same. ES 2.0: the clear
     is deferred, not dropped, for any read; dEQP-GLES2's clear and
     read-back cases are the check.
   - Confirms it: the host's `kicks.py` (52 -> 51); the board's terrain
     `FPS:` and its probes.
6. **Each level's own render area.** Walk only the level's tiles (a TE/ISP
   screen region smaller than the HWRT's), keeping one HWRT set a chain:
   13,849 tiles a frame of mip kicks -> 2,158.
   - Files: `src/pvr/backend.rs` (`record_mip_level` `:6150-6152`, the
     frame's TE and ISP size in `flush`), **#325's**.
   - Expected: about -3 ms of GPU time a frame (11,691 tiles x 0.26 us);
     the frame gains only the part in series with the kick's take-up,
     0 to -3 ms. A HWRT set per level size instead would bring back the
     pair recycling (3.7 s a frame on 2026-10-16, `record_mip_level`'s doc).
   - Pictures: none (the tiles past the level store nothing today). ES 2.0:
     none.
   - Confirms it: case 216's `TA busy`, `3D busy` and `TA|3D` a frame (7.75
     ms now) down, then its ms a frame.
7. **The 20 us poll or an interrupt instead of the 1 ms poll.** The waits
   are the GPU's own kick times, so a faster wake-up gains only the poll
   granularity at the end of each wait. Measured already for terrain: 83.08 -> 81.67 ms with the 20 us poll (`ce3354ac`);
   an interrupt gains at most that, and lets the CPU sleep.
   - Files: `render.rs` (`WAIT_POLL_US`, feature `pvr-fine-wait`),
     `driver/src/pvr_bringup.c` for the interrupt (`pvr-fence-wait.md`,
     "What (b) needs"), **#325's** (render.rs).
   - Expected: -1.4 ms. Pictures and ES 2.0: none.
   - Confirms it: terrain's ms a frame, `pvr last completed kick per frame:
     ... wait` bounded within 20 us.
   - Board verdict (wait A/B, `tools/cts/log/2026-12-23-am62p-glmark2-11544520-ab-a`
     against `-ab-d`, interrupt wait): no win. Terrain's frame time did not
     move, so the interrupt gains nothing measurable; the tool's verdict
     reads loss because the picture split differs from arm A's. The
     interrupt wait stays default off.
8. **The transfer queue (path A).** One TQ job a level, or one submit for
   the chain. Unknown whether a transfer job costs less than a render's
   ~1.1 ms, and the most code: a transfer context, its CCB and programs, a
   fence each way (`am62p-pvr-mipmap-kicks.md`, "The paths").
   - Files: `driver/rust/src/gpu/pvr/**`, `driver/src/pvr_render.*`,
     `driver/src/pvr_usc_eot_blob.h`, `src/pvr/backend.rs`: all **#325's**.
   - Expected: unknown until one TQ blit is timed against a kick.
   - Decision rule, written 2026-12-17 before the board run, in
     `pvr-tq-mipmap.md`, "The go/no-go rule for the board run": gl_test
     case 252 `tqprobe` prints one line,
     `tq-probe: render_us=<median> tq_us=<median> n=<N>
     verdict=<PASS|FAIL>`. With rho = tq_us / render_us, terrain's 43 mip
     kicks a frame and the measured marginal price c of a kick (case 219;
     its value is in item 2's measurement above), the whole prize is
     P = 43 x c a frame and the predicted saving is
     G = P x (1 - rho). **Go** at rho <= 0.5 (G is half of P or more);
     **no-go** at rho > 2/3 (G is a third of P or less); between, no-go for now,
     revisited only by a later record that moves c, never by rerunning the
     case. A FAIL line, `tq_us=none` or n < 20 gives no verdict. The
     verdict's slice is
     `tools/cts/log/<date>-am62p-gltest-<sha8>-tq/`.
   - **Board verdict: go.** The slice
     `tools/cts/log/2026-12-24-am62p-gltest-fa3e101e-tqbody/` timed a real
     `TQ_3D` blit body against a render kick, and `am62p-tq-verdict.py`
     reads it as `go: rho <= 0.5`: the TQ job costs well under half a
     render kick, so the predicted saving is above the rule's go line.
     The earlier slice `2026-12-20-am62p-gltest-8955c2da-tq` had no real
     TQ body and decided nothing.
   - **Built and measured on the whole chain: faster.** The knob
     `CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP` puts the mip chain on the TQ.
     With it on, glmark2 terrain and refract are faster, and the pictures
     and the dEQP-GLES2 generate cases do not change (the slices are under
     "Before and after the transfer-queue default"). It is on by default on
     the AM62P.
   - Confirms it: the TQ job's post -> fence time against `kick->frag`.

Not candidates:

- **No depth/stencil load or store for mip kicks**: already so (above).
- **Logging**: nothing on the frame path to cut.
- **The CPU's GL work**: 2 to 3 ms a frame on the board, under 4% of it.

## Counters a board run needs

- **The re-post rate.** The GM record already has the re-post lines with
  their running count (`render.rs:2371-2381`): the count at the end over
  the frames run gives re-posts a frame. To know which wait meets it, the
  line needs the backend's call site (frame set, swap, finish) and the last
  posted fence beside the waited one: a change to `wait_fence`'s callers
  or to the OSAL's wait name (`pvr_render.c:783`), library and driver code,
  so not built here.
- **gl_test case 216's re-posts**: the case prints its kicks a frame and the
  TA/3D counters; the delta of `pvr_render_fl_counters` word 6 (`reposts`,
  `render.rs:2237-2249`) over its 20 frames would tell the two readings of
  its 46 ms apart (`driver/tools/pvrlab/gl_test.c`, case 216).
- **Kicks a frame in the glmark2 image**: the board's 52.7 came from the
  kick-times build; a `glmark2-frame:` field with `pvr_backend_counters`'
  kicks and waits a scene would give kicks and waits a frame in every GM
  record (`driver/samples/zephyr/glmark2/src/main.cpp`).

## Board records

### Before and after the two terrain fixes

Item `am62p-terrain-before-after` (2026-12-30) ran glmark2 on the Verdin
AM62P at each fix's parent commit and at the fix's commit. Each slice holds
the commit, the `board.sh` verdict line and the records path (`slice.txt`)
and terrain's frame time (`cases.tsv`; the `glmark2-frame: [terrain]` line
of `GM.console.txt` splits it into gl and swap).

**20 us fence poll (`1e67474f`).**

- Before, the parent:
  `tools/cts/log/2026-12-30-am62p-glmark2-8aaf8b9e-terrain-p0/`
- After, the fix:
  `tools/cts/log/2026-12-30-am62p-glmark2-1e67474f-terrain-p1/`
- Cause removed: `wait_for_knobs` (under `wait_for`,
  `driver/rust/src/gpu/pvr/render.rs`) read the fence once a millisecond, so
  a wait ended on a whole millisecond. It now reads it every `WAIT_POLL_US`,
  20 us with `CONFIG_YAKOGL_DRV_GPU_PVR_FINE_WAIT`
  (`driver/zephyr/Kconfig`), which this commit turned on for the AM62P.
- The pair shows a gain: terrain's frame is shorter after the fix, in gl and
  in swap, where the fence waits are. The kicks a frame do not change.

**Dead window clear dropped (`4255adf1`).**

- Before, the parent:
  `tools/cts/log/2026-12-30-am62p-glmark2-6efed23e-terrain-c0/`
- After, the fix:
  `tools/cts/log/2026-12-30-am62p-glmark2-4255adf1-terrain-c1/`
- Cause removed: `settle_pending_clear` (`src/gl/draw.rs`) sent the window's
  full clear out as a kick of its own when glmark2 bound an FBO, and the
  scene overwrote it before anyone read it. `park_pending_clear` (same file)
  now keeps the clear on its framebuffer, and the window's draw carries it.
- The pair shows a gain: terrain's frame is shorter after the fix, with one
  kick a frame fewer, in gl; swap does not change.

Each arm is one run. Both gains are larger than the run-to-run spread (about
1 ms, `pvr-rering-knob.md`).

### Before and after the transfer-queue default

Item `am62p-tq-default-board-2` ran one origin/main commit, `936bf8a2`, on the
Verdin AM62P with `CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP` switched off (before)
and as the tree configures it, on (after), with glmark2 twice in each arm.

- Before, the option off:
  `tools/cts/log/2027-01-01-am62p-glmark2-936bf8a2-tqoff/` and
  `tools/cts/log/2027-01-01-am62p-glmark2-936bf8a2-tqoff-rerun/`
- After, the default:
  `tools/cts/log/2027-01-01-am62p-glmark2-936bf8a2/` and
  `tools/cts/log/2027-01-01-am62p-glmark2-936bf8a2-rerun/`
- Cause removed: one render kick a mip level becomes transfer-queue blits
  behind one kick a chain.
- Terrain's and refract's frames are shorter with the default, in both pairs,
  with fewer render kicks a frame. The `ideas` scene and `buffer` with
  `interleave=true` are very slightly longer with it in both pairs; the cause
  is not known.
- The pictures differ between the arms only where the last frame of an
  animated scene is sampled.
- dEQP-GLES2 `texture.mipmap.2d.generate.*` reads the same in both arms:
  `tools/cts/log/2027-01-01-am62p-gles2-936bf8a2-tqoff/` and
  `tools/cts/log/2027-01-01-am62p-gles2-936bf8a2/`. gl_test on the default
  passes: `tools/cts/log/2027-01-01-am62p-gltest-936bf8a2/`.
- The session's verdict is to keep the default. `driver/zephyr/Kconfig` turns
  it on for the AM62P (`SOC_AM62P54_A53`) only.

The earlier runs of the option on against off, which the default was chosen
from, are `tools/cts/log/2026-12-27-am62p-glmark2-ec2da300-tqmip-a` and `-a2`
(off), `tools/cts/log/2026-12-27-am62p-glmark2-ec2da300-tqmip-tq` and `-tq2`
(on), and `tools/cts/log/2026-12-27-am62p-gles2-ec2da300-tqmip-a` and `-tq`.

### Baseline at `7183f671` (2026-11-29, item `am62p-gm-before`)

One GM image, the `GM` row of `tools/cts/common-images.sh am62p
tools/cts/common-tree.txt build/common/am62p-7183f671 GM` (the glmark2
sample, its default 33-scene list), built from origin/main `7183f671` and
run on the Verdin AM62P with
`tools/board.sh am62p run <image> records/am62p glmark2-7183f671`
(`BOARD_BOOT=uboot-mmc`). The console went through the feed bridge
(`tools/cts/README.md`, "The console under a farm console lease"); the
relay left out the `I: render: hc dwords`, `hrt[N]` and `HWRT` register
dumps, and nothing else. No timing claim rests on `console.ts`. The record
is kept on the runner host (gitignored), as every board record is.

Commit `7183f671`, `records/am62p/20261129-0222-glmark2-7183f671-c7e9033a/`,
terrain 79.991 ms a frame:

```
board.sh am62p glmark2-7183f671 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e9,6184003f,00258320 back_after=410s unsupported=0
```

(The last eight hex digits of the directory name are the image's sha256,
not the commit. `parse.py` read the same fields from it.)

| | terrain | shadow | refract |
|---|---|---|---|
| `FPS` / `FrameTime` | 13 / **79.991 ms** | 95 / **10.582 ms** | 29 / **34.911 ms** |
| `glmark2-frame` gl / swap / frame us | 78966 / 902 / 79870 over 126 frames | 386 / 10174 / 10560 over 947 | 33972 / 859 / 34832 over 288 |
| kicks a frame (`glmark2-counters`) | **51.01** (6427 / 126) | 3.00 (2841 / 947) | 13.00 (3744 / 288) |
| waits a frame | **48.87** (6158 / 126) | 1.00 (946 / 947) | 10.99 (3165 / 288) |
| reposts, `wait_timeouts` | 126 (**1.00 a frame**), 0 | 0, 0 | 1, 0 |
| `glmark2-steps` sum | 250 us | 229 us | 22 us |

Whole run: glmark2 score 489, 33 scenes ran, 0 failed, 0 unsupported, GL
errors 0, GPU resets 0, `glmark2: PASS`.

Against the predictions (`am62p-terrain-host-after.md`, "Board values to
expect", and `am62p-board-runbook.md`, arm 1):

- **Kicks: 51.01 a frame, the 51 predicted.** The window's dead clear
  (`4255adf1`) is gone on the board as on the host (52 -> 51). The 0.7
  setup kicks the prediction allowed for (51.7, from the kick-times
  build's count) do not show in this counter: 6427 is 51 x 126 + 1.
- **Terrain 79.991 ms**, inside the 79.9 to 82.0 ms range and at its low
  end (the range with the 20 us poll). It is within 0.02 ms of arm A of
  2026-11-27 (`02a2ed23`, 80.011 ms, `pvr-mip-three-levels.md`), so main
  between the two commits did not move terrain.
- **Waits 48.87 a frame**, about 2 under the "about 51" predicted: some
  frame-set waits find their fence already complete.
- **The 20 ms fence is still once a frame**: reposts 126 over 126 frames,
  8 re-post lines printed (the first 8, as `render.rs` prints), each
  `site=frame set` with `last_posted` 3 above the waited fence. So the
  stall sits in a frame-set wait with 3 kicks posted beyond it, not in the
  swap (swap 0.90 ms, under the 1 ms predicted). This answers the second
  bullet of "Open" below for `7183f671`.
- **gl 78.97 ms a frame**, inside the 78.7 to 80.8 ms predicted.
- Shadow 10.58 ms and refract 34.91 ms: unchanged from the figures above
  (10.6 ms, 35 to 37 ms), and the same as the one-commit run at the older
  `dfabc888` ("Current state", 79.99 / 10.58 / 34.90 ms).

This is the newest board baseline for terrain, shadow and refract. Between
`7183f671` and `2c9e602f` one commit touched the PowerVR path (`src/pvr`,
`src/gl`, the PowerVR compiler, `driver/src/pvr*`,
`driver/rust/src/gpu/pvr`, the glmark2 sample): `e4f6c202`, integer
colour attachments past the four output registers. glmark2-es2 draws no
integer colour attachment, so it is not expected to move these figures
(not measured).

### Baseline at `8c02fb25` (2026-11-30, item `am62p-gm-before`)

The same GM image row, built from origin/main `8c02fb25` (the tip at the
session) with `tools/cts/cts-common.sh am62p build
build/common/am62p-8c02fb25 GM`, and run on the Verdin AM62P with
`tools/board.sh am62p run <image> records/am62p glmark2-8c02fb25`
(`BOARD_BOOT=uboot-mmc`). `board.sh` captured the console from the serial
bridge itself this time (no feed relay), so the console is whole. The
record is kept on the host that ran it (gitignored).

Commit `8c02fb25`, `records/am62p/20261130-1616-glmark2-8c02fb25-99aae3f4/`,
terrain 79.965 ms a frame:

```
board.sh am62p glmark2-8c02fb25 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e9,6184003f,00258320 back_after=420s unsupported=0
```

(`99aae3f4` is the image's sha256. `parse.py` read the same fields.)

| | terrain | shadow | refract |
|---|---|---|---|
| `FPS` / `FrameTime` | 13 / **79.965 ms** | 95 / **10.581 ms** | 29 / **34.921 ms** |
| `glmark2-frame` gl / swap / frame us | 78936 / 906 / 79844 over 126 frames | 385 / 10173 / 10559 over 947 | 33982 / 858 / 34841 over 288 |
| kicks a frame (`glmark2-counters`) | **51.01** (6427 / 126) | 3.00 (2841 / 947) | 13.00 (3744 / 288) |
| waits a frame | **48.88** (6159 / 126) | 1.00 (946 / 947) | 10.99 (3165 / 288) |
| reposts, `wait_timeouts` | 126 (**1.00 a frame**), 0 | 0, 0 | 1, 0 |
| `glmark2-steps` sum | 251 us | 229 us | 22 us |

Whole run: glmark2 score 489, 33 scenes ran, 0 failed, 0 unsupported, GL
errors 0, GPU resets 0, `glmark2: PASS`.

Against the 51-kick prediction (`am62p-terrain-host-after.md`, "Board
values to expect"): **51.01 kicks a frame, as predicted**, the same count
as at `7183f671` (6427 kicks over 126 frames; 6159 waits against 6158).
Terrain's 79.965 ms is inside the 79.9 to 82.0 ms range and 0.03 ms from
the `7183f671` run. Waits are 48.88 a frame against "about 51". The 20 ms
fence is still once a frame: 126 reposts over 126 frames, 8 re-post lines,
each `site=frame set` with `last_posted` 3 above the waited fence; the
swap is 0.91 ms. Shadow and refract are unchanged. Between `7183f671` and
`8c02fb25` three commits touched the PowerVR path (the paths listed
above): `e4f6c202` (above), `962db06b` (one-level native cube and 2D-array
copies honour `GL_TEXTURE_BASE_LEVEL`) and `2de4cefe` (a doc comment). The
figures say none of them moved a glmark2 scene.

### After at `054f9232` (2026-11-30, item `am62p-board-after`)

The same GM image row, built from origin/main `054f9232` (the tip when the
lease started) with `tools/cts/cts-common.sh am62p build
build/common/am62p-054f9232` (only its `GM` image was used), and run on the
Verdin AM62P with `tools/board.sh am62p run <image> records/am62p
glmark2-054f9232` (`BOARD_BOOT=uboot-mmc`). The console lease's MCP held the
serial bridge, so the console went through the feed bridge
(`tools/cts/README.md`, "The console under a farm console lease"), relayed
whole; no timing claim rests on `console.ts`. One hex word of one `HWRT
512x512` debug line was mistyped in the relay and corrected in the record
after the run (`RELAY-NOTE.txt` there); no figure below comes from that line.
The record is kept on the host that ran it (gitignored).

Commit `054f9232`, `records/am62p/20261130-2210-glmark2-054f9232-637c6a3c/`,
terrain 79.933 ms a frame:

```
board.sh am62p glmark2-054f9232 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e8,6184003f,00258320 back_after=424s unsupported=0
```

(`637c6a3c` is the image's sha256. `parse.py` read the same fields.)

| | terrain | shadow | refract |
|---|---|---|---|
| `FPS` / `FrameTime` | 13 / **79.933 ms** | 95 / **10.589 ms** | 29 / **34.910 ms** |
| `glmark2-frame` gl / swap / frame us | 78909 / 902 / 79811 over 126 frames | 385 / 10180 / 10567 over 947 | 33972 / 858 / 34831 over 288 |
| kicks a frame (`glmark2-counters`) | **51.01** (6427 / 126) | 3.00 (2841 / 947) | 13.00 (3744 / 288) |
| waits a frame | **48.87** (6158 / 126) | 1.00 (946 / 947) | 10.99 (3165 / 288) |
| reposts, `wait_timeouts` | 126 (**1.00 a frame**), 0 | 0, 0 | 1, 0 |
| `glmark2-steps` sum | 251 us | 229 us | 22 us |

Whole run: glmark2 score 488, 33 scenes ran, 0 failed, 0 unsupported, GL
errors 0, GPU resets 0, `glmark2: PASS`. The record's second word is
`fc3f01e8` against `fc3f01e9` at the baselines, with the score 488 against
489.

**Which fixes the image holds.** Every PowerVR and GL fix of plan #329 that
changes terrain on the AM62P by default was already on main at both
baselines: the window's dead clear (`4255adf1`, 52 -> 51 kicks) and the 20 us
fence poll by default (`1e67474f`). Three levels a render (`f740f881`) is on
main but off by default (`MIP_THREE_LEVELS_DEFAULT = false`,
`src/pvr/backend.rs`), as is the tail route (`Backend::mip_cpu_tail`). E1 and
chain submit are not on main. Between `8c02fb25` and `054f9232` the commits
on the PowerVR path are ES 3.0 work (`ad99d0d2`, `9931b635`, the hidden
`042f953f` probe option, default none, and two comment or doc commits).
glmark2-es2 uses none of them. So this "after" image is the baseline's set
of terrain fixes on a newer main, not a new terrain fix.

**Measured gain: none against the baselines, and none expected.** Terrain
79.933 ms against 79.965 ms (`8c02fb25`) and 79.991 ms (`7183f671`): -0.03
and -0.06 ms, inside the run-to-run spread (about 1 ms, `pvr-rering-knob.md`).
The counters are the same to the unit: 6427 kicks and 6158 waits over 126
frames (6159 at `8c02fb25`), 126 reposts. Shadow (10.589 ms) and refract
(34.910 ms) did not move either. These runs all hold both terrain fixes, so
they do not measure the plan's gain on the AM62P. "Before and after the two
terrain fixes", at the top of "Board records", does.

**Measured cause of what is left.** The frame is still 51 kicks, 43 of them
the five mipmap chains' level kicks (candidate 2 above: 43 mip kicks), and
one 20 ms fence a frame: all 126 re-posts are `site=frame set` with
`last_posted` 3 above the waited fence (8 lines printed, as at both
baselines). The CPU's GL work stays at 251 us of timed steps; `gl` is
78.9 ms because the GL calls wait on the GPU (48.87 waits a frame). Three
levels a render took 23 kicks off but gave only 5.82 ms (0.25 ms a kick,
`pvr-mip-three-levels.md`), so the price is render latency, not kick count;
what the firmware does in the ~0.9 ms between a queued kick's post and its
geometry fence is still not measured (the HWPerf arm, item
`am62p-hwperf-board`).

**HWPerf split of a mip kick (item `am62p-hwperf-board2`, 2026-12-03,
origin/main `f47c42e55`, gl_test case 216; full record in `pvr-hwperf.md`,
"Board run with the fixed reader").** Knob off:
`board.sh am62p zephyr rc=4 verdict=no_linux boot=uboot-mmc row boot_verdict=no_linux result=none resets=0 record=absent back_after=426s`
(the case ran to `gl_test: OK (rc=0)`. `no_linux` comes from the console capture
stalling during the Linux boot afterwards), `records/am62p/hw2-A1/20261203-0541-zephyr-14d4596a/`,
**44.20 ms** a frame. Knob on:
`board.sh am62p zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=65s`,
`records/am62p/hw2-H1/20261203-0548-zephyr-9ea7458d/`, **50.05 ms**. The knob
costs 5.85 ms a frame (0.146 ms a kick). Both runs have 40.00 kicks and 0
reposts. The measured drain has **tasks=1600** (800 TA, 800 3D = the kicks),
`fw_drops=0`, `err=None`. Per kick, GPU time is TA **80.3 us** and 3D
**246.1 us** (at 320 ns a tick), 0.33 ms of the 1.105 ms knob-off kick (30 %).
Inside a chain, kicks start every ~0.47 ms, of which ~0.3 ms is GPU idle
at the TA-to-3D and 3D-to-next-TA hand-offs. The rest falls between groups of
kicks with the GPU idle. So the per-kick price is **mostly the wait before
start, not GPU time**. Kick-to-start from each kick's own post is still not
measured: the 8-slot post ring joined only the last 8 kicks (`ref_n=16` of
1600). CR_TIMER at 800 MHz / 256 is confirmed against the ARM timer (wall
50026 us against 50.05 ms). The HWPerf packet stamp spans 0.907 of the timed
stretch, so its unit stays open.

**HWPerf split with every kick joined to its own post (item
`am62p-hwperf-board3`, 2026-12-03, origin/main `f1792efde` with
`pvr-hwperf-k2s-wire` and `pvr-hwperf-ring-depth`, gl_test case 216; full
record and the per-kick table in `pvr-hwperf.md`, "Board run with every kick
joined").** Knob off:
`board.sh am62p zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=69s`,
`records/am62p/hw3-A1/20261203-1225-zephyr-91025a04/`, **44.15 ms** a frame.
Knob on:
`board.sh am62p zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=83s`,
`records/am62p/hw3-H1/20261203-1227-zephyr-1aa65e06/`, **50.00 ms** (the knob
costs 5.85 ms, as before). Both have 40.00 kicks, 0 reposts, PASS. All 20
per-frame drains read `source=own-kick ref_n=80 fb_n=0 neg_n=0`, `fw_drops=0`,
`err=None`: 1600 of 1600 tasks are timed from their own kick's post. Per kick:
GPU TA **80.2 us** and 3D **246.5 us**. Post to TA start is **129 us** on an
idle GPU (the frame's first kick, every frame) and 0.5 to 1.4 ms for a queued
kick (mean 1.10 ms). TA end to 3D start is **155 us** on every kick whose 3D
lane is free (13 of the 16 printed positions). A small level kick runs TA
55 us + 3D 60 to 100 us. The queue holds 1.55 kicks on average and does not
grow along a chain. Split of the 1.25 ms (knob on) kick: GPU execution
0.33 ms (26 %), firmware latency about 0.37 ms (30 %: the 155 us hand-off,
the next TA's take-up, 129 us on an idle GPU), and **at least 0.56 ms (45 %)
CPU time between posts**. That last share is a bound: the log has post to
start but not post to post. So of the price of a mip kick, the CPU side
(submission and what the backend does between two level kicks) is the largest
part, then the firmware's fixed hand-offs, then the GPU. Fewer renders a
chain (candidate 2) removes all three parts for each kick it saves. One
submit for a chain (candidate 4) can move only the CPU part. Terrain itself
was not run with HWPerf.

## Open

Both questions are answered by the HWPerf drain of terrain's first frames
on the board, in two slices: `tools/cts/log/2026-12-23-am62p-glmark2-b593a1dd-hwperf`
(defaults) and `tools/cts/log/2026-12-23-am62p-glmark2-b593a1dd-hwperf-rering`
(`CONFIG_YAKOGL_DRV_GPU_PVR_RERING_EVERY_MS=y`). The decoded lines are in
the commit message of the commit that added them
(`git log -- tools/cts/log/2026-12-23-am62p-glmark2-b593a1dd-hwperf`).
Neither slice is a gl_test run. The transfer-queue timing (candidate 8) is
answered elsewhere: the real TQ_3D blit, timed against a render kick, has a
go verdict in the gl_test slice
`tools/cts/log/2026-12-24-am62p-gltest-fa3e101e-tqbody` (see item 8 of
'Fix candidates, ranked' and `docs/notes/pvr-tq-mipmap.md`). The whole chain
on the transfer queue has been measured too, is faster, and is the default
on the AM62P ("Before and after the transfer-queue default"). Open is
candidate 4, one submit for a chain: no board run has timed two renders
behind one command, and the analysis below says it can move only the CPU's
post.

### What the firmware does between a queued kick's post and its geometry fence

Nothing of its own: the kick is waiting for the kick before it. A queued
kick's geometry (TA) task starts only after the previous kick's TA has
ended, and its fragment (3D) task only after the previous 3D has ended. In
the drained frames most slow TA kicks spent their post-to-start time
waiting for the previous TA, with the TA lane free for a small part of it.
The mip kicks run strictly one after another: a TA starts a fixed hand-off
after the previous kick's 3D ends, a 3D starts a fixed hand-off after its
own TA ends, and the two hand-offs plus the two tasks make a kick's
period. The post-to-start time of a queued kick therefore grows with the
depth of the queue ahead of it (the CPU posts up to four kicks ahead), and
is not a cost the firmware adds per command. An idle kick has no queue
ahead and pays only the hand-offs, which is why it is short. The same
timings are seen with the doorbell re-rung every millisecond, so a missed
doorbell is not the cause.

Consequence for the candidates: the price of a kick is the sum of its own
task times and the two fixed hand-offs, in series with the kick before it.
Posting a chain behind one command (candidate 4) does not remove the
hand-offs, because they are between the lanes' tasks, not between KCCB
commands; it can move only the CPU's post.

### Why the once-a-frame frame fence is met only after the re-post

Neither cause the study named (a fence the firmware does not see, a kick
that was never posted). The fence waited on is the frame's heavy kick: its
TA and 3D together are the long GPU time of the frame, longer than the
re-post interval. The re-post lands while that kick's 3D is still running
and changes nothing: the 3D ends at its own time and the next kick starts
a short hand-off later. The kick that `last_posted` names (the waited fence
plus three) is queued behind the heavy TA, not unseen by the firmware.
The re-post is a no-op; the waited kick is long. Re-ringing the doorbell
every millisecond gives the same frame time and the same one re-post a
frame, with only more failed fence checks on the heavy 3D.

Consequence: the stall is the heavy kick's own GPU time, not a lost
doorbell, so no re-ring or earlier re-post can end it.

### What stays open

Answered since the first draft of this section:

- The "GPU time" row of the frame breakdown no longer carries a host
  estimate. It points to the board record,
  `tools/cts/log/2026-12-23-am62p-glmark2-b593a1dd-hwperf`. That row and
  the frame's GPU busy time are different quantities (the host estimate
  came from gl_test case 216's mip chains), so no figure is kept here.
- The transfer-queue question (candidate 8) has its verdict, **go**, from
  `tools/cts/log/2026-12-24-am62p-gltest-fa3e101e-tqbody/`; see candidate 8
  above.
- Candidates 1 (re-ring, re-post sooner) and 7 (interrupt wait) have a
  no-winner verdict from
  `tools/cts/log/2026-12-23-am62p-glmark2-11544520-ab-a`, `-ab-b`, `-ab-c`
  and `-ab-d`; see those candidates above.

Still open:

- Which pass is the heavy kick (the noise pass or the normal pass) and how
  much of it is TA and how much 3D: the drain names the fence, a draw-level
  label on the kick would name the pass.
- The HWPerf slices above drained only the first frames, and HWPerf has its
  own cost; a timeline of every frame without that overhead would decide
  the split of the frame between GPU busy time and waits.
