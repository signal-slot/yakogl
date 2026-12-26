<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: where glmark2 refract's frame goes on the PowerVR path (host and code breakdown)

Plan #518 item refract-host-breakdown, issue #1198. Written 2026-12-16 from
main `d460bdb5`; every line number below is that tree's. Host runs and code
reading only: no library or driver code changed, no board run. The board is
cited by slice directory and by the name of the line it would read, never by
its figures; the figures stay in the slices and in the notes that recorded
them. This is the breakdown `am62p-slow-terrain.md` gives terrain, for
refract: what each of its 13 kicks a frame is, where the CPU waits on the GPU
and from which call site, what the GL calls cost on the CPU, and the ranked
fix candidates.

**Result.** Refract's frame is 13 kicks: a window clear, the depth pass into
a 1600x1200 colour and depth texture, ten `glGenerateMipmap` level kicks of
that colour texture, and the main pass into the window. Two draws a frame
reach the GL core and both draw glmark2's bunny, 208,998 vertices of
`glDrawArrays(GL_TRIANGLES)`, which the back end cuts into 4 pieces each. On
the host the frame costs 0.05 ms of CPU, so the board's frame is not CPU
work: it is the CPU waiting on the GPU, about 11 waits a frame by the code's
model (10 frame-set waits and the swap's), most of them inside
`glGenerateMipmap`. Unlike terrain, refract is not ruled by kick count: the
three-levels arm cut its kicks and its frame did not fall, because its swap
wait rose (`pvr-mip-three-levels.md`, "Measured on the Verdin AM62P
(2026-11-27)"; `am62p-slow-terrain.md` candidate 2). What the GPU spends is
the work, and over half of the frame's tiles are mip-level renders walking the
800x600 area of level 1 for levels as small as 1x1. Two candidates follow from
the code: each level's own render area (16,440 of 30,300 tiles a frame), and
the window clear that goes out as a kick of its own only because refract
re-attaches the same two textures every frame (one kick and 1,900 tiles a
frame). The board's HWPerf drain of the refract scene ranks them.

## The host runs

glmark2 `22c527cb0556f3a1ac4445aaa52cc532760928d5`
(`$CONNECTED_DEPS_DIR/glmark2-src`), the harness of
`tools/hostharness/glmark2/` unchanged, through the wrapper
`tools/hostharness/am62p-refract/run.sh`. It sets
`GM2_WRITE=0 GM2_ENTRIES='^refract$' GM2_FRAMES=20` and runs, as terrain's
wrapper does:

```sh
tools/hostharness/am62p-refract/run.sh "$GLMARK2_SRC" build/am62p-refract profile
#  = GM2_PROFILE=1 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/am62p-refract/prof powervr
tools/hostharness/am62p-refract/run.sh "$GLMARK2_SRC" build/am62p-refract perf
#  = GM2_PERF=1 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/am62p-refract/perf powervr
tools/hostharness/am62p-refract/run.sh "$GLMARK2_SRC" build/am62p-refract kicks
#  = GM2_KICKS=1 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/am62p-refract/kicks powervr
#    then tools/hostharness/am62p-terrain/kicks.py build/am62p-refract/kicks/logs/powervr/0.log
```

`kicks.py` is terrain's, used by path: it cuts the frames at the draw into
fb 0, and refract's frame also ends there (its main pass is its last draw).
Without a run name the wrapper runs all three.

### Profile (`GM2_PROFILE=1`): the CPU's GL calls

`profile-powervr.md`, 19 counted frames (frames 2 to 20):

> 19 counted frames: 0.050 ms wall, 0.050 ms cpu a frame; in GL and EGL
> calls 0.032 ms (65%), in glmark2 itself 0.017 ms.

```text
gm2: scene-end [refract] <default>: ok frames=20 draws=40 refused=0 gl_errors=0 incomplete_draws=0
gm2: gl-frames swaps=20 counted=19 wall_ns=945517 cpu_ns=945514 gl_wall_ns=616918 gpu_jobs=0 gpu_ns=0
gm2: draw-steps counted=19 scopes=38 untimed=0 ns=7022,2287,3000,5404,1564,0,0,0,0,0,0,0
```

| entry point | calls a frame | wall ms a frame | share of GL wall |
|---|---:|---:|---:|
| `glDrawArrays` | 2.0 | 0.014 | 44.5% |
| `glGenerateMipmap` | 1.0 | 0.014 | 43.7% |
| `glFramebufferTexture2D` | 2.0 | 0.002 | 5.2% |
| `glUniformMatrix4fv` | 5.0 | 0.000 | 0.9% |
| `eglSwapBuffers` | 1.0 | 0.000 | 0.8% |
| the other 16 (`glBindTexture`, `glClear`, `glBindBuffer`, the attribute calls, ...) | 43.3 | 0.002 | 4.9% |

The draw steps (`src/core/draw_steps.rs`): 2.0 draws a frame, 0.51 us a draw
(`GlProgram` 0.19, `GlUniforms` 0.06, `GlAttribs` 0.08, `GlTextures` 0.14,
`GlState` 0.04). `glGenerateMipmap`'s 0.014 ms is the back end recording the
ten level kicks (`mip_chain_gpu`, `src/pvr/backend.rs:8672`), about 1.4 us a
level on the host. `glFramebufferTexture2D`'s share is the window clear's
emission (below). Setup and the first frame cost 16.8 ms of GL time on the
host, 7.6 ms of it the first `glGenerateMipmap` (the chain's storage laid out
once, `grow_npot_chain`, `src/gl/texture.rs:4990-5000`); none of that is in
a counted frame. The host's times vary with the machine; read the shares.

### perf (`GM2_PERF=1`): not run here

The machine that wrote this note has `kernel.perf_event_paranoid` 4, as the
machine that wrote the terrain note had, so perf cannot sample the run. The
per-function split it would give is of the 0.032 ms above: it ranks nothing
on a frame the board spends waiting. A host with paranoid 2 or lower runs
the same command line.

### Kicks (`GM2_KICKS=1`): 13 a frame, and what each is

`kicks.py`'s summary: `frames 1..18: 2.00 draws and 13.00 kicks submitted a
frame`. Every steady frame is the same:

```text
frame 5: 2 draws, 13 kicks submitted; per draw (its fb, kicks since the draw before): fb1+2 fb0+11
```

Frame 0 reads `1 draws, 0 kicks` because glmark2 prints its scene name
without a newline, so the first `gm2: draw` line of the log starts
`[refract] <default>:gm2: draw 1 ...` and `kicks.py`'s anchored pattern
skips it. It is the setup frame, which the summary leaves out anyway.

Read with glmark2's refract (`scene-refract.cpp:394-473` `RefractPrivate::draw`,
`:244-263` `DistanceRenderTarget::enable`/`disable`, the target set up at
`:177-223`), in the order the GPU runs them. "Tiles" are the back end's
16x16 count of the kick's target extent, the `tiles` of the
`glmark2-counters:` line (`src/pvr/backend.rs:11772`).

| kick | what | submitted by | target, size | load | store | tiles |
|---:|---|---|---|---|---|---:|
| 1 | the window's clear of glmark2's main loop (`canvas-generic.cpp:103`, colour and depth), parked as a full clear (`src/gl/draw.rs:3484` `parkable`) and then emitted by `enable`'s `glFramebufferTexture2D` (below) | the depth pass's first draw, which opens a frame on another target | window 800x600, RGBA8 and D24S8 | nothing: background clear | colour; depth/stencil (not the swap's frame: `isp_zlsctl_stores`, `:11504`) | 1,900 |
| 2 | the depth pass: the bunny from the light, `depth.vert`/`depth.frag`, front faces culled, in 4 pieces (`draw_dispatch` `:9099` -> `draw_chunked` `:9460`, 16-bit lists of at most 65,535 vertices, `SEQ_MAX_VERTICES` `:7796`) | the first level's `draw_one`, inside `glGenerateMipmap` | fb 1: level 0 of the colour texture, 1600x1200 RGBA8, and the depth texture, 1600x1200, held in the back end's depth buffer (X8U24) | nothing: `enable` clears colour and depth (`scene-refract.cpp:254`) | colour level 0 (7.68 MB); depth (ZLS), which kick 13 samples in place (`depth_buffer_binding`, `:6701`; `pvr-depth-sample.md`) | 7,500 |
| 3 | mip level 1, 800x600, from level 0 (one bilinear tap a texel, `PVR_INTERNAL_MIPGEN`) | the next level's `draw_one` | level 1 of the chain; render area 800x600 | nothing: background clear (`record_mip_levels`, `:8521`) | level 1 | 1,900 |
| 4-12 | mip levels 2 to 10: 400x300, 200x150, 100x75, 50x37, 25x18, 12x9, 6x4, 3x2, 1x1, each from the level above | the next level's `draw_one`; level 10 by `mip_chain_gpu`'s `flush` (`:8722`) | the level, at its power-of-two pitch (`mip_chain_layout`, chain extent 2048x2048); render area 800x600 for every level, level 1's (`d.target_w = hwrt.0.max(dst0.w)`, `:8544`), the store clipped to the level | nothing: background clear | the level alone (`Backend::mip_clip`) | 9 x 1,900 |
| 13 | the main pass: the bunny, `light-refract.vert`/`.frag`, in 4 pieces, sampling the depth texture (unit 0, from the depth buffer), the colour chain (unit 1, `GL_LINEAR_MIPMAP_LINEAR`) and `nasa1` (unit 2) | `eglSwapBuffers`'s flush | window 800x600 | the window's colour that kick 1 stored (no clear of its own in this frame); depth from kick 1's cleared plane (`src/core/ds_retention.rs`) | colour; no depth/stencil (the swap drops them, `pvr_backend_surface_swapped`, `:11854`) | 1,900 |
| **13** | 2 passes, 10 mip levels, 1 window clear | | | | | **30,300** |

`glGenerateMipmap` takes the GPU chain whole (`MipChain::Whole`,
`src/gl/texture.rs:5066`): the host log says `the GPU made levels 1..=10 of
the 11-level chain of a 1600x1200 texture`. `MIP_CPU_TAIL_TEXELS` (`:8645`)
and three levels a render (`MIP_THREE_LEVELS_DEFAULT`, `:3303`) are both off,
so it is one kick a level and nothing is waited for or filtered on the CPU.
The depth texture is never resolved on the CPU: `a 1600x1200 depth texture is
sampled from its depth buffer (X8U24, stride 1600): no CPU resolve`, the
host log's line (`pvr-refract-draw.md` is the history of the resolve this
replaced).

**Why kick 1 is a kick of its own.** The main loop's full window clear is
parked when the scene binds fb 1 (`park_pending_clear`, `src/gl/draw.rs:3498`):
it could wait for the main pass and go out as that frame's background clear.
But `DistanceRenderTarget::enable` calls `glFramebufferTexture2D` twice every
frame (`scene-refract.cpp:249-252`), re-attaching the same depth and colour
textures that `setup` attached. `replace_attachment`
(`src/gl/framebuffer.rs:2064-2065`) calls `flush_parked_clear`
(`src/gl/draw.rs:3550`) on every attachment call, changed or not, so the
parked window clear goes out to the window as a clear-only frame, which the
depth pass's draw then submits. A temporary log line in
`emit_pending_clear` (not committed) showed one emission of fb 0's clear a
frame, after the frame's main-pass draw and before its depth-pass draw,
where `enable` makes those calls. The window's images can never be
a framebuffer object's attachment, so that flush protects nothing here. The
kick is not dead, as terrain's was: the main pass draws over a cleared window
without a clear of its own, so the clear's colour is read, loaded back by kick
13.

**Draws a frame.** Two GL draws become 18 back-end draws (4 + 4 pieces of
the bunny and 10 level quads) plus what the clear-only frame records. The
`draws` of the board's `glmark2-counters: [refract]` line divided by its
`frames` is above that; the clear frame's object and how the frame quads are
counted are where the rest is to be read.

## The parts of the frame

| part | from |
|---|---|
| CPU time in GL calls | host 0.032 ms a frame; the board's `glmark2-steps: [refract]` line's draw steps are a small fraction of the frame. Not a lever. |
| glmark2's own CPU time | host 0.017 ms a frame. Not a lever. |
| logging | no line in a counted frame on the host; on the board the one line on the frame path is the 20 ms re-post's, and the `reposts` of refract's counters line hardly move over the scene. |
| CPU waits on the GPU | the rest of the frame: the `glmark2-frame: [refract]` line's `gl` time is nearly all of the frame, its `swap` the remainder (every slice below). |
| GPU time | not measured for refract on the board: no slice drains HWPerf around refract's frames. It is what the frame is made of when the CPU is always four kicks behind (below). |

### CPU waits on the GPU, by call site

Every back-end wait is `Backend::wait_fence` (`src/pvr/backend.rs:2962`):
it returns at once when the fence is complete; else it counts a wait and
names its site (`osal::set_wait_site`, `OSAL_WAIT_SITE_*`,
`src/osal/osal_internal.h:155-169`) before the OSAL's wait. On the host every
fence is complete when submitted (`src/osal/linux.c:476-485`), so the host
counts no wait. The table is where refract's frame meets one on the board, from
the code, in the steady state where the GPU is behind the CPU.

Let K1 to K13 be one frame's kicks (the table above) and K13- the previous
frame's main pass. A kick is recorded into frame set N mod 4 and its
`frame_begin_with` first waits for the kick that last used that set, kick
N - 4 (`src/pvr/backend.rs:7171-7172`, `PVR_BACKEND_FRAME_SETS` = 4 at
`:277`). The swap waits for every kick but its own
(`pvr_backend_finish_previous`, `:11900-11917`, from `src/gl/egl.rs:2404`).

| frame set opened by | GL call it happens in | waits for | met on the board |
|---|---|---|---|
| K1 (window clear) | `glFramebufferTexture2D` in `enable` | K10- | no: the swap before it waited for K12- |
| K2 (depth pass) | the depth pass's `glDrawArrays` | K11- | no |
| K3 (level 1) | `glGenerateMipmap` | K12- | no |
| K4 to K12 (levels 2 to 10) | `glGenerateMipmap` | K13-, then K1 to K8 | yes: 9 waits, the GPU about four kicks behind |
| K13 (main pass) | the main pass's `glDrawArrays` | K9 | yes: 1 wait |
| the swap | `eglSwapBuffers` (`OSAL_WAIT_SITE_SWAP`) | K12 | yes: 1 wait, for the last three levels to drain |
| **sum** | | | **11 waits a frame** |

That is the code's model; the board's `glmark2-counters: [refract]` line
gives `waits` over `frames` to read it against, and it fits it in every
slice below. Not met in refract's frame: the render service's own waits
("HWRT member in flight", "HWRT pair recycle", the geometry UFO ring,
`driver/rust/src/gpu/pvr/render.rs`), since refract has two target sizes
(1600x1200; 800x600 for the window and for every level) and four kicks in
flight; `glGenerateMipmap`'s `MIP_TAIL` and `MIP_ERR` sites (the chain is
whole and nothing is refused); `settle_texture` and `pvr_return_mipmap_chain`
(`SETTLE`: nothing reads a level back on the CPU); a texture upload. The
once-a-frame 20 ms fence of terrain is not refract's: the counters line's
`reposts` hardly moves over the scene.

So ten of the eleven waits sit in `glGenerateMipmap` (nine) and in the main
pass's `glDrawArrays` (one), which is why the board reports the frame as GL
time. They are where the CPU learns that the GPU is behind; they are not
what the GPU spends. With three levels a render the kicks became 7, the
frame sets stopped filling, and the wait moved to the swap: the GL time fell
and the swap wait rose by more (`pvr-mip-three-levels.md`, "Measured on the
Verdin AM62P"). The frame is the GPU's queue, so the levers are what the GPU
does per kick, not where the CPU waits for it.

### CPU loops over carve-out memory

None in the steady frame: no level is read or written by the CPU, the depth
texture is sampled in place, and nothing is uploaded per frame.

## What the GPU is asked to do, per frame

From the table: 30,300 tiles of 16x16 a frame. The depth pass is 7,500 of
them at four times the window's pixels, glmark2's choice (`width_ =
canvas_.width() * 2`, `scene-refract.cpp:177-178`). The two window kicks are
1,900 each. The chain is 19,000: 1,900 for level 1 and 17,100 for levels 2
to 10, which need 660 between them (475 + 130 + 35 + 12 + 4 + 4 x 1). So
16,440 tiles a frame, 54% of the frame's, are tiles past a mip level's
extent: each holds the background clear and stores nothing, but the 3D
phase walks it (the cost per tile is `pvr-fence-wait.md`'s window-size
sweep, the same per-tile terms as terrain's mip kicks in
`am62p-slow-terrain.md`, "What a mip-level kick pays whatever its size").
Terrain's chains walk 400x300 or 128x128 a level; refract's walks 800x600, so
the share of empty tiles is larger here than in any terrain chain.

Each kick also pays the firmware round trip of `am62p-slow-terrain.md`
(take-up of a queued kick, geometry and fragment fences, cleanup), which the
open items of plan #518 measure with HWPerf.

## Fix candidates, ranked

Ranked by what the board has shown of refract: the three-levels arm says
that kick count alone does not move its frame and that the GPU's queue does.
"Pictures" is the column `am62p` of `tools/cts/glmark2-pictures.txt`; "ES 2.0"
the dEQP-GLES2 answers. No milliseconds are predicted here: a candidate's gain
is read from the board lines named under it.

1. **Each mip level's own render area.** Walk only the level's tiles (a
   TE/ISP screen region of the level's size inside level 1's HWRT), keeping
   one HWRT set for the chain, so no pair recycling comes back
   (`record_mip_level`'s doc, `src/pvr/backend.rs:8487-8508`). This is
   terrain's candidate 6; for refract it is the largest piece of GPU work the
   code can remove: 30,300 -> 13,860 tiles a frame (levels 2 to 10: 17,100
   -> 660).
   - Files: `src/pvr/backend.rs` (`record_mip_levels` `:8541-8545`, the
     frame's TE and ISP extent in `flush` `:11135`); if the region needs the
     kick's screen words, `driver/rust/src/gpu/pvr/render.rs`, which plan #250
     works in: order it after #250's open item.
   - Pictures and ES 2.0: none expected (the tiles cut store nothing today).
     The `texture.mipmap.2d.generate.*` cases of dEQP-GLES2 still rerun,
     since the chain's kicks change.
   - Confirms it: the refract scene's HWPerf drain (3D time a frame, before
     and after; plan #518's glmark2 HWPerf item), the `glmark2-frame:
     [refract]` line's `gl` and `swap` and refract's `FrameTime`. The
     counters' `tiles` counts the target's extent (`:11772`), so it moves
     only if the change shrinks `target_w`/`target_h` rather than the
     screen region alone. Terrain gains with it (its candidate 6), and so
     would three levels a render (candidate 3 below).
2. **No clear-only kick for an unchanged attachment.** `replace_attachment`
   flushes the parked clear only when the call changes the attachment
   (another type, name, level or layer) and the parked clear's framebuffer
   shares an image with it, or is the bound framebuffer; the window's
   parked clear then waits for the main pass and goes out as its background
   clear. 13 -> 12 kicks and 30,300 -> 28,400 tiles a frame; kick 13 no
   longer loads the window's colour, and the 800x600 colour and depth stores
   of kick 1 are gone.
   - Files: `src/gl/framebuffer.rs` (`replace_attachment`, `:2064-2065`),
     `src/gl/draw.rs` (`flush_parked_clear`, `:3550`; `park_pending_clear`
     `:3498`). GL core, no back-end change. glmark2 shadow's `enable`
     re-attaches its depth texture every frame too
     (`scene-shadow.cpp:146`).
   - Pictures: none expected: the clear is the same, one frame later in the
     command stream and before any read of the window. ES 2.0:
     dEQP-GLES2's `fbo.render.*` (the recreate and rebind cases that
     `replace_attachment`'s comment names) and the clear cases.
   - Confirms it, on the host first: `run.sh ... kicks` gives `fb1+1 fb0+11`
     and 12 kicks a frame. On the board: the counters' `kicks` and `tiles`
     over `frames`, refract's `FrameTime`, the probes against the column.
3. **Fewer chain renders once each walks its own tiles.** Three levels a
   render (`MIP_THREE_LEVELS_DEFAULT`, `pvr-mip-three-levels.md`) missed for
   refract on its own: 10 -> 4 level renders, but each three-target render
   still walks 800x600 and shades more, and the frame waited at the swap
   instead. After candidate 1 the renders of levels 2 to 10 walk 475 tiles
   at most, so the extra shading is over a fraction of the tiles. The
   transfer queue (path A, `am62p-slow-terrain.md` candidate 8) is the
   other way to fewer renders; plan #518's TQ probe decides whether a
   transfer job costs less than a render.
   - Files: `src/pvr/backend.rs` (`mip_chain_gpu` `:8672`,
     `MIP_THREE_LEVELS_DEFAULT` `:3303`), a knob flip, no new code; the TQ
     path is the TQ items' (`driver/rust/src/gpu/pvr/**`,
     `driver/src/pvr_render.*`).
   - Pictures: at risk, as `pvr-mip-three-levels.md` records for the
     three-level chain (a level made from one two or three levels up). ES
     2.0: the `texture.mipmap.2d.generate.*` cases rerun.
   - Confirms it: the same arm A against arm B as the three-levels session,
     with candidate 1 in both arms: the `glmark2-frame: [refract]` line's
     `swap` must not rise by more than its `gl` falls.
4. **The wait itself: an interrupt or a finer poll** (terrain's candidate 7).
   Ten of refract's eleven waits are frame-set waits with three kicks still
   queued, so the GPU stays fed while the CPU sleeps and a later wake-up costs
   the frame nothing. Only a wait after which the GPU's queue runs dry can
   lose time: the swap's, when kick 13 finishes before the poll notices
   kick 12. Low for refract.
   - Files: `driver/rust/src/gpu/pvr/render.rs` (`WAIT_POLL_US`, `:2214-2217`;
     `wait_for`, `:2518`), the interrupt in `driver/src/pvr_bringup.c`
     (`pvr-fence-wait.md`, "What (b) needs"). Plan #518's interrupt item.
   - Pictures and ES 2.0: none.
   - Confirms it: the arm A against arm B glmark2 session of plan #518:
     refract's `FrameTime` and the `swap` of its frame line.

Not candidates:

- **The 20 ms re-post** (terrain's candidate 1): refract does not meet it
  (`reposts` in the counters line).
- **The CPU's GL work and the bunny's pieces**: a small fraction of the frame;
  the 4-way cut of each bunny draw is CPU recording only, and the GPU walks
  the same vertices either way.
- **The depth texture**: sampled in place, no resolve and no copy
  (`pvr-depth-sample.md`).
- **The depth pass's size**: 1600x1200 is glmark2's (twice the canvas), not
  the driver's.
- **Logging**: nothing on the frame path to cut.

## Counters a board run needs

- **Refract's GPU time by kick.** The ranking above rests on the GPU's
  share of the frame, which no slice has for refract: the glmark2 sample's
  per-scene HWPerf drain (plan #518) run on the refract scene gives the 3D and
  TA time of the depth pass, the level kicks and the main pass separately.
- **Waits by call site.** `wait_fence` names its site already
  (`osal::set_wait_site`); only the 20 ms re-post line prints it. A count a
  site in the `glmark2-counters:` line would check the table above on the
  board instead of only its sum (`driver/samples/zephyr/glmark2/src/main.cpp`
  `print_counters`, the OSAL's wait).

## The re-attach guard

The guard `gl_set_reattach_same_keeps(1)` (`src/gl/framebuffer.rs`, default
off; the glmark2 sample turns it on with
`CONFIG_GLMARK2_REATTACH_SAME_KEEPS`, default n) makes attaching to a
framebuffer the texture it already has attached a no-op. It is the same
guard as for shadow, and it removes the same kind of kick: the window's
clear-only kick that refract's per-frame re-attach queues (candidate 2
below).

Host kicks run with the guard on (`tools/hostharness/am62p-refract/run.sh`
in `kicks` mode, 20 frames, the guard switched on in the host shim for the
run): a frame is 12 kicks, `fb1+1 fb0+11`, instead of the 13 of the runs
above (`fb1+2 fb0+11`). The `fb1` draw loses one of its two
kicks (the clear-only one); the window's 11 are unchanged, so the window pass, where most of
the frame is, is the same work.

Board: confirmed in direction. Same two slices as for shadow: arm A
(`tools/cts/log/2026-12-24-am62p-glmark2-2d1c4df9-arm-a/`) and the guard arm (`tools/cts/log/2026-12-24-am62p-glmark2-2d1c4df9-shadow-guard/`). With the guard the frame queues one kick
fewer, as on the host, and the frame time is a little lower than arm A's;
the gain is small because the window pass, where most of the frame is,
is unchanged. The pictures matched by mean; probe c differs between the two
runs, but it is the probe of an animated scene that moves between runs of
one image (the note in `tools/cts/glmark2-pictures.txt`), and the other four
probes are equal. The guard stays default off.

## Board records

The AM62P glmark2 slices that carry refract's `glmark2-frame:`,
`glmark2-steps:` and `glmark2-counters:` lines, read for the shape of the
frame above (kicks and waits a frame, `gl` against `swap`), not quoted:

- `tools/cts/log/2026-12-09-am62p-glmark2-07d901c6/`
- `tools/cts/log/2026-12-10-am62p-glmark2-f9a924b2/`
- `tools/cts/log/2026-12-11-am62p-glmark2-a3fc1fae/`
- `tools/cts/log/2026-12-11-am62p-glmark2-bd0aa741/`

The four agree on the counters line. None was built with the kick-times or
HWPerf instruments. The three-levels arms are recorded in
`pvr-mip-three-levels.md` ("Measured on the Verdin AM62P (2026-11-27)").
