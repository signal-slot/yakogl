<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000: where glmark2 shadow's and refract's frames go (host breakdown)

> Removed code: the derived tiled twin (`src/vivante/tiled_copy.rs`) and the
> knobs `gc_tiled_sample` (W10) and `gc_tiled_chain` (W11) are deleted
> (issue #24). Each uncompressed texture and single-sampled renderbuffer is
> one owned TILED resource, depth ones SUPER_TILED, with no linear copy
> ([`gc-tiled-storage.md`](gc-tiled-storage.md) section 6).
> What this note says of the deleted parts and their tests is history: the
> breakdown is of the tree that had them.

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `a917d123`, `22c527cb0556f3a1ac4445aaa52cc532760928d5`, `0d21ab47`, `b6a25bc9`, `f1eb2730`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

> `src/vivante/tiled_rt.rs`, the 32-bit tiled shadow, is deleted with its knob
> `gc_tiled_rt` (`gc_debug_set_tiled_rt`), its tile-status tables and its
> tests, and so is `src/vivante/ds_cache.rs`, the depth/stencil surfaces
> (issue #24). Colour textures and one-sample colour renderbuffers are owned
> TILED storage drawn in place, and every depth and stencil image is its GL
> object's own resource (`gc-tiled-storage.md` section 6). What this note says
> of the knob, its counts, its predictions and `ds_cache` is history.
> `src/vivante/depth_sample.rs`, the D24X8 depth view, is deleted too: an
> owned depth texture is sampled in place.

GC7000: the host breakdown of one glmark2 `shadow` and `refract` frame (GL
calls, CPU passes over GPU memory, waits, kicks), the ranked causes of their
slow frames on the i.MX8MP (board work measured on the Armadillo-X2 in place
of the Verdin iMX8MP) with a fix for each, and the PERF values that confirm
them. With the depth view (deleted since) as the default, no CPU depth resolve ran,
and both scenes were held by the display (see "W7+W8 on the X2" below). Board run results are slice
directories under `tools/cts/log/<date>-x2-glmark2-<sha8>/`; this note holds
no run figure.

The i.MX8MP record at main `a917d123` read glmark2 `shadow` and `refract` at
the same low FPS. On the host their GL calls take about 0.3 ms a frame. This
note is the host breakdown of one frame of each scene on the GC7000 build,
for plan #328 and issue #1204: the GL-call CPU time, the CPU passes over GPU
memory, the CPU waits on the GPU, the bounded waits, and the GPU work from
the kicks. Then it ranks the causes, names a fix for each, and gives the PERF
record values that would confirm each cause on the Armadillo-X2. Every
millisecond range below is a host-model estimate, not a run.

Host work only. Nothing ran on a board. The instrumentation was temporary and
is not committed. Code is cited as `path:line` at `964f50f0`. The current
main (`48fc90e3`) differs from it by 9 commits, and none of them touches a
file cited here.

## Answer in short

1. **An FPS reading is a lower bound on the frame, not the frame.** The
   record's FPS is `ceil(1 / t)` (`driver/samples/zephyr/glmark2/src/main.cpp:1115`,
   the same formula as upstream's `main-loop.cpp:178`), so one reading covers
   a whole interval of frame times. Two scenes can differ by up to a factor
   of 2 and read the same. "The same time whatever the work" is the rounding
   of the record, not a fixed wait. Read the step the right way: a higher FPS
   step means a time at or below its own bound, not "up to one step faster".
2. **No wait or timeout sets the frame.** Every GPU wait on these paths is
   bounded at 2000 ms (`src/osal/zephyr_gc.c:438`, `:511`). A wait that hits
   the bound dumps the GPU state and resets it
   (`driver/src/vivante/gc_render.c:971-992`). The record shows
   the verdict line shows a reset, and a 2 s timeout every frame would read
   as a 2 s frame.
   The only time quantum on these paths is the 1 ms poll sleep
   (`gc_render.c:969`), about 1 ms a wait.
3. **The frame is set by the CPU depth resolve, which at `964f50f0` read
   non-cacheable memory one byte at a time.** Both scenes render depth into a 1600x1200
   depth texture every frame (twice the canvas) and then sample it. The GC
   back end turns the D24S8 surface into R32F texels on the CPU
   (`src/vivante/ds_cache.rs:606-613`): 1.92 M texels, 7.68 MB read and
   7.68 MB written, both in the carve-out, which is mapped Normal
   non-cacheable (`driver/src/vivante/gc_render.c:79-89`). At the tree of
   this measurement (`964f50f0`), compiled for the board's target
   (`aarch64-unknown-none`, whose features are `+v8a,+strict-align,+neon`),
   the loop read each texel with **three `ldrb` byte loads**: 5.76 M
   uncached loads per frame. Today's `resolve_row` (`ds_cache.rs:822`,
   `25fa1a96`) reads the aligned middle of a row with one `u128` load
   (`ldp`) per four words, checked at `5483d7cf`: the byte loads are what
   the slow baseline paid. The host compiles the same loop to wide SIMD
   loads, so it takes 0.3 ms there. The PowerVR's resolve of the same
   1600x1200 texture on the same A53 core class, one aligned 32-bit load per
   texel on non-cacheable memory (`pvr-depth-sample.md`), calibrates the host
   model: three loads where that loop had one puts this one at roughly 350 to
   1000 ms a frame (host-model estimate).
4. **The rest is small next to it.** The GPU work is about 10 to 25 ms
   (shadow) and 15 to 40 ms (refract), from the kicks below. The CPU waits
   outside the swap total about 10 to 15 ms (shadow) and 15 to 40 ms
   (refract). Cache maintenance over the two 7.7 MB ranges adds an estimated
   2 to 25 ms, and the present about 13 to 17 ms. No glGenerateMipmap takes
   the CPU path.

## How it was measured

- **The GL-call profile.** `tools/hostharness/glmark2/run.sh`, GC7000 build,
  with `YAKOGL_GC_CARVEOUT_BYTES=245642240 GM2_PROFILE=1 GM2_WRITE=0
  GM2_FRAMES=20 GM2_ENTRIES='^(shadow|refract)$'`. glmark2 was at
  `22c527cb0556f3a1ac4445aaa52cc532760928d5`, the deps cache's
  `glmark2-src` checkout. The tree was `964f50f0`, unmodified. x86-64 host,
  one run, 19 counted frames per scene. Every entry ended ok with 0 GL errors
  and 0 allocations refused. The pictures are black because the host renders
  nothing.
- **Kicks, waits and CPU passes.** The same command was run on the same tree
  with temporary `glog!` lines (`gmdiag:`), then reverted. The lines were at:
  - every kick (`frame_submit`: fence, target address and size, stream
    words);
  - every draw (target, clear flags, index count, depth and colour state,
    textures);
  - every point that waits on the board when the GPU is behind:
    `frame_open`'s slot fence, `finish`, `finish_previous` and
    `gc_return_mipmap_chain`;
  - every GL-core `backend::flush` and `finish`, with its caller
    (`#[track_caller]`);
  - the CPU passes in `src/vivante`: `ds_cache::resolve_depth`, the fill,
    `copy_plane`, `seed_depth` and the `tiled_copy` refresh;
  - every `cache_flush` or `cache_invd` of 64 KiB or more in
    `src/osal/linux.c`, a catch-all for any CPU pass over GPU memory.

  Each frame below repeats identically over frames 2 to 20. The host OSAL
  completes a kick when it is submitted, so the host waits for nothing. The
  waits listed are the points where the board waits.
- **The loop's code on the board's target.** `cargo rustc -p yakogl --release
  --no-default-features --features
  osal-zephyr,gpu-vivante,shaderc-online,no-shader-table --target
  aarch64-unknown-none --lib -- --emit=asm`, with the toolchain of this host.
  The image build uses the same target and the release profile, and passes
  `-C target-cpu=cortex-a53` (the arm64 default in `zephyr/CMakeLists.txt`),
  which the command above does not.
  The inner loop of `ds_cache::resolve_depth`, inlined into
  `gc_depth_resolve`, is:

  ```
  ldrb w17, [x15, #2]      ; byte 2 of the D24S8 word
  ldrb w18, [x15, #3]      ; byte 3
  ldrb w18, [x15, #1]      ; byte 1 (byte 0, the stencil, is shifted out)
  ... orr / lsr #8
  ucvtf d1, w17 ; fmul d1, d1, d0 ; fcvt s1, d1   ; unorm24_depth
  str s1, [x8], #4         ; one R32F texel
  ```

  The loop reads `[u8; 4]` chunks of a byte slice
  (`src.as_chunks::<4>()`, `u32::from_ne_bytes(*s)`, `ds_cache.rs:610-611`).
  Under `+strict-align` the compiler may not assume that a `[u8; 4]` is
  4-byte aligned, so it loads the three bytes it needs one by one. It does
  not vectorise the loop. The surface itself is 64-byte aligned. This is
  `964f50f0`'s loop: `resolve_row` (landed in `25fa1a96`) issues the wide
  `ldp` load instead, checked at `5483d7cf`.

## The frames

### shadow (`scene-shadow.cpp`, 3 kicks a frame)

| kick | target | what it draws | stream words |
|---|---|---|---|
| K1 | window 800x600 | glmark2's canvas clear, colour and depth, alone in its kick: the next draw changes the target (`backend.rs:2902-2903`) | 308 |
| K2 | depth only, 1600x1200 (no colour, `target 0x0`) | depth clear quad plus the horse, 21,516 indices (7,172 triangles), depth test and write | 558 |
| K3 | window 800x600 | ground quad (4 vertices, samples the depth texture) plus the horse (21,516 indices), lit | 588 |

Between K2 and K3, the ground's `glDrawArrays` samples the depth texture:
`build_common` (`src/gl/draw.rs:3374`) -> `resolve_sampled_depth`
(`draw.rs:3322`) -> `depth_for_draw` (`src/gl/texture.rs:837`). That call
submits K2 (`texture.rs:850`: logged as `gl flush from texture.rs:850`), finds
that the GC7000 does not sample its depth buffer (`src/core/backend.rs:1858-1872`:
no GC arm), and calls `resolve_depth` (`texture.rs:856`). That function waits
for K2 (`texture.rs:709`, `flush()` then `finish()`) and calls the back end's
`gc_depth_resolve` (`texture.rs:729`, `src/vivante/backend.rs:2994`).

### refract (`scene-refract.cpp`, 13 kicks a frame)

| kick | target | what it draws | stream words |
|---|---|---|---|
| K1 | window 800x600 | the canvas clear, colour and depth | 308 |
| K2 | colour 1600x1200 RGBA8 (linear) plus depth 1600x1200 | colour and depth clear plus the bunny, 208,998 indices (69,666 triangles), front faces culled | 558 |
| K3..K12 | levels 1..10 of K2's colour target: 800x600, 400x300, 200x150, 100x75, 50x37, 25x18, 12x9, 6x4, 3x2, 1x1 | `glGenerateMipmap` on the GPU, one quad, one kick per level (`src/vivante/mipmap.rs:270-281`) | 328 each |
| K13 | window 800x600 | the bunny (208,998 indices), three textures: the depth texture, the mipmapped colour target, the image | 446 |

The chain is the GPU's ("the GPU made the 11-level chain of a 1600x1200
texture", 0 refused). The resolve runs before K13 is recorded, as in shadow.
On the host K2 has already completed by then, so the host log has no
`texture.rs:850` flush line for refract. On the board K2 and the chain are
still running, so `texture.rs:709` calls `finish()`.

### Per frame, both scenes

| | shadow | refract |
|---|---|---|
| **(1) GL-call CPU, host** (ms a frame, wall) | 0.312 in GL and EGL calls: `glDrawArrays` 0.306 (3 calls; the resolve is inside it, the `GlTextures` step: 42.2 us of the 43.7 us a draw); `glClear` 0.002 (2); `eglSwapBuffers` 0.001; the rest under 0.001 each | 0.297: `glDrawArrays` 0.280 (2; `GlTextures` 18.1 of 19.3 us a draw over 15 draws); `glGenerateMipmap` 0.010 (1); `glClear` 0.003 (2); the rest under 0.001 each |
| **(2) CPU passes over GPU memory** (all in the carve-out) | resolve: 1600x1200, reads 7,680,000 B of D24S8, writes 7,680,000 B of R32F; `cache_invd` 7,782,400 B (`ds_cache.rs:598`, the whole surface allocation) and `cache_flush` 7,680,000 B (`texture.rs:732`). No tiled copy, plane copy, seed or readback | the same resolve, same bytes. The chain is GPU work. Nothing else of 64 KiB or more |
| **(3) CPU waits on the GPU outside the swap** (board) | 1: `texture.rs:709` -> `backend.rs:3196` `finish`, which waits for every slot (`:3200-3205`), here K1 and K2 | 1 + up to 7: `texture.rs:709` -> `finish` (K2 to K12), plus `frame_open` (`backend.rs:2229-2233`) for K6 to K12, each of which reuses the slot of the kick four before it (`GC_FRAMES = 4`, `:77`). K6's slot is K2's, the 1600x1200 pass |
| the swap (board) | `eglSwapBuffers` (`src/gl/egl.rs:2413`) -> `finish_previous` (`backend.rs:3220`). It waits for the previous frame's K3, finished long before (the resolve takes far longer). In practice no wait | the same, for the previous frame's K13 |
| **(4) GPU work** | K1 0.48 Mpx, K2 1.92 Mpx clear plus the horse's depth, K3 at most 0.96 Mpx shaded | K1 0.48 Mpx, K2 1.92 Mpx clear plus the bunny, chain 0.64 Mpx over 10 kicks, K13 at most 0.48 Mpx with 3 textures |

The host's swap calls `finish()`, not `finish_previous()`. The harness window
is rendered in place, so `complete` is true at `egl.rs:2405`. The board's
glmark2 window is EGL's double buffer (`imx8mp-frame-floor.md`, "As built"),
which takes `finish_previous`. That difference is the harness's, not a
difference in these scenes.

### The GPU estimate

The model is `imx8mp-frame-floor.md` candidate 2: 3.9 ns a pixel with a
1-instruction shader, about 22 ns a pixel with real shaders (gc_slint). Every
colour target is linear, so no target gets early depth. Coverage of the
horse and the bunny is not known on the host (nothing is rasterised), so the
figures are ranges.

| scene | clears and quads (exact pixels) | models (coverage assumed 15 to 40 %) | estimate |
|---|---|---|---|
| shadow | K1 0.48 Mpx + K2 1.92 Mpx = 2.40 Mpx, 9.4 ms | horse depth 0.3 to 0.8 Mpx, ground at most 0.48 Mpx, horse lit about 0.1 to 0.2 Mpx: 2 to 15 ms | **about 10 to 25 ms** |
| refract | K1 0.48 + K2 colour and depth 1.92 = 2.40 Mpx, 9.4 ms; the chain 0.64 Mpx, 2.5 ms | bunny into the 1600x1200 target 0.3 to 0.8 Mpx, bunny with 3 textures 0.1 to 0.2 Mpx, and 69,666 triangles of vertex work twice: 4 to 25 ms | **about 15 to 40 ms** |

The PowerVR's GPU did the shadow-map pair in a few ms a frame
(`docs/notes/pvr-depth-sample.md`). Either way the GPU is a few percent of a
frame that carries the CPU resolve.

### The waits and their bounds, with values

| wait | call site | bound | on timeout | in these scenes |
|---|---|---|---|---|
| the resolve's `finish()` | `texture.rs:709` -> `backend.rs:3196-3208` -> `wait_fence(f, -1)` (`:2414-2419`) | -1 becomes `GC_WAIT_FOREVER_MS` = 2000 ms (`zephyr_gc.c:438`, `:510-511`) | `gc_render_wait` logs, dumps the GPU state, recovers (a GPU reset) and returns -ECANCELED or -ETIMEDOUT (`gc_render.c:971-992`). The GL core keeps the old texels (`texture.rs:710`) | 1 a frame; it covers K1 and K2 (shadow), K2 to K12 (refract) |
| a stream slot reused | `frame_open`, `backend.rs:2229-2233` | 2000 ms, as above | the draw is refused (`-1`) | refract: K6 to K12 (K6 waits for K2) |
| the swap | `egl.rs:2413` -> `gc_finish_previous`, `backend.rs:3220-3233` | 2000 ms | `EGL_CONTEXT_LOST` | normally no wait (see above) |
| the mipmap chain read back | `gc_return_mipmap_chain`, `mipmap.rs:352-365` | 2000 ms | logged once | not called in these frames (no CPU read of the chain) |
| the full free queue | `gc_render.c:347`, `GC_DEFER_WAIT_MS` 2000 (`gc_render_defer.h:68`) | 2000 ms | | not reached (no allocation churn per frame) |
| a GPU that stops retiring | `gc_render.c:950`, `s_hang_ms` | | as above | not reached |
| the poll inside each wait | `gc_render.c:968-969`, `k_sleep(K_MSEC(1))` | | | 1.0 to 1.1 ms of granularity a wait (10,000 Hz tick, `imx8mp-frame-floor.md` candidate 3) |
| the latch on present | board layer (`board_imx8mp.c:479-510`, `latched`) | one panel period | | at most 17 ms |

**Can a wait set the frame?** No. A wait that times out takes 2000 ms and
resets the GPU. Even one such frame per 10 s scene would show as a reset in
the verdict line. One timeout every frame would show as a 2 s frame. Without
a timeout, a wait lasts as long as the GPU work it covers (10 to 40 ms,
above, a host-model estimate) rounded up to the 1 ms poll. No
fence that never signals can be in play: it would end in the 2000 ms bound
and a reset.

## Accounting for the frame before the wide loads (host model)

| part | shadow | refract | basis |
|---|---|---|---|
| CPU depth resolve, 5.76 M uncached byte loads and 1.92 M uncached 4-byte stores | **about 350 to 1000 ms** | **the same** | the PowerVR's loop: 1 aligned load per texel (`pvr-depth-sample.md`). This loop has 3 loads per texel: the same cost if the in-order A53 overlaps the three loads of a texel, close to 3 times that if it serialises them. Estimate; not measured on the i.MX8MP |
| cache maintenance of the two ranges | 2 to 25 ms | the same | about 241,000 64-byte lines a frame (`ds_cache.rs:598`, `texture.rs:732`; `sys_cache_data_invd_range` / `_flush_range`, `gc_render.c:461-469`), pure cost on a non-cacheable mapping. Estimate |
| CPU waits outside the swap | 10 to 15 ms | 15 to 40 ms | the GPU work they cover, plus the 1 ms poll |
| present (window copy plus latch) | 13 to 17 ms | the same | the cause is the CPU copy of the 800x600 window into a screen buffer inside the swap, in series with the GPU (`imx8mp-frame-floor.md`, "Step 3: the frame-breakdown record" for the method), plus the latch at one buffer. The range is an estimate; this note holds no board reading of it |
| GL calls outside the resolve | under 1 ms | under 1 ms | host 0.01 to 0.02 ms a frame outside `GlTextures`, even at 10 to 50 times |
| GPU, overlapped except where waited for | (10 to 25 ms, inside the wait above) | (15 to 40 ms) | the kicks above |
| **sum** | **about 380 to 1060 ms** | **about 400 to 1100 ms** | |

The resolve is the only term that can dominate. Everything else together is
about 30 to 100 ms. Shadow did not move when the loop went from a per-texel
closure to whole rows (`gc-depth-resolve.md`, `0d21ab47`), and the compiled
code shows why: both forms make the same uncached byte loads, and the change
removed only cached-memory work. Shadow did not move when refract's CPU
mipmap filter was removed, because shadow never had one.

## Ranked causes, the fix for each, and how the X2 would confirm it

The X2 stores w0..w2 of a record, so v0..v3 of each PERF page reach the
board's verdict. Page 4 is the one item fb-counters is adding (selector
`0x1004`). Its values here are as the plan names them: v0 GPU mipmap chains,
v1 CPU mipmap fallbacks, v2 CPU waits outside the swap, v3 KiB of the CPU
passes over the carve-out that are counted today: the CPU mipmap filter
(`mipmap.rs:341`) and the CPU tiled copy (`tiled_copy.rs:559`) only
(`gm_perf_page.h:30-34`). **[Superseded: `count_resolve_bytes` in `src/vivante/ds_cache.rs` now adds the resolve's bytes to v3; the text below is the state before it landed.] v3 did not count the CPU depth resolve**:
`ds_cache.rs resolve_depth` adds no bytes, so v3 reads 0 in shadow and refract
in every mode (the six cells of gm-x2-expect). A resolve-bytes counter does
not exist yet; it would be one `fetch_add` in `resolve_depth` after
`wait_kick` succeeds (not on its early returns, `ds_cache.rs:767-777`),
owned by `src/vivante/**` (plans #400 and #410 serialize it), with its own
test. Until it lands the resolve shows in page 0 v2 (gl ms), page 0 v5 (frame
to frame) and page 1 v4 (kicks per 100 frames).
They are given per frame; scale them to whatever unit fb-counters chooses
(per frame or per 100 frames). Pages 0, 1 and 3 are `gm_perf_page.h:17-29`.
Every value saturates at 0xffff = 65,535: page 0 v1 (frame) and v2 (gl), and
page 3 v0 and v1 (kcycles), read 65,535 at these frame times. The usable
frame time is **10 000 / page 0 v0 ms**: a scene is 10 s, and glmark2 ends it
at the first frame past that (`scene.cpp:116`).

### 1. The CPU depth resolve's uncached byte loads (both scenes, host-model estimate about 350 to 1000 ms)

- **Fix, cheap (host first).** Read the surface with aligned wide loads in
  `src/vivante/ds_cache.rs:606-613`. View the row as `&[u32]` (the surface
  is 64-byte aligned and the row stride is a multiple of 4), or copy each
  row into a cached stack buffer with 16-byte or wider loads and convert
  from there. Fewer uncached loads: 5.76 M -> 1.92 M (aligned `u32`) or
  0.48 M (16-byte loads). That is 3 to 12 times, an estimated 50 to 350 ms a
  frame left. Host proof: `tests/gc_depth_resolve.rs` stays bit-exact, plus a
  check of the `aarch64-unknown-none` code (no `ldrb` in the loop), the way
  this note read it. The same `as_chunks::<4>` and `from_ne_bytes` form is in
  `copy_plane` (`ds_cache.rs:474-475`) and `seed_depth` (`:533-534`); they
  are not per frame here.
  **Done on the host** (item resolve-wide): `resolve_row` in `ds_cache.rs`
  reads the 16-byte aligned middle of each row with one volatile `u128`
  load (`ldp x, x`) per four words and the head and tail with one `ldr w`
  a word; only a row off the 4-byte boundary (no surface of the cache) keeps
  the `ldrb` loop. Checked with
  `cargo rustc -p yakogl --release --lib --no-default-features --features
  osal-zephyr,gpu-vivante,shaderc-online,no-shader-table --target
  aarch64-unknown-none -- --emit=asm` and the loads of `resolve_row` in the
  `.s` file. The X2 slices carry the measurement.
- **Fix, real.** No CPU resolve at all: the texture unit samples the D24S8
  surface, as the PowerVR does since `86d0b482` (`pvr-depth-sample.md`). The GC needs the board
  experiment of `gc-depth-sample.md` (item gt-depth-tpu) first, then
  `samples_rendered_depth` gets a GC arm (`src/backend.rs:1858-1872`). This
  removes the resolve, its two cache ranges and the resolve's `finish()`
  (cause 3).
- **Confirms the cause (before any fix; host-model predictions, not runs).** Page 4 v3 would be 15,000 KiB a
  frame (7,500 read plus 7,500 written) only once the resolve counter exists;
  today it reads 0. Page 0 v2 (gl) = 65,535 while page 1 v0 (wait us) is about 10,000
  to 40,000. The CPU is busy inside GL calls, not waiting. Page 0 v0 = 10 to
  20 frames.
- **Confirms the cheap fix.** Same bytes, other loads: no counter moves.
  Page 0 v0 rises to about 30 to 200 frames (50 to 350 ms a frame). Page 0
  v2 may fall below 65,535.
- **Confirms the real fix.** Page 4 v2 drops by 1 in both
  scenes. Page 0 v2 (gl) drops to a few ms (well under 65,535). Page 0 v0
  rises to about 250 to 500 frames (20 to 40 ms a frame, GPU and present).

### 2. Cache maintenance on the non-cacheable carve-out (both, an estimated 2 to 25 ms)

- **Fix.** `z_cache_flush` and `z_cache_invd` (`src/osal/zephyr_gc.c:359-369`)
  and `gc_render_cache_flush` / `_invd` (`gc_render.c:461-469`) skip the DC
  range operations when the range is in the carve-out, which is Normal
  non-cacheable for every user (`zephyr_gc.c:154`; `z_gpu_write` already
  calls it a no-op, `:343-345`). Host: a counting stand-in. `gc_render.c` is
  fence-irq's file now, so this goes after that item.
- **Confirms.** No PERF value isolates it. Page 0 v0 rises by an estimated 1
  to 5 % at today's frame. Measure it after cause 1's fix, when it is a
  larger share.

### 3. CPU waits on the GPU outside the swap (shadow 10 to 15 ms, refract 15 to 40 ms)

- **Fixes.**
  - The fence wait woken by the interrupt instead of the 1 ms poll (item
    fence-irq): it removes the up to 1 ms of rounding per wait.
  - The resolve waits for its own kick, not for all four slots: the table's
    `wait_kick: None` (`backend.rs:3380`), so `finish()` at `texture.rs:709`
    waits for refract's chain as well. Done (item resolve-own-kick): the
    table takes `gc_wait_kick` (`kick::wait_kick`, one kick's fence, the
    open frame submitted first), the GL core's resolve waits with it, and
    the back end's resolve waits for the surface's `written_by`, the kick
    the last depth-writing draw was recorded in (ds_cache.rs `drawn`).
    Host test `tests/gc_resolve_wait_kick.rs`; not measured on a board.
  - The chain in one kick, not ten (`mipmap.rs:270-281`), which also removes
    refract's `frame_open` waits.

  These matter only after cause 1's fix.
- **Confirms.** Page 4 v2 = 1 a frame for shadow and 1 to 8 for refract.
  Page 1 v1 (waits per 100 frames) = about 100 to 200 (shadow) and 200 to
  900 (refract). Page 1 v2 (sleeps per 100 frames) is about 100 times the
  waited ms: 1,000 to 1,500 (shadow), 1,500 to 4,000 (refract). With
  fence-irq, page 1 v2 goes to 0. With one kick a chain, refract's page 4 v2
  goes to 1.

### 4. GPU work (shadow about 10 to 25 ms, refract 15 to 40 ms)

- **Fix.** Only after causes 1 to 3. Tiled colour targets with tile status,
  fast clear and early depth (item tiled-target-study), since every pass
  here is a linear target with a full-target clear quad
  (`backend.rs:2345-2395`). Also no 1600x1200 depth clear by quad.
- **Confirms.** Page 1 v3 (GPU busy us a frame) = about 10,000 to 25,000
  (shadow) and 15,000 to 40,000 (refract). It does not saturate, and against
  a frame that carries the CPU resolve it shows that the GPU is idle most of the
  time. Page 3 v3 (GPU KiB written per interval): at least about 11,300 for
  shadow (two clears: 7,500 depth plus 1,875 colour plus 1,875 depth) and at
  least about 21,000 for refract (7,500 colour plus 7,500 depth plus 3,750
  canvas plus 2,500 chain). Page 3 v2 is the reads, a few MiB more. Page 3
  v0 and v1 saturate.

### 5. The CPU mipmap fallback (refract only): not taken

- **Evidence.** The host made refract's chain on the GPU, 0 refused
  (`gc-mipmap-cpu-cases.md`; this run). Shadow has no mipmap.
- **Confirms.** Page 4 v0 = 1 a frame (refract), 0 (shadow); page 4 v1 = 0.
  If the board ever showed v1 = 1 for refract, its page 4 v3 would grow
  by about 10,000 KiB (the box filter's 7,500 read plus 2,500 written).

### Ruled out

- **A wait or timeout that ends at a fixed time:** see "Can a wait set the
  frame?". Page 1 v0 (wait us) stays far below the frame (about 10,000 to
  40,000 in the host model, against a frame of hundreds of ms), and the verdict shows no reset.
- **A flat frame time whatever the work:** the record's `ceil` rounding (above). Page 0 v0 gives
  the two scenes' own times.
- **GL-call CPU outside the resolve, tiled copies, plane copies, seeds and
  readbacks:** none of these appear in the frame. The host shows under
  0.02 ms a frame outside the resolve.

## What the X2 baseline should record (item x2-gm-before)

Kept for the X2; the figures go in the before/after table of "glmark2
shadow, refract and terrain, before and after, measured on the Armadillo-X2 in
place of the Verdin iMX8MP [plan #417]" at the end of this note (the X2 runs
only once its container is stopped: `x2-glmark2-slow-scenes.md`, last
section).

For each of shadow and refract, page 0, page 1, page 3 and, once on main,
page 4, with v0..v3 decoded:

- page 0 v0, the frames: the frame time, 10 000 / v0 ms;
- page 0 v2, 65,535 or not: whether the CPU work is in GL calls;
- page 1 v0..v3, the waits: whether time goes to waiting, and the GPU busy
  time;
- page 3 v2 and v3: the GPU traffic;
- page 4 v0..v3: chains, fallbacks, waits and bytes, against the values
  above.

Prediction for the baseline:

- shadow and refract: page 0 v0 between 10 and 20, page 0 v2 = 65,535, page
  1 v3 under 40,000, page 4 v3 = 0 (the resolve is not counted);
- refract: page 4 v0 = 1 and v1 = 0.

A baseline outside these values rejects this note's ranking.

## What this note does not show

- The per-load cost of the i.MX8MP's A53 on its carve-out was not measured
  by this note. The 350 to 1000 ms range rests on the PowerVR's resolve (one
  load per texel) and on the loop's instruction count. Whether the A53
  overlaps three independent uncached loads is the open factor. Page 0 v0 of
  an X2 run measures it.
- The coverage of the models and the vertex cost of 69,666 triangles on the
  GC7000UL are assumptions. The GPU ranges are estimates (page 1 v3 measures
  them).
- The cost of the DC range operations on a non-cacheable range is an
  estimate.
- The `.s` was produced by this host's toolchain. The board image's
  toolchain may differ in version, but `+strict-align` is the target's, so
  the byte loads do not depend on the version.

## Plan #355: host state and what the X2 must measure

Written at `a54d9357`. Every figure is a host count or cited from a note;
board results are slice directories, not figures of this note. Issues #1204
and #15's scene rows are filled by X2 sessions only.

### What landed

- `9cdeff6d` (W1-W5: `src/vivante/tiled_rt.rs`, `early_z.rs`) behind the knob
  `gc_tiled_rt`, default off (`gc_debug_tiled_rt`, `src/vivante/backend.rs:483`);
  `342c286a` and `ad0e070e` after it (see `gc-slow-terrain.md`, same
  section; `ad0e070e`'s sampler words are deleted). Since then: W12a's no-colour arm (`backend::depth_only_tiled`,
  `44d81e41f`; test `36d69654f`), and the default-off knob
  `gc_chain_open_kick` (C5). W10 and W11 had default-off knobs too, since
  deleted. The host counts are in the section "The W11 tiled chain on the
  host" below and in `gc-slow-host-counts.md`, "Knob combinations".
- `tests/gc_scene_kicks_tiled.rs` counts knob off and on per scene (header
  table); `tests/gc_scene_kicks_chain.rs` (deleted with W11's knob) added the
  chain columns.
- Plan #328's wide depth-resolve loads are in `src/vivante/ds_cache.rs:1230-1260`
  (`resolve_row`, `as_chunks::<4>` with `from_ne_bytes`). The host-model
  estimate of cause 1 above was made for the byte loads before them; the host
  cannot say what remains. That is the first X2 slice to read.

### The measured cause, as the host gives it

- **With the knob on, shadow's depth-only pass and refract's pass are both
  taken; with it off neither is.** Shadow's depth pass has no colour target,
  so it takes the no-colour arm (`backend::depth_only_tiled`,
  `ds_cache::depth_only_tiled_ok`): a 32-bit TILED depth-only surface,
  super-tiled under SINGLE_BUFFER(2), with early depth, no RS tile-in or copy
  back (`shadow_depth_only_pass_takes_the_tiled_arm` and
  `shadow_with_gc_tiled_rt_on_beside_off` in `tests/gc_scene_kicks_tiled.rs`;
  `shadow_with_the_knob_takes_early_depth_in_its_depth_pass` in
  `tests/gc_scene_kicks_tiled_rt.rs`; the window's draws stay linear and
  sample that depth in place, dtpu mode 4, `depth_sample::tiled_view_binding`).
  Refract's 1600x1200 pass has a colour target and a depth **texture**.
  `ds_cache::pe_private` refuses that depth, and that was refract's whole
  story before W12a. W12a's rule `ds_cache::shadow_depth_tiled_ok(gl, scale)`
  (`src/vivante/ds_cache.rs`) accepts a private depth, or a depth texture at
  scale 1 whose stencil is its own or none, and never the window's depth.
  `backend::tiled_rt_spec` asks it only with `gc_tiled_rt` on. So with the
  knob on refract's pass gets a tiled colour shadow over a super-tiled depth
  texture, early depth, a colour fast clear and one RS copy back; with the
  knob off it is the plain linear pass. Tests:
  `refract_with_gc_tiled_rt_on_beside_off` in
  `tests/gc_scene_kicks_tiled.rs` and
  `refract_with_the_knob_takes_one_shadow_draw_and_no_kick_more` in
  `tests/gc_scene_kicks_tiled_rt.rs`. The RS tile-in and copy back of
  tiled colour shadow are terrain's mainly (see the same header).
- **Refract's arm changes no kick.** The tiled-scene tests say that the
  kicks, the waits and the other RS jobs of refract are the knob-off ones;
  only the draws with a tiled shadow and with early depth, and the RS copy
  back, move.
- **Counts, a frame, `Lag`, knob off and on, the same in kicks and RS jobs**
  (`tests/gc_scene_kicks_tiled.rs` header table, `:35-48`): shadow 2 kicks,
  RS other 3, 3 draws, RS tile-in and copy back 0; refract 3 kicks, RS other
  4, 12 draws. What moves is the draws with a tiled shadow and with early
  depth, 0 to 1 each for shadow and for refract, and refract's RS copy back,
  0 to 1; the kicks and RS other do not move in either scene. The ceilings are 3 and 4 kicks
  (`OFF_SHADOW_LAG` and `OFF_REFRACT_LAG`, `:100-107`). The older counts of this section
  (1 wait and 1 CPU depth resolve in each scene) are mode 0's; under the
  depth-sample product default (dtpu mode 4) the pins are 0 CPU depth
  resolves (shadow: 0 waits outside the swap, 1 in it; refract: 2 outside, 1
  in it), the same knob off and on. The chain, C5 and W10 changed
  neither scene's shadow counts and only C5 moved refract (3 kicks to 2);
  see "The W11 tiled chain on the host" below, not repeated here.
- **What dominates stays:** the CPU depth resolve of a 1600x1200 depth
  texture where the dtpu default is off (cause 1, above; 1.92 M texels), and
  the GPU work of 10 to 25 ms (shadow) and 15 to 40 ms (refract), which
  neither W4/W5 nor the no-colour arm moved on the board (session A slices).
  The lever is depth-sample-gc (`gc-depth-sample-wire.md`;
  `gc-depth-sample.md`).

### Predicted gain

`gc-slow-host-counts.md`, "Shadow" and "Refract" under "Predicted effect of
gc_tiled_rt": **0 ms** for both. Early depth does take shadow's depth pass
with the knob on; the cited range is 0 to 1 ms (shadow) and 0 to 2 ms
(refract). Reading rule: a difference within the spread of repeated runs is
the prediction; a slowdown of 0.2 to 1 ms (800x600) or 1 to 4 ms (1600x1200)
a job would be a tiled shadow the host does not show.

This is a prediction, and the measurement differs. At one screen buffer both
scenes were held by the display, so the knob changed neither
(`tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/`). At 3 screen buffers
with W12a, refract is faster with a matching picture and shadow is slightly
faster (`tools/cts/log/2026-12-23-x2-glmark2-ed0102cf-abw12a/`, see "W12a on
the X2" below). The prediction stays here as history.

### Rows the X2 sessions fill

The X2 sessions record before (`72972ba4`) and tip arms, knob off and on,
as slice directories `tools/cts/log/<date>-x2-glmark2-<sha8>/`. This note
holds no run table; the verdict lines and record words live in those slices.
The sessions that stopped before a jump (a running container, the loader's
interrupt-chip list, a lost ssh key after the reset) left no measurement;
their causes are in `x2-glmark2-slow-scenes.md`.

## glmark2 shadow, refract and terrain on the Armadillo-X2 in place of the Verdin iMX8MP [plan #417]

The Verdin iMX8MP is away (off the farm since 2026-11-16, no return date). The
owner's rule of 2026-11-27 moves the i.MX8MP / GC7000UL board work to the
Armadillo-X2 (same i.MX 8M Plus SoC and GC7000UL GPU), so board rows are
measured on the Armadillo-X2 in place of the Verdin iMX8MP and each record
says so. The results are slice directories,
`tools/cts/log/<date>-x2-glmark2-<sha8>/`; no figure of a run is kept here.
The before and after readings of shadow, refract and terrain, measured on the
Armadillo-X2 in place of the Verdin iMX8MP, are the slices
`tools/cts/log/2026-12-13-x2-glmark2-72972ba4/` (before) and
`tools/cts/log/2026-12-14-x2-glmark2-0eaeba2e/` (after, with the mode 4
depth-sample default).

### What each session records

- the origin/main commit the image was built from (8 hex digits at least);
- the glmark2 image built for the X2 with `IMX8MP_BOARD=x2`
  (armadillo_x2/mimx8ml8/a53; the Verdin build is the default and is not
  used);
- the record directory, `records/x2/<YYYYMMDD-HHMM>-<name>-<sha8>/`
  (gitignored, redacted; no board address or UART path in it or here);
- PERF page 0 v0, the frames in the 10 s scene, and the ms a frame,
  10 000 / v0 (page 0 v0 saturates at 65,535, so a value there is a bound);
- PERF page 4 v3, the KiB a frame of the counted CPU passes (CPU mipmap
  filter, CPU tiled copy and the CPU depth resolve's bytes,
  `count_resolve_bytes`);
- the pages are read at selectors `SEL=0x1000`, `0x1001`, `0x1003` and
  `0x1004` (page 4 is `0x1004`); the X2 stores w0..w2, so v0..v3 come from
  these pages;
- for each scene, shadow, refract and terrain, one session per row; terrain is
  the control (expected unchanged by the depth-sample default).

### Expected effect

- **Wide loads** (commit with `25fa1a96` and `e320630d`, CPU resolve with
  wide loads, cause 1 "Fix, cheap"): the byte loads are gone, so the frame
  falls from the byte-load baseline; how far is unknown until measured. The
  resolve still runs: page 0 v2 stays high.
- **Depth view** (depth-sample default, outcome (a) or (b) of
  `gc-depth-sample-wire.md`): no CPU resolve, so page 0 v2 falls to a few ms
  for shadow and refract, and the frame falls to the GPU and wait costs
  (causes 3 and 4, a host-model estimate of 10 to 40 ms), as the PowerVR got
  in `21099fcd`. Terrain is expected unchanged (`gc-slow-terrain.md`). If the
  verdict is (c), the CPU fixes stay and there is no "after" beyond them.

### What the X2 slices showed, in words (measured on the Armadillo-X2)

With the depth view plus texture-cache flush as the product default (dtpu
mode 4, `DEPTH_TPU_DEFAULT` in `src/vivante/depth_sample.rs` — outcome (a)
plus the flush, the verdict code 3 of `gc-depth-sample-wire.md`), PERF page 4
v3 reads zero for shadow, refract and terrain: the CPU D24S8-to-R32F resolve
no longer runs (`dtpu mode 4` is logged for shadow's 1600x1200 depth
texture). Refract's frame fell by a large factor against the X2 reading at
`dfabc888`. Almost all of the frame of both scenes sits in swap, and the GL
calls take under a ms. The later sr-display-hold-probe found that the
display holds them, not the GPU's fence wait (see "W7+W8 on the X2"). Terrain never used the
resolve (v3 and v1 zero in every mode), so it is the control and shows no
effect of mode 4. The X2 before reading at `72972ba4` for shadow and
refract exists now: slice `tools/cts/log/2026-12-13-x2-glmark2-72972ba4/` (see "Session A for shadow and
refract" below). The "Ranked causes" remark above
that page 4 v3 does not count the resolve is out of date: the counter landed
(`count_resolve_bytes`, `src/vivante/ds_cache.rs`). The records:
`tools/cts/log/<date>-x2-glmark2-<sha8>/`.

**Session A's measured cause and gain for shadow and refract (measured on
the Armadillo-X2 standing in for the Verdin iMX8MP).** At one commit,
`gc_tiled_rt` on against off moves neither scene beyond the spread of two
runs of one arm. That is the prediction of `gc-slow-host-counts.md`
("Predicted effect of gc_tiled_rt"): 0 for both, because (as read at that
commit, before W12a) no draw of refract's and no colour draw of shadow's took
a tiled shadow; since W12a refract's pass takes one (`ds_cache::shadow_depth_tiled_ok`). The knob neither gains
nor loses here. The frame sits in swap; GL-call CPU time is a small part,
and the later A/B slice shows the display holds the frame. The pictures' means are equal for shadow
and within one level for refract, and both look right on HDMI. Those runs
did not end `verdict=done` and gl_test 3, 44 and 169 were not run, so that
session A was not green; later sessions grade by gc-tiled-wire.md's
console-green rule and their slices carry the verdict
(`x2-glmark2-slow-scenes.md`).

**Host prediction for page 4 v3.** The v3 counter holds the CPU depth
resolve's bytes (`count_resolve_bytes(w * h * 4)` in
`src/vivante/ds_cache.rs`, on top of the CPU mipmap filter and the CPU
tiled copy): about 7,500 KiB a frame in mode 0 for shadow and refract —
it scales with `w*h*4` (1600x1200 at 4 bytes: 7,500 KiB) — and 0 in mode
4, and 0 for terrain in every mode. A nonzero v3 in mode 4 means a CPU
resolve still runs: an exact-depth reader, a refused view, or the
`gc_tiled_rt` path.

**Host harness finding.** With `tools/hostharness/glmark2/run.sh`
(`YAKOGL_GC_DEPTH_TPU=0` against the mode 4 default) the mode 4
depth-view path engages in shadow and in refract, not in terrain, with
no GL errors and no refused draws.

### Session A for shadow and refract: cause and gain (plan #355, measured on the Armadillo-X2)

- **Before:** slice `tools/cts/log/2026-12-13-x2-glmark2-72972ba4/` (shadow and refract at `72972ba4`, measured on the
  Armadillo-X2, one boot, no knob, so one arm). Board.sh's line, verbatim:
  `board.sh x2 gm-72972ba4 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=absent record=594b120e,fc3f0001,610c003f back_after=82s unsupported=0 (kexec-dev: a development run, never a row)`
  Console record words: `yk-record: 594b120e fc3f0001 610c003f`,
  `3 scenes ran, 0 failed, 0 unsupported`, `GPU resets 0`, `draws refused 0`,
  `glmark2: PASS`, no scene black. A repeat of the tip image for spread is
  `tools/cts/log/2026-12-13-x2-glmark2-36e658e4-repeat/`.
- **Measured cause, before against the tip.** At `72972ba4` almost the whole
  frame of both scenes sits in the per-frame `textures` step of
  `glmark2-steps` (the CPU's depth-to-texture resolve and its wait); at the tip
  (the session A console) that step is gone, a few microseconds, and the
  frame sits in swap. Refract also lost most of its `gc frame`
  time. Both scenes are far faster at the tip than before; the figures are in
  the slices' `cases.tsv`. The gain is plan #328's depth-resolve fixes (wide
  loads, the resolve on its own kick, no cache maintenance on the carve-out,
  mode 4 depth view), not `gc_tiled_rt`. Caveat: the before run saw a display
  that was not scanning (every swap refused the buffer) and the tip run a failed cold
  HDMI bring-up, so `swap` is not comparable between them; `textures` and
  `gc frame` are.
- **Cause measured on the host** (`tests/gc_scene_kicks_tiled.rs`, header
  table): shadow 2 kicks and refract 3 with the knob off and on, RS tile-in
  and copy back 0 in both. Shadow's depth-only pass does take W12a's no-colour
  arm with the knob on (1 draw with early depth, no RS copy), as the
  bullet above states. Since W12a refract's pass (a colour target with a
  depth texture) takes a tiled shadow, early depth and one RS copy back; the
  count of kicks (3) and of RS other jobs (4) does not move in either scene,
  and the board time does not either. Before W12a `tiled_rt_spec` refused
  refract's pass and its counts were the knob-off ones.
- **What the frame is:** time in swap, held by the display (see "W7+W8 on
  the X2").

### Session A on the X2: shadow and refract on against off (slice paths)

Slice `tools/cts/log/2026-12-11-x2-glmark2-36e658e4-ab/` (before commit: `tools/cts/log/2026-12-13-x2-glmark2-72972ba4/`, `verdict=done`; spread: `tools/cts/log/2026-12-13-x2-glmark2-36e658e4-repeat/`).
Shadow and refract were each within noise with `gc_tiled_rt` on against off:
neither faster nor slower. Cause (as read then; refract's pass takes a tiled shadow since W12a, see
above): shadow's depth-only pass takes the no-colour arm, but the frame is
held by the display, so the kick and RS counts do not move the board time. Both arms are console-green by `gc-tiled-wire.md`'s rule, not
`green` (the run ended `not_back`: the lease key was lost at the reset, the
board was not hung). The gl_test A/B that would show the pictures' texture-unit
side did not run (`tools/cts/log/2026-12-11-x2-gltest-36e658e4-ab/`).

### W7+W8 on the X2: shadow and refract on against off (slice path)

Slice `tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/` (one boot, both
arms, an image carrying W7, the colour tile status, and W8, the fast
clear and the TS-sourced copy back; measured on the Armadillo-X2, console-green,
`verdict=done`). With `gc_tiled_rt` on against off, shadow and refract were each
neither faster nor slower: no gain and no loss, within noise, and the pictures
agree. Cause: both scenes are held by the display, not by the GPU. The slice's
console shows every swap shown and `swap` the wait for the 60 Hz display in both
arms, so work the knob removes from the GPU does not reach the frame time.
W9 (depth tile status) is therefore not expected to move them while the display
holds them.

sr-display-hold-probe went further. At one screen buffer the frame is
rounded to whole display periods (a model constant, 1080p60), and the screen
copy runs in series with the GPU frame, so the GPU's share is hidden. Why the
copy runs in series is open. The candidates are DRAM contention from the
non-cacheable copy, or when the GPU starts the kick. Any gain from the GPU
side shows only with more screen buffers. This slice was measured before
W12a existed, so it carries no W12a work; W12a (a tiled shadow, early depth and
one copy back for refract's pass) came later, and at one screen buffer the
display would hide it as well. The measuring slice is
`tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/`; the 3-buffer
measurement with W12a is in the next section.

### W12a on the X2: shadow and refract on against off, 3 screen buffers (slice path)

Slice `tools/cts/log/2026-12-23-x2-glmark2-ed0102cf-abw12a/` (one boot, both
arms, an image carrying W7, W8, W9 and W12a; measured on the
Armadillo-X2, console-green for both arms). The image ran with three screen
buffers, so a show returns once the copy is done and the display no longer
rounds the frame to whole periods. The earlier A/B slices, at one buffer, hid
the GPU's share; this one shows it. The figures are in the slice's `cases.tsv`
and are not repeated here.

- With `gc_tiled_rt` on, **refract is faster** and its picture matches the
  knob-off picture (the per-channel means agree; the CRCs differ because
  each arm's last frame falls at a different point of the animation).
- With `gc_tiled_rt` on, **shadow is slightly faster**. Mode 4 samples the
  super-tiled depth in place (`sampled from its super-tiled depth surface`), and
  shadow's knob-on picture has the same probes and mean as knob off.
- Cause: the GPU work that W12a's tiled shadow arm removes. It only became
  visible once the 3-buffer image stopped hiding it behind the display.

The run ended `not_back` because the lease's ssh key was lost at the board's
watchdog reset (the board was not hung); board.sh printed, verbatim:

`board.sh x2 gm-abw12a rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=unread record=absent back_after=?s (kexec-dev: a development run, never a row)`

### chain_open_kick on the X2: shadow and refract off against on (slice path)

Slice `tools/cts/log/2026-12-24-x2-glmark2-d540dd94-abchain/` (one boot, both
arms; measured on the Armadillo-X2, console-green for both
arms, 3 screen buffers). `chain_open_kick` keeps the mipmap chain in the open
kick. **It moved neither shadow nor refract** beyond noise, and the pictures
match in both. That is expected: both scenes are held by the display and by GPU
work, and neither takes a kick wait the knob could remove. In refract the CPU
time inside the GL call falls, but the frame does not, because that time moves
into the swap. The figures are in the slice's `cases.tsv` and are not repeated
here.

The run ended `not_back` because the lease's ssh key was lost at the board's
reset; board.sh printed, verbatim:

`board.sh x2 gm-abchain rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=unread record=absent back_after=?s (kexec-dev: a development run, never a row)`

## The W11 tiled chain on the host (`8ba73f258`, since deleted)

This section is history: the knobs of W10 and W11 and the test file it reads
are deleted (issue #24). W11, a tiled mip chain for sampled textures, default
off, landed in `8ba73f258`. Its host counts were pinned in
`tests/gc_scene_kicks_chain.rs`. Both of that file's columns, "chain off" and
"chain on", already had `gc_tiled_rt` and W10 on
(`tests/gc_scene_kicks_chain.rs:5-8`, `:30-35`), so its "chain off" column was
not `gc_tiled_rt`'s off column. `Lag` counts, `Done` in brackets (kicks,
waits outside the swap, waits in the swap):

| scene | chain off and on, C5 off | chain off and on, C5 on | RS tile-in / copy back / other, draws, tiled shadow, early depth |
|---|---|---|---|
| shadow | 2, 0, 1 (`Done` 2, 0, 0) | the same | 0 / 0 / 3, 3, 1, 1 |
| refract | 3, 2, 1 (`Done` 3, 0, 0) | 2, 0, 1 (`Done` 2, 0, 0) | 0 / 0 / 4, 12, 0, 0 |

Lines: shadow `tests/gc_scene_kicks_chain.rs:102-104` (counts) and `:109-112` (the
four columns); refract `:120-122` (counts) and `:127-130` (the four
columns), C5 off at `:127` and `:129`, C5 on at `:128` and `:130`.

Beside them, `tests/gc_scene_kicks_tiled.rs` then pinned `gc_tiled_rt` off and on:
shadow off 2 kicks, 0 waits, 1 swap wait, stream 0 / 0 / 3, 3 draws, 0 tiled,
0 early depth (`:273`); on the same with 1 tiled-shadow draw and 1 early-depth
draw (`:274`); with W10 on the same as on (`:275`). Refract off,
on and on with sample: 3 kicks, 2 waits outside the swap, 1 in it, stream
0 / 0 / 4, 12 draws, 0 tiled, 0 early depth (`:297-299`). So the chain
columns equalled the `gc_tiled_rt`-on pins (shadow `:274`, refract `:298`)
count for count; only C5 moved refract (to 2 kicks and no wait outside the
swap, `tests/gc_scene_kicks_tiled.rs:300`).

What the knob changed, in the test headers' words of that day:

- **shadow:** "the chain changes nothing (no chain of a shadowed texture); the
  depth-only pass is tiled with early depth in every column"
  (`tests/gc_scene_kicks_chain.rs:98-99`).
- **refract:** "the chain changes nothing; only C5 does (3 kicks to 2)"
  (`tests/gc_scene_kicks_chain.rs:117`); the file header said the same for
  both scenes, "Shadow and refract do not move" (`:15`).

The only scene the chain moved is terrain (its 2 RS copy backs went,
`tests/gc_scene_kicks_chain.rs:12-15`, `:92-93`); see `gc-slow-terrain.md`.
These are host counts; no X2 millisecond was taken for the chain.
