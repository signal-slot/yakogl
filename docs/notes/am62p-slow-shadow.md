<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: where glmark2 shadow's frame goes on the PowerVR path (host and code breakdown)

The host breakdown of glmark2 `shadow` on the PowerVR back end (Verdin
AM62P, BXS-4-64), issue #1006: what each of its three kicks a frame is,
where the CPU can wait on the GPU and from which call, what the GL calls
cost on the CPU, and what could be cut, ranked. It is what
`am62p-slow-terrain.md` gives terrain and `am62p-slow-refract.md` gives
refract. Plan #518 item `shadow-host-breakdown`, written 2026-12-18 from
main `4026cdf5`; every line number below is that tree's. Host runs and code
reading only: no library or driver code changed, no board run. The board is
cited by slice directory and by the name of the line to read, never by its
figures. Item `shadow-note` of the same plan wrote this note a first time on
2026-12-19 from main `683477e8`, with the same wrapper and the same runs; its
parts are kept here beside this item's, and where the two differed (the
swap's wait) the section says which rule is which tree's. It adds to
`am62p-shadow-refract.md` (the joint note, kept as written) the per-scene
shape: passes, kicks and what each is for, where the host's CPU time goes,
and the ranked candidates, with the clear-kick guard among them.

**Result.** Shadow's frame is 3 kicks and 3 draws: a clear-only kick of the
window, the depth pass into a 1600x1200 depth texture, and the window pass
(the ground, then the horse). There is no shader compile, no upload and no
mip chain in a steady frame, and the host's CPU cost of the frame is a few
hundredths of a millisecond, so the board's frame is not CPU work: it is
the GPU's three kicks and the CPU waiting for them. The clear-only kick is
confirmed: `DepthRenderTarget::enable` re-attaches the depth texture that is
already attached, every frame, and `glFramebufferTexture2D` flushes the
window's parked clear whether or not the attachment changes. That is the
one piece of the frame the host can show to be unneeded (3 -> 2 kicks, and
the window pass stops loading what the clear kick stored); a default-off
guard for it exists (item `shadow-clear-guard`, `gl_set_reattach_same_keeps`
in `src/gl/framebuffer.rs`, candidate 1 below). After it, measure with
HWPerf how the two remaining kicks split the frame before changing anything
else. Where the CPU
waits changed on main on 2026-12-17 (the swap waits for the
window's previous frame), after every AM62P glmark2 slice was recorded: the
slices show the older single wait in the swap, and the model below for the
current tree has not been read on a board.

`am62p-shadow-refract.md` (item `shadow-refract-host`, at `97ccd0f5`) covers
shadow and refract together and has the scratch-build check of the fix. This
note is shadow alone at the later tree; where the two differ (the swap's
wait), the tree moved between them.

## The host runs

glmark2 `22c527cb0556f3a1ac4445aaa52cc532760928d5`
(`$CONNECTED_DEPS_DIR/glmark2-src`, a clean checkout), the harness of
`tools/hostharness/glmark2/` unchanged, through the wrapper
`tools/hostharness/am62p-shadow/run.sh`. It sets
`GM2_WRITE=0 GM2_ENTRIES='^shadow(:|$)' GM2_FRAMES=20` and runs, as refract's
and terrain's wrappers do:

```sh
tools/hostharness/am62p-shadow/run.sh "$GLMARK2_SRC" build/am62p-shadow profile
#  = GM2_PROFILE=1 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/am62p-shadow/prof powervr
tools/hostharness/am62p-shadow/run.sh "$GLMARK2_SRC" build/am62p-shadow perf
#  = GM2_PERF=1 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/am62p-shadow/perf powervr
tools/hostharness/am62p-shadow/run.sh "$GLMARK2_SRC" build/am62p-shadow kicks
#  = GM2_KICKS=1 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/am62p-shadow/kicks powervr
#    then tools/hostharness/am62p-scenes/kicks.py build/am62p-shadow/kicks/logs/powervr/0.log
```

Without a run name the wrapper runs all three; perf is then skipped with a
line saying why where it cannot sample (`perf-skipped.txt`), and fails when
named.

The run picks up one entry, `0 shadow`. The wrapper's entry regex
`^shadow(:|$)` would also take a `shadow:...` entry of the default list; the
runs of both items saw none.

The kick reader is `am62p-scenes/kicks.py`, used by path, not terrain's
`am62p-terrain/kicks.py` (unchanged). Two things in shadow's log need it:

- Shadow draws into the window twice a frame (the ground, then the horse).
  Terrain's reader ends a frame at every draw into fb 0 and would cut the
  frame in two; the scenes reader ends it at the last draw into fb 0.
- glmark2 prints the scene name without a newline, so the first draw line
  of the log is `[shadow] <default>:gm2: draw 1 fb 1 kick 3 submitted 2`.
  Terrain's anchored pattern skips that line; the scenes reader reads from
  the `gm2: draw` marker, so frame 0 has all its 3 draws. Frame 0 is the
  setup's frame either way (4 kicks, two of them submitted before its first
  draw) and the summary leaves it and the last frame out.

