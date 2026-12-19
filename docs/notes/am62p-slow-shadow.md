<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: where glmark2 shadow's frame goes on the PowerVR path (host and code breakdown)

Plan #518 item `shadow-note`, issue #1006. Written 2026-12-19 from main
`683477e8`. Host run and code reading only: no library or driver code
changed, no board run. The board is cited by slice directory and by the name
of the line it would read, never by its figures. This is the breakdown
`am62p-slow-terrain.md` gives terrain and `am62p-slow-refract.md` gives
refract, for shadow. It adds to `am62p-shadow-refract.md` (the joint note,
kept as written) the per-scene shape: passes, kicks and what each is for,
where the host's CPU time goes, and the ranked candidates, with the clear-kick
guard among them.

**Result.** Shadow's frame is 3 kicks: a window clear-only kick, the shadow
map pass (the horse from the light into a 1600x1200 depth texture) and the
window pass (ground and horse, sampling the shadow map in place). The window
clear kick exists only because glmark2 re-attaches the same depth texture
every frame (`scene-shadow.cpp:146`) and `replace_attachment` flushes the
parked clear on every attachment call. On the host the frame costs well under
0.1 ms of CPU, so the board's frame is not CPU work: the CPU waits in the
swap for the shadow map kick, one wait a frame, and the frame is the GPU's
(or the firmware's take-up of) three kicks. The candidates: stop the
clear-only kick (3 -> 2 kicks, a default-off guard exists as item
`shadow-clear-guard`), then measure with HWPerf how the two remaining kicks
split the frame before changing anything else.

## The host run

glmark2 `22c527cb0556f3a1ac4445aaa52cc532760928d5`
(`$CONNECTED_DEPS_DIR/glmark2-src`), the harness of
`tools/hostharness/glmark2/` unchanged, through the wrapper
`tools/hostharness/am62p-shadow/run.sh` (it calls `am62p-scenes/run.sh
shadow`, which sets `GM2_WRITE=0 GM2_FRAMES=20`), run once:

```sh
tools/hostharness/am62p-shadow/run.sh "$GLMARK2_SRC" build/am62p-shadow profile kicks
#  = GM2_PROFILE=1 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" <out>/prof powervr
#    GM2_KICKS=1   ... <out>/kicks powervr, then am62p-scenes/kicks.py on its log
```

The run picked up one entry, `0 shadow` (`scene-end [shadow] <default>: ok
frames=20 draws=60 refused=0 gl_errors=0`): 3 draws a frame. The wrapper's
entry regex `^shadow(:|$)` would also take a `shadow:...` entry of the default
list; the run saw none. perf was not asked for: the harness skips it when
`kernel.perf_event_paranoid` is above 2, and what it would split is the
host's GL time, a small part of the board frame, so it ranks nothing.

### Kicks (`GM2_KICKS=1`): 3 a frame

`kicks.py`: `frames 1..18: 3.00 draws and 3.00 kicks a frame`. Every steady
frame (checked for frames 1 to 19) reads:

```text
frame 10: 3 draws, 3 kicks; per draw (its fb, kicks submitted since the draw before): fb1+1 fb0+1 fb0+0
```

Read: the first draw (fb 1, the shadow map) was preceded by one kick (the
window clear-only kick); the first window draw by one (the shadow map's, which
the window pass's first draw closes); the second window draw by none; the
swap submits the window kick, which the per-draw column does not list. The
setup frame 0 reads `fb1+2 fb0+1 fb0+0`, 4 kicks, one more than steady: it
is outside the counted frames. For the `[scene] <default>:gm2: draw 1`
quirk of `kicks.py` (the scene name printed without a newline, so the first
`gm2: draw` line is skipped by the anchored pattern) this run printed three
draws for frame 0, so no draw was lost in it; frame 0 is still the setup
frame and is left out of the means.

Read with `scene-shadow.cpp` (`ShadowPrivate::draw` `:404-464`,
`DepthRenderTarget::enable` `:141-152`):

| kick | what | target, size | load | store |
|---:|---|---|---|---|
| 1 | glmark2's `canvas.clear()` (`glClear(COLOR \| DEPTH)`), parked on the window (`src/gl/draw.rs:3498`) and emitted by `enable`'s `glFramebufferTexture2D` | window 800x600, RGBA8 + D24S8 | nothing: background clear | colour and depth/stencil (not a swap) |
| 2 | the shadow pass: the horse from the light, one `glDrawArrays` | fb 1: the 1600x1200 depth texture, no colour (`width_ = canvas * 2`) | nothing: depth cleared (`glClear(DEPTH)`) | depth, which kick 3 samples in place (`pvr-depth-sample.md`) |
| 3 | the window pass: the ground (samples the shadow map) and the horse | the window, 800x600 | colour and depth/stencil that kick 1 stored | colour; the swap drops depth/stencil |

Kick 2 is the one real piece of work the scene asks of the GPU twice its
window's pixels; kick 3 is what the frame shows; kick 1 is the dead one.

**Why kick 1 is a kick of its own.** The main loop's window clear is parked
when the scene binds fb 1, so it could ride in the window pass's background
object. But `DepthRenderTarget::enable` calls `glFramebufferTexture2D
(GL_DEPTH_ATTACHMENT, tex_)` every frame with the texture already attached.
`replace_attachment` (`src/gl/framebuffer.rs`) calls `flush_parked_clear`
on every call, changed or not, so the clear goes out as a clear-only kick
before the shadow pass's draw. The window pass then loads back what that kick
stored, 800x600 x (4 + 4) bytes each way, instead of clearing in its own
background object. Study `shadow-clear-kick-study` and the refract kick study
reached the same reading; refract has the same re-attach (`scene-refract.cpp`
`enable`). Terrain re-attaches nothing in its frame and does not meet it.

## Where the host's CPU time goes (`GM2_PROFILE=1`)

`prof/profile-powervr.md`, 19 counted frames (frames 2 to 20). The host's
absolute times vary with the machine and its load (this run's frame was
slower than the earlier run of `am62p-shadow-refract.md` on another machine);
read the shares. This run: the frame is about 0.09 ms of CPU, 53% of it in GL
and EGL calls, the rest in glmark2 itself.

| entry point | calls a frame | share of GL wall |
|---|---:|---:|
| `glDrawArrays` | 3.0 | 70.1% |
| `glFramebufferTexture2D` | 1.0 | 12.3% (it records and submits kick 1) |
| `glUniformMatrix4fv` | 5.0 | 2.3% |
| `glBindBuffer` | 6.0 | 2.2% |
| `glVertexAttribPointer`, `glEnableVertexAttribArray`, `glDisableVertexAttribArray` | 5.0 each | 1.6%, 1.6%, 1.5% |
| `eglSwapBuffers` | 1.0 | 1.6% |
| the other 11 | 15.0 | the rest |

Draw steps (`src/core/draw_steps.rs`): the `Gl*` steps (`GlProgram`,
`GlUniforms`, `GlAttribs`, `GlTextures`, `GlState`) are a few percent of a
draw each; the run's step list also carries `Gc*` rows (its draw-steps line
counts 7 scopes a frame against 3 draws), most of them `GcEmit`, so the
steps of this run are not read further here: the PowerVR draw's own record and
submit time is inside `glDrawArrays`. No log line is on a counted frame (the
two `pvr_backend:` lines are setup's: `init ok ...` and `a 1600x1200 depth
texture is sampled from its depth buffer (X8U24, stride 1600): no CPU
resolve`).

Nothing here is a lever: the CPU's GL work and glmark2's own time are far
below any board frame of this scene.

## CPU waits on the GPU, by call site

On the host every fence is complete when submitted, so no wait is counted.
From the code, with 3 kicks a frame (`Backend::wait_fence`,
`src/pvr/backend.rs`; four frame sets, `PVR_BACKEND_FRAME_SETS`):

| call site | per frame | met on the board |
|---|---:|---|
| the frame set: kick N waits for kick N - 4 | 3 | not met: the swap's wait below has already covered it |
| the swap: `eglSwapBuffers` -> `pvr_backend_finish_previous` -> `wait_fence(last_fence - 1)` | 1 | every frame: `last_fence - 1` is this frame's shadow map kick, posted just before |
| the depth sample (`pvr_depth_sampled`) | 0 | no submit and no wait: the GPU runs kicks in order |
| `glGenerateMipmap`, `settle_texture`, the render service | 0 | none in this frame |

So the swap's one wait is the CPU waiting for the shadow pass while the
window kick runs and glmark2 builds the next frame. The board's side is the
`glmark2-frame: [shadow]` line (the swap column nearly all of the frame, the
GL column small), `glmark2-counters: [shadow]` (waits equal frames, kicks over
frames equal the host's) and no re-post in shadow's run, in the AM62P
glmark2 slices under `tools/cts/log/` (for example
`2026-12-11-am62p-glmark2-bd0aa741/`, `GM.console.txt`). No slice has
shadow's HWPerf or kick times.

## The parts of the frame

| part | from |
|---|---|
| CPU time in GL calls | host: small; not a lever |
| glmark2's own CPU time | host: small; not a lever |
| logging | none on the frame path |
| CPU waits on the GPU | nearly all of the board frame: the swap's one wait |
| the 20 ms fence (re-post) | none for shadow |
| GPU time and firmware take-up | the rest, unmeasured for shadow: the three kicks back to back, with the take-up round trip of each (`am62p-slow-terrain.md`, "What a mip-level kick pays whatever its size") |

What the GPU does in the frame: 1600x1200 of depth for the horse (kick 2, a
7.68 MB depth store), the window pass with ground and horse (kick 3, plus the
3.84 MB of loads kick 1 forces), and kick 1's 800x600 clear with its 3.84 MB
of stores. Host runs cannot say how the board's frame splits between them.

## Fix candidates, ranked

No milliseconds are predicted. "Pictures" is the `am62p` column of
`tools/cts/glmark2-pictures.txt`.

1. **No clear-only kick for an unchanged attachment** (item
   `shadow-clear-guard`: a default-off option in `src/gl/framebuffer.rs`; this
   note does not touch it). The guard leaves the parked window clear parked
   when the call re-attaches what is already attached, so the window pass
   carries it in its background object: 3 -> 2 kicks, no 800x600 stores and
   loads of colour and depth/stencil. The host check is `run.sh ... kicks`
   giving `fb1+0 fb0+1 fb0+0` and 2 kicks a frame (`fb1+1` becoming `fb1+0`).
   - Pictures: none expected (the same clear, carried by the window's draw,
     and the parked clear still goes out before any read, copy or change of
     the window). ES 2.0: dEQP-GLES2 `fbo.render.*` (the recreate and rebind
     cases `replace_attachment` cites) and the clear groups.
   - Confirms it: on the board, `glmark2-counters: [shadow]` one kick a frame
     fewer and the `tiles` one window's 1,900 fewer, `glmark2-frame: [shadow]`,
     the picture lines against the column; the knob defaults off until a
     board run confirms it.
2. **Measure the split of the two remaining kicks before changing them.**
   With the CPU idle in the swap, the frame is the GPU's: the glmark2
   sample's per-scene HWPerf drain (items `gm-hwperf-scene`, and the board
   items of plan #518) run on shadow gives the TA and 3D time of each kick.
   What follows depends on it: the shadow map's store (a depth store for a
   texture nothing reads the stencil of) or its geometry, or the window
   kick's loads.
   - Files: none to change first.
3. **The price of a queued kick** (terrain's candidates 1, 7 and 8). The
   re-ring and re-post halves of terrain's candidate 1 should leave shadow
   unchanged (no re-post in its run); the interrupt wait can take off only
   the poll's granularity of the swap's one wait; the transfer queue does not
   apply (no mip chain). Plan #518's A/B session reads shadow beside terrain:
   shadow moving with arm B would say its frame waits on the firmware's
   take-up, not on the GPU. Owners: `driver/rust/src/gpu/pvr/render.rs` and
   `driver/src/pvr_render.*`, plan #250's files.

Not candidates:

- **The CPU's GL work**: small against the frame (host profile above).
- **The CPU depth resolve**: gone since `pvr-depth-sample.md`; the run's log
  says `no CPU resolve`.
- **The shadow map's size**: 1600x1200 is glmark2's (twice the canvas).
- **Logging, the 20 ms fence, mip chain kicks**: none in this frame.

## Open

- How the frame splits between the shadow map kick and the window kick on the
  GPU, and how much of it the firmware's take-up of each queued kick is:
  HWPerf on shadow's frames (candidate 2).
- Whether candidate 1 alone moves the frame on the board: the dead kick is
  one 800x600 kick with its stores and loads of the three.