### Kicks (`GM2_KICKS=1`): 3 a frame, and what each is

`kicks.py`: `frames 1..18: 3.00 draws and 3.00 kicks a frame`. Every steady
frame is the same line, and the kick table of the middle frame says which
kick holds no draw:

```text
frame 10: 3 draws, 3 kicks; per draw (its fb, kicks submitted since the draw before): fb1+1 fb0+1 fb0+0
kick table, frame 10 (3 kicks; kick numbers relative to the frame):
  kick  holds
     1  no draw: made between the previous frame's swap and draw 31 (fb 1) (a mip level or a clear-only kick)
     2  1 draw(s) into fb 1 (draws 31..31)
     3  2 draw(s) into fb 0 (draws 32..33), submitted by the swap
```

Read with glmark2's shadow (`scene-shadow.cpp:404-456` `ShadowPrivate::draw`,
`:141-152` `DepthRenderTarget::enable`, the target set up at `:73-122`, the
ground's draw at `:273`) and the main loop's clear
(`canvas-generic.cpp:95-104`), in the order the GPU runs them. "Tiles" is
the 16x16 count of the kick's target extent, what the `tiles` of the
board's `glmark2-counters:` line adds up.

| kick | what | submitted by | target, size | load | store | tiles |
|---:|---|---|---|---|---|---:|
| 1 | nothing drawn: the main loop's `glClear(COLOR \| DEPTH)` of the window, parked when the scene binds fb 1 (`park_pending_clear`, `src/gl/draw.rs:3688`), then emitted by `enable`'s `glFramebufferTexture2D` (below) | the depth pass's draw, which opens a frame on another target | window 800x600, RGBA8 and D24S8 | nothing: background clear | colour and depth/stencil, 3.84 MB (not the swap's frame, so the stores stay on) | 1,900 |
| 2 | the depth pass: the horse from the light, `depth.vert`/`depth.frag`, colour mask off, one `glDrawArrays` | the ground's draw, which opens the window's frame | fb 1: the 1600x1200 depth texture alone (twice the canvas, glmark2's choice, `scene-shadow.cpp:85-86`); a z-only frame, no colour target | nothing: `enable`'s `glClear(DEPTH)` is the frame's background depth | depth, 7.68 MB, into the back end's depth buffer, which kick 3 samples in place | 7,500 |
| 3 | the window pass: the ground (`shadow.vert`/`.frag`, a 4-vertex strip sampling the shadow map) and the horse (`light-basic.vert`/`.frag`) | `eglSwapBuffers`'s flush | window 800x600 | colour and depth/stencil, the 3.84 MB kick 1 stored: the frame has no clear of its own (`load_color`, `src/pvr/backend.rs:7365`; the planes by `src/core/ds_retention.rs`) | colour; the swap drops depth/stencil (`pvr_backend_surface_swapped`, `:12311`) | 1,900 |
| **3** | 2 passes and 1 clear-only kick | | | | | **11,300** |

The shadow map is never copied or resolved on the CPU: the host log's line
is `a 1600x1200 depth texture is sampled from its depth buffer (X8U24, stride
1600): no CPU resolve` (`pvr_depth_sampled`, `src/pvr/backend.rs:6888`: no
submit and no wait there; `pvr-depth-sample.md` is the history of the
resolve this replaced, which once was the whole of shadow's frame).

Kick 2 is the one real piece of work, which the scene asks of the GPU at
four times its window's pixels; kick 3 is what the frame shows; kick 1 is
the dead one.

**Why kick 1 is a kick of its own: confirmed.** Refract's handoff expected
shadow to carry the same clear-only kick as refract, and it does. The main
loop's full window clear is parked when the scene binds fb 1: it could wait
for the window pass and be that frame's background clear. But `enable`
calls `glFramebufferTexture2D(GL_DEPTH_ATTACHMENT, tex_)` every frame
(`scene-shadow.cpp:146-147`) with the texture `setup` already attached
(`:113-114`). `replace_attachment` (`src/gl/framebuffer.rs:2079`) starts
with `flush_parked_clear` (`:2080`; `src/gl/draw.rs:3740`) on every call,
changed or not, so the parked clear goes out to the window as a clear-only
frame (`emit_parked_clear`, `:3722`), which the depth pass's draw then
submits. In the kick log that is the `+1` of `fb1+1`: one kick submitted
between the previous frame's last draw and the depth pass's draw, holding
no draw. The profile agrees: `glFramebufferTexture2D` is the second entry
point of the frame, far above what an attachment call that changes nothing
would cost, because it records the clear frame. The window's images can
never be a framebuffer object's attachment, so the flush protects nothing
here. The kick's output is read (kick 3 loads it), so it is unneeded, not
unread: without it the clear is kick 3's background and nothing is stored
or loaded for it. Study `shadow-clear-kick-study` and the refract kick study
reached the same reading; refract has the same re-attach
(`scene-refract.cpp` `enable`). Terrain re-attaches nothing in its frame
and does not meet it.

### Profile (`GM2_PROFILE=1`): the CPU's GL calls

`build/am62p-shadow/prof/profile-powervr.md`, 19 counted frames (frames 2
to 20):

> 19 counted frames: 0.067 ms wall, 0.067 ms cpu a frame; in GL and EGL
> calls 0.015 ms (23%), in glmark2 itself 0.051 ms.

```text
gm2: scene-end [shadow] <default>: ok frames=20 draws=60 refused=0 gl_errors=0 incomplete_draws=0
gm2: gl-frames swaps=20 counted=19 wall_ns=1269803 cpu_ns=1269808 gl_wall_ns=291715 gpu_jobs=0 gpu_ns=0
gm2: draw-steps counted=19 scopes=133 untimed=0 ns=12160,2623,5432,12107,2675,4431,6032,9089,20658,19304,13323,104155
```

| entry point | calls a frame | wall ms a frame | share of GL wall |
|---|---:|---:|---:|
| `glDrawArrays` | 3.0 | 0.011 | 70.6% |
| `glFramebufferTexture2D` | 1.0 | 0.002 | 12.7% (it records the clear-only frame, kick 1) |
| `glUniformMatrix4fv` | 5.0 | 0.000 | 2.4% |
| `eglSwapBuffers` | 1.0 | 0.000 | 2.3% |
| `glBindBuffer` | 6.0 | 0.000 | 2.1% |
| the other 15 (`glClear` 2, the attribute calls 15, `glBindFramebuffer` 2, `glUseProgram` 3, ...) | 33.2 | 0.001 | 9.9% |

The host's times vary with the machine and its load; read the shares. Item
`shadow-note`'s run of the same command at `683477e8`, on another machine,
had a slower frame (about 0.09 ms of CPU, 53% of it in GL and EGL calls) and
the same order and nearly the same shares of the entry points
(`glDrawArrays` 70.1%, `glFramebufferTexture2D` 12.3%), with the three
attribute calls (`glVertexAttribPointer`, `glEnableVertexAttribArray`,
`glDisableVertexAttribArray`, 5 a frame each) at about 1.6% each. By the
parts the item asks for:

- **Shader compile: none in a frame.** The scene has three programs (six
  shader texts: `depth`, `shadow`, `light-basic`), compiled and linked in
  setup: on the host 6 `glCompileShader` calls and 3 `glLinkProgram` calls,
  about 2 ms together, all before the first counted frame. No draw of a
  counted frame compiles a variant (the profile has no compile or link
  entry in its per-frame table).
- **State validation: the draw steps.** `src/core/draw_steps.rs`'s laps sum
  to 11.2 us a frame over 7 timed scopes a frame, which is `glDrawArrays`'s
  time. The GL core's five steps are 1.8 us of it (`GlProgram` 0.64,
  `GlUniforms` 0.14, `GlAttribs` 0.29, `GlTextures` 0.64, `GlState` 0.14);
  the back end's seven are 9.3 us, of which `BackEmit` (the PDS programs,
  the state block and the VDM words) is 5.5, `BackFrame` 1.1 and
  `BackUniforms` 1.0. `profile-powervr.md` prints the back end's steps under
  their older `Gc*` names (`report.py`'s labels); the order is the enum's.
  Nothing here is a lever: the whole is about a hundredth of a millisecond.
- **The depth-texture pass.** One draw, `GlTextures` included: the depth
  texture's storage is deferred (no R32F texels are allocated or written),
  and the sampling draw binds the depth buffer directly.
- **Mip and upload work: none.** Shadow calls no `glGenerateMipmap`; its one
  texture is the depth texture, `GL_NEAREST`, made in setup with a null
  `glTexImage2D`. The three `glBufferData` calls are setup's. A steady frame
  uploads nothing and the CPU touches no carve-out memory beyond the kick's
  own command and state words.
- **Logging: none** in a counted frame (the two `pvr_backend:` lines are
  setup's and the first sampling draw's).

Setup and the first frame cost 11.7 ms of GL time on the host, the first
three draws 3.1 ms of it (the programs' first use); none of it is in a
counted frame.

### perf (`GM2_PERF=1`): not run here

The machine that wrote this note has `kernel.perf_event_paranoid` 4, so perf
cannot sample the run; the wrapper says so and goes on. The per-function
split it would give is of the 0.015 ms above: it ranks nothing on a frame
the board spends on the GPU. A host with paranoid 2 or lower runs the same
command line.

## The parts of the frame

| part | from |
|---|---|
| CPU time in GL calls | host 0.015 ms a frame. Not a lever. |
| glmark2's own CPU time | host 0.051 ms a frame (the matrices and the mesh's attribute setup). Not a lever. |
| shader compile, uploads, mip chains | none in a steady frame (above). |
| logging | no line in a counted frame. |
| CPU waits on the GPU | the rest of the board's frame: the `glmark2-frame: [shadow]` line's columns say in which call. |
| GPU time | three kicks back to back, 11,300 tiles and 13.44 MB of stores a frame, 3.84 MB of loads; how it splits between the kicks no slice says yet. |

### CPU waits on the GPU, by call site

Every back-end wait is `Backend::wait_fence` (`src/pvr/backend.rs:3084`): it
returns at once when the fence is complete, else it counts a wait and names
its site (`OSAL_WAIT_SITE_*`, `src/osal/osal_internal.h:166-183`). On the
host every fence is complete when submitted, so the host counts no wait.
The table is where shadow's frame can meet one on the board, from the code.

Let K1, K2, K3 be one frame's kicks (the table above), K1-, K2-, K3- the
previous frame's and K3-- the window kick of the frame before that. A kick
is recorded into frame set N mod 4 and its `frame_begin_with` first waits
for the kick that last used the set, four kicks back
(`src/pvr/backend.rs:7398`, `PVR_BACKEND_FRAME_SETS` = 4 at `:277`). The
board's glmark2 window is double-buffered by EGL (the sample's console line
`glmark2: the window is double-buffered by EGL`), so its swap waits for the
last kick of the window's previous frame (`src/gl/egl.rs:2432-2439`,
`swap_kick`; `pvr_backend_wait_kick`, `src/pvr/backend.rs:12393`, site
`OSAL_WAIT_SITE_KICK`).

| wait | GL call it happens in | waits for | met when |
|---|---|---|---|
| K1's frame set | `glFramebufferTexture2D` in `enable` | K3-- | never: the swap before waited for it |
| K2's frame set | the depth pass's `glDrawArrays` | K1-, the previous frame's clear-only kick | the GPU has not finished K1- in the time the CPU takes from the swap's return to this draw |
| K3's frame set | the ground's `glDrawArrays` | K2-, the previous frame's depth pass | the GPU is a frame behind, which it is whenever the frame is the GPU's |
| the swap | `eglSwapBuffers` | K3-, the previous frame's window pass | the GPU is a frame behind |
| the depth sample, `glGenerateMipmap`, `settle_texture`, an upload | | | not in this frame |

So at the current tree a GPU-bound shadow frame can meet up to three waits,
two of them inside `glDrawArrays`, and the CPU records a frame while the GPU
draws the one before. That moves time from the frame line's `swap` column
to its `gl` column without changing what the GPU has to do; with the CPU's
own work this small, no change of the frame's length follows from it.

The four slices under "Board records" are older than the swap-wait change of 2026-12-17. Then the
swap waited for every kick but the last (`pvr_backend_finish_previous`,
`:12369`), which for shadow is K2, the frame's own depth pass: one wait a
frame, in the swap, and no frame-set wait met. Those slices read that way:
as many waits as frames in `glmark2-counters: [shadow]`, the frame in the
`swap` column of `glmark2-frame: [shadow]`, no re-post. A slice from a
commit with that change is what checks the table above.

That older rule as a table, as item `shadow-note` wrote it (it is the rule
of the slices, and still the rule of the first swap and of a back end that
cannot wait for one kick; `src/gl/egl.rs`, the swap's `swap_kick` match):

| call site | per frame | met on the board |
|---|---:|---|
| the frame set: kick N waits for kick N - 4 | 3 | not met: the swap's wait below has already covered it |
| the swap: `eglSwapBuffers` -> `pvr_backend_finish_previous` -> `wait_fence(last_fence - 1)` | 1 | every frame: `last_fence - 1` is this frame's shadow map kick, posted just before |
| the depth sample (`pvr_depth_sampled`) | 0 | no submit and no wait: the GPU runs kicks in order |
| `glGenerateMipmap`, `settle_texture`, the render service | 0 | none in this frame |

Under it the swap's one wait is the CPU waiting for the shadow pass while
the window kick runs and glmark2 builds the next frame. The board's side is
the `glmark2-frame: [shadow]` line (the swap column nearly all of the frame,
the GL column small), `glmark2-counters: [shadow]` (waits equal frames,
kicks over frames equal the host's) and no re-post in shadow's run, for
example in `tools/cts/log/2026-12-11-am62p-glmark2-bd0aa741/`
(`GM.console.txt`).

Not met in shadow's frame under either rule: the render service's own waits
(`driver/rust/src/gpu/pvr/render.rs`), terrain's once-a-frame 20 ms frame
fence (the counters line counts no re-post for shadow), any mip site.

## What the GPU is asked to do, per frame

11,300 tiles of 16x16: 7,500 for the depth pass at four times the window's
pixels, 1,900 for each window kick. The stores are 7.68 MB of depth (kick
2), 3.84 MB of colour and depth/stencil (kick 1) and 1.92 MB of colour
(kick 3); the loads are kick 3's 3.84 MB. Kick 1 is 1,900 tiles, 3.84 MB
stored and the cause of the 3.84 MB loaded: a sixth of the frame's tiles
and, with the load it forces, 7.68 MB of memory traffic of the frame's
17.28 MB. Each kick also pays the firmware round trip of
`am62p-slow-terrain.md` (take-up of a queued kick, the geometry and fragment
fences, cleanup), which plan #518's board items measure with HWPerf; shadow
pays it three times a frame, once for a kick that draws nothing.

How the frame's GPU time splits between the depth pass's geometry (the
horse's vertices run twice a frame, once from the light), its 7.68 MB store
and the window pass, the host cannot say.

## What could be cut, ranked

No milliseconds are predicted: a candidate's gain is read from the board
lines named under it. "Pictures" is the column `am62p` of
`tools/cts/glmark2-pictures.txt`; "ES 2.0" the dEQP-GLES2 answers.

1. **No clear-only kick for an attachment call that cannot touch the parked
   clear's images.** `replace_attachment` flushes the parked clear only when
   the call can change an image the parked clear was recorded for; a
   re-attach of the image already there, or a texture attach while the
   window's clear is parked, leaves it parked, and the window pass carries
   it as its background clear. 3 -> 2 kicks and 11,300 -> 9,400 tiles a
   frame; kick 3 loads nothing, and the 3.84 MB of kick 1's stores are
   gone. With two kicks a frame the frame-set waits fall on kicks two
   frames back, so the swap's is the only wait again. This is the same
   change as `am62p-slow-refract.md` candidate 2 and
   `am62p-shadow-refract.md` candidate 1 (which checked it on a scratch
   build: 2 kicks a frame, no GL error); one fix serves both scenes, and
   for shadow it is the largest piece the host can show. The re-attach half
   of it exists since this note's first tree: item `shadow-clear-guard`, a
   default-off option in `src/gl/framebuffer.rs`
   (`gl_set_reattach_same_keeps`), which leaves the parked window clear
   parked when the call re-attaches what is already attached. This note
   does not touch it; the knob stays off until a board run confirms it.
   - Files: `src/gl/framebuffer.rs` (`replace_attachment`, `:2079-2080`),
     `src/gl/draw.rs` (`flush_parked_clear` `:3740`, `parkable` `:3674`,
     `park_pending_clear` `:3688`), and a host test of the shadow call
     sequence's kicks a frame with its gate row in its own header (as
     `tests/pvr_terrain_kicks.rs` is for terrain). GL core: every back end's
     shadow frame changes the same way.
   - Pictures: none expected (the same clear, carried by the window pass,
     before any read of the window). ES 2.0: dEQP-GLES2 `fbo.render.*`
     (the recreate and rebind cases `replace_attachment`'s comment names)
     and the clear cases. The mip chain is not touched, so
     `texture.mipmap.2d.generate.*` need no rerun for this.
   - Confirms it, on the host first: `am62p-shadow/run.sh ... kicks` gives
     `fb1+0 fb0+1 fb0+0` and 2 kicks a frame. On the board: `kicks` and
     `tiles` over `frames` in `glmark2-counters: [shadow]`, the
     `glmark2-frame: [shadow]` line, shadow's `glmark2-picture:` line
     against the column: one kick a frame fewer and the `tiles` one
     window's 1,900 fewer.
2. **Measure the GPU's split before anything else.** After candidate 1 the
   frame is the depth pass and the window pass. Which holds the frame, and
   whether the depth pass costs its geometry, its 7,500 tiles or its
   7.68 MB store, is the per-kick TA and 3D time of an HWPerf drain around
   shadow's frames (`pvr-hwperf.md`; the glmark2 sample's per-scene drain of
   plan #518).
   - Files: none to change first.
   - Confirms it: a `-hwperf` suffixed glmark2 slice with shadow's kicks.
     What follows depends on it: a depth store that skips the stencil
     byte's plane is the driver's to try if the store is the cost; the map's
     size (twice the canvas) is glmark2's and not ours.
3. **The price of a queued kick** (terrain's candidates 1, 7 and 8). Shadow
   has two or three kicks a frame where terrain has dozens, no mip chain
   for the transfer queue to replace and no 20 ms fence to re-post sooner,
   so these can move shadow only by the wake-up granularity of its one to
   three waits. Low for shadow. The re-ring and re-post halves of
   terrain's candidate 1 should leave shadow unchanged (no re-post in its
   run).
   - Files and owners: as in `am62p-slow-terrain.md`
     (`driver/rust/src/gpu/pvr/render.rs`, `driver/src/pvr_render.*`),
     plan #250's files.
   - Confirms it: the A/B wait-arm session of plan #518 reads shadow's
     frame and counters lines beside terrain's. Shadow moving with an arm
     would say its frame waits on the firmware and not on the GPU's work.

Not candidates:

- **The CPU's GL work, shader compile, state validation**: about a
  hundredth of a millisecond a frame on the host; nothing is compiled in a
  frame.
- **Mip and upload work**: there is none.
- **The depth texture's resolve**: gone (`pvr-depth-sample.md`); the map is
  sampled from its depth buffer.
- **Where the CPU waits**: the swap rule of 2026-12-17 moves shadow's waits
  between the swap and the draws; the GPU's work is the same under both.
- **The shadow map's size**: 1600x1200 is glmark2's (twice the canvas).
- **Logging, the 20 ms fence, mip chain kicks**: none in this frame.

## Counters a board run needs

- **Shadow's GPU time by kick**: the HWPerf drain of candidate 2. No slice
  has it for shadow.
- **Waits by call site.** `wait_fence` names its site already; a count a
  site in the `glmark2-counters:` line would check the wait table above
  instead of only its sum, and would show at once what the swap-wait change did.

## The re-attach guard

Since this note was written, a default-off guard exists in the library:
`gl_set_reattach_same_keeps(1)` (`src/gl/framebuffer.rs`). With it on,
attaching to a framebuffer the texture it already has attached changes
nothing, so the parked window clear that the re-attach of the shadow-map
depth texture every frame used to add ("What could be cut, ranked",
candidate 1) is not queued. The glmark2 sample turns it on with
`CONFIG_GLMARK2_REATTACH_SAME_KEEPS` (default n); the sample's
`glmark2: options:` line names it.

Host kicks run with the guard on (`tools/hostharness/am62p-shadow/run.sh`
in `kicks` mode, 20 frames, the guard switched on in the host shim for the
run): a frame is 2 kicks, `fb1+0 fb0+1 fb0+0`, instead of the three of the
runs above (`fb1+1 fb0+1 fb0+0`). The depth pass's own kick (the one a
`fb1` draw is followed by) and the window's ground and horse draws are
unchanged; what is gone is the `+1` of `fb1+1`: the window's clear-only
kick, which held no draw. The first frame still queues its set-up kicks.

Board: confirmed. glmark2 on the AM62P at one commit, arm A (`tools/cts/log/2026-12-24-am62p-glmark2-2d1c4df9-arm-a/`) against
the guard arm (`tools/cts/log/2026-12-24-am62p-glmark2-2d1c4df9-shadow-guard/`, `CONFIG_GLMARK2_REATTACH_SAME_KEEPS=y`; its console's
options line names the guard). With the guard the frame queues one kick
fewer, as on the host, and the frame no longer waits on the GPU once a
frame for each kick: the waits a frame fall by more than half, and the time moves
from `gl` to `swap`. The frame time is lower than arm A's. The pictures
matched: the probes of the guard arm equal arm A's (probe c, tl, tr, bl,
br) and the mean is the same. The guard stays default off; a default-on
change needs the dEQP-GLES2 fbo and clear cases first.

## Board records

The AM62P glmark2 slices that carry shadow's `glmark2-frame:`,
`glmark2-steps:`, `glmark2-counters:` and `glmark2-picture:` lines, read
for the shape of the frame (kicks, waits and tiles a frame, `gl` against
`swap`), not quoted:

- `tools/cts/log/2026-12-09-am62p-glmark2-07d901c6/`
- `tools/cts/log/2026-12-10-am62p-glmark2-f9a924b2/`
- `tools/cts/log/2026-12-11-am62p-glmark2-a3fc1fae/`
- `tools/cts/log/2026-12-11-am62p-glmark2-bd0aa741/`

Their kicks and tiles a frame are the host's three kicks, the clear-only
kick included. All four are from commits before the swap-wait change of 2026-12-17, and none was
built with the kick-times or HWPerf instruments.

## Open

- Where shadow's waits fall by call site on the board, now that the swap
  waits for the window's previous frame. The columns and the sum are read:
  `tools/cts/log/2026-12-24-am62p-glmark2-2d1c4df9-arm-a/` (and the
  `-shadow-guard` slice beside it) show about one wait for each kick of the
  frame, most of the time in the `gl` column and little in `swap`, and no
  re-post. What remains is the split of those waits between the frame set,
  the swap and the draws: the `glmark2-counters:` line has only their sum,
  so a count by call site is still to be added to it.
- The GPU's split of the frame between the depth pass and the window pass,
  and how much of it the firmware's take-up of each queued kick is: HWPerf
  on shadow's frames (candidate 2).
- Whether candidate 1 alone moves the frame on the board: the dead kick is
  one 800x600 kick, with its stores and loads, of the three.
