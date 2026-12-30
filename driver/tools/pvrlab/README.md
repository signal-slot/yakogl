<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# gl_test: the on-silicon GL suite

`gl_test.c` is the GL suite every board runs: each case draws through the public
GL ES API and checks pixels read back with `glReadPixels`. The Zephyr samples
`gl_test` (PowerVR), `gc_gl_test` (GC7000) and `v3d_gl_test` (V3D) call
`gl_test_run()`. The header comment lists every case.

- `gl_test_shaders.h`, `gl_test_shaders_es100.h`: the GLSL sources the cases
  use, generated from `tools/shaders/` by `gen_gl_test_shaders.py`. The offline
  shader tables match sources by SHA-256, so never edit them by hand: change the
  file under `tools/shaders/`, then regenerate.
- `runner/`: the gl_test runner (Rust, the crate `yakogl-gltest-runner`), the
  walk `gl_test_run()` calls after its bring-up: which cases run (the
  regression set `SET_ORDER`, the list `gl_test_set_list()` stored, one case),
  the skips by name, each case's `skipped` / `SKIP` / `PASS` / `FAIL` /
  `TIMEOUT` line, the tally a board's record reads and the `gl_test: all:`
  line. The case bodies stay C and are called through FFI; a case moves to
  Rust later by replacing its function and its arm of the C switch. Every
  build that links `gl_test.c` links the runner: the Zephyr images and the
  host harness through `libyakogl.a`'s `gl-test-runner` feature, panthor-gltest
  as a crate dependency. `cargo test -p yakogl-gltest-runner` pins the lines
  and the count on the host.

On the PowerVR a second fence timeout in one run ends it with the line
`gl_test: FAIL case N <name>: second fence timeout in one run (2 timeouts); the run ends`;
the later cases print `not run` and the run returns nonzero. Cases 175 and 217
wait with the backend's 20 s fence wait, so the render service's 10 s stop
decides first.

`tools/check.sh` compiles `gl_test.c` on the host for the PowerVR and GC7000
arms, and runs `gen_gl_test_shaders.py --check`, which regenerates both headers
and refuses a drift against the committed ones. The directory name is historical:
it once held a Linux kernel-module harness for the PowerVR, now removed.

## Case 217 (`forcedpr`): a forced partial render, read back whole

The minimal repro of the firmware's partial render (issue #3; design:
`docs/notes/pvr-render-pool.md`, "Design: the firmware's partial render", "The
first board measurement", step 1). PowerVR only. Case 175 (`refusehang`) shows
a refused grow; this case checks the picture. In one kick, with the global free
lists capped at 512 pages (`CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=512`:
no grow is possible), it draws `CONFIG_GL_TEST_FORCEDPR_LAYERS` (default 256)
overlapping 512x512 rectangles into a 1024x1024 target with a 16-bit depth
buffer and the depth test on (LESS). Each rectangle has its own colour and a
distinct, scrambled depth, so the winner at a pixel is not the last one drawn
and a partial render in the middle of the draw must keep the depth it has
already tiled. The parameter data of the frame exceeds the list. The case
reads the whole buffer back and compares it, pixel for pixel (a channel may
differ by 1), with the image it computes from the layers' rectangles, colours
and depths; a pixel no rectangle covers is the opaque black clear.

It prints one verdict line:

```
gl_test: forcedpr: PASS|FAIL stopped|FAIL pixels|NOT EXERCISED: N layers: requests R (served S, refused F), notices O, stop C, partial renders P, GPU recoveries H
gl_test: forcedpr: D of 1048576 pixels differ; first at (x,y) from the bottom left: got 0x... want 0x...
```

`partial renders` is the UPDATE_STATS count the driver keeps
(`pvr_render_fl_counters`, word 8) and `GPU recoveries` the firmware's HWR
count (`pvr_render_hwr_recoveries`), both as deltas over the case. PASS needs
the image equal, a partial render (P >= 1), stop 0 and 0 recoveries. A frame
that completed without a partial render did not reach the mechanism: NOT
EXERCISED, a failure; raise the layers.

- **Knob off (the known negative).** The geometry phase runs out of parameter
  memory with nothing to render, the kick never completes, and the render
  service ends the run at its 10 s stop (cause 4; cause 2 with the grow knob).
  The case then sees stop != 0, prints `FAIL stopped` without reading the
  buffer and returns a failure; the stop's record and `GPU recoveries` are the
  board record.
- **Knob on** (`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=y`): the kick
  completes with P >= 1 and 0 recoveries, and the image is equal.

**It is not in the default list and must not join it until the knob lands on:**
with the knob off it hangs by design (the 10 s stop). Run it by number
(`CONFIG_GL_TEST_CASES="217"`, or `gl_test_set_list`).

**The two images** come from `driver/tools/pvrlab/forcedpr-images.sh <out-dir>`
(`--dry-run` prints the two `west build` argument lists and needs nothing;
`--layers N` sets the layer count). Both are the `gl_test` sample for
`verdin_am62p/am62p54/a53` with `CONFIG_GL_TEST_CASES="217"`,
`CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=512` and the board's watchdog
self-arm (`CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`,
`CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`, what `tools/board.sh` wants), and
differ in one line:

| image | knob | expected |
|---|---|---|
| `<out-dir>/off` | `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=n` | `FAIL stopped`, stop cause 4 (or 2) |
| `<out-dir>/on` | `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=y` | `PASS` (once the frame side lands) |

It needs `ZEPHYR_WS` (and `WEST_VENV`) as `tools/cts/common-images.sh` does and
`driver/src/fw/pvr_fw_blob.h` (`driver/tools/mkfwblob.sh`). Run an image with
`tools/board.sh am62p run <out-dir>/<off|on>/zephyr/zephyr.bin <logdir>`.

## Case 220 (`lodtime`): a 1:1 quad, LINEAR against LINEAR_MIPMAP_LINEAR

Answers the question of `docs/notes/v3d-terrain-gpu.md` ("Fix candidates after
the fix", 1): does a draw that reaches level 0 only cost less when sampled with
`GL_LINEAR` than with `GL_LINEAR_MIPMAP_LINEAR` (terrain's blur jobs 7 and 8)?
A 512x512 RGBA8 texture of one colour with its whole chain is drawn over a
512x512 framebuffer, a 1:1 mapping, so the level of detail is 0 everywhere. It
runs 100 draws with each `GL_TEXTURE_MIN_FILTER`, each run started and ended
by a `glFinish`, and prints:

```
gl_test: lodtime: LINEAR: 100 draws, N ms (X.XX ms a draw)
gl_test: lodtime: LINEAR_MIPMAP_LINEAR: 100 draws, M ms (Y.YY ms a draw)
gl_test: lodtime: mipmap/linear time ratio R.RR
```

Log only; the checks are the link, the framebuffer, the centre pixel of each
run (the texture's colour) and no GL error. All three GPUs. It is a
measurement, not in the default list: run it by number
(`CONFIG_GL_TEST_CASES="220"`, or `gl_test_set_list`). Board figures go into
`docs/notes/v3d-terrain-gpu.md`, not here.

With `CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y` (default n, docs/notes/pvr-hwperf.md)
case 216 calls `pvr_fw_hwperf_drain()` outside its timed span: once before the
first measured frame (the mark), then `pvr_fw_hwperf_drain_join()` once after
each measured frame (20 drains inside the one begin/end block, each with a
fresh clock pair, so the 64-kick post-time ring holds every kick drained; the
drains' console time is taken out of `ms a frame`, but the `per frame: ... wall`
counter line still spans them). With the knob off the case makes no HWPerf call. Read the lines between
`pvr-hwperf-case216: begin` and `pvr-hwperf-case216: end`: `pvr-hwperf: from=...
widx=... fw_drops=... err=...` and `pvr-hwperf lane=ta|3d tasks=... gpu_ns=...
k2s_ns=...`. The first call only moves the drain's start mark.

The measured drain is `pvr_fw_hwperf_drain_join()`: just before the first
measured frame the case reads a clock pair (`cntvct_el0` and `cntfrq_el0`,
`RGX_CR_TIMER`, `pvr_fw_hwperf_clock()`), and the render keeps each kick's post
time by its `seq` (the Cargo feature `pvr-hwperf`, which the same knob turns
on). The drain then measures each task's kick-to-start from its own kick (the
packet's `ext_job_ref` is the kick's `seq`) instead of from the firmware's last
background-task stamp. How to read it, in the case's log:

```
pvr-hwperf-case216: drain begin: k2s source fw-bgstart (the mark only, not measured)
pvr-hwperf-case216: drain end: k2s source joined to each kick (...)
pvr-hwperf-k2s: source=own-kick|fw-bgstart|mixed|none ref_n=N fb_n=M neg_n=K k2s_ns=... clock_cpu_hz=... clock_core_hz=...
pvr-hwperf kick seq=S lane=ta|3d src=ref|fb k2s_ns=... gpu_ns=...     (the first 32 tasks)
```

`source=own-kick` is what you want: every task joined (`fb_n=0`), and the
`k2s_ns` of the `lane=` lines is then the time from the kick's post to the
GPU's start. `ref_n` counts tasks joined to their own kick, `fb_n` those that
fell back to the background stamp (ref 0, a post time the 8-slot ring had
overwritten, or no post time because the image lacks `pvr-hwperf`), `neg_n`
those whose post time lay after the start (a clock-pair mismatch: do not trust
the join then). `source=fw-bgstart` means no kick was joined; `mixed`, some.
The `pvr-hwperf:` and `pvr-hwperf lane=` lines keep their format; the lane
lines' `k2s_ref_n=` and `k2s_fb_n=` say the same per lane.

## Case 221 (`instmix`): a mixed-divisor instanced draw with `gl_InstanceID`

dEQP's `instanced.{draw_arrays,draw_elements}_instanced.mixed` shape in one
case (code and shader in `gl_test_instmix.inc`, which `gl_test.c` includes: the
case needs that file's static helpers, so it is not a separate translation
unit). A per-vertex position, an attribute with divisor 1 and one with divisor
3, 4 instances, drawn once with `glDrawArraysInstanced` and once with
`glDrawElementsInstanced`. The vertex shader puts instance `gl_InstanceID` in
quadrant `(id & 1, id >> 1)` of the 64x64 target and colours it
`r` = divisor-1 value `{1, .5, .25, .75}`, `g` = divisor-3 value `{.25, 1}[id / 3]`,
`b` = `gl_InstanceID / 4`. One pixel per instance is read back (tolerance 3):

| draw | pixel (top-down) | R G B A |
| --- | --- | --- |
| instance 0 | (16,48) | 255 64 0 255 |
| instance 1 | (48,48) | 128 64 64 255 |
| instance 2 | (16,16) | 64 64 128 255 |
| instance 3 | (48,16) | 191 255 191 255 |

Log, for each of `arrays` and `elements`, four lines
`gl_test:   <kind>: instance N  (x,y) = 0x........  want 0x........  ok  [check C]`
and the case ends without a `MISMATCH`. Run it by number (SEL = 221 minus the
image's first case number in a sweep image; `CONFIG_GL_TEST_CASES="221"` or
`gl_test_set_list` otherwise). Opt-in, not in the default list.

It passes only where the back end takes both divisors in one instanced draw: the
V3D, and the GC7000UL once its stream divisor (V1 of
`docs/notes/instanceid-per-draw.md`) is on. On a back end that takes divisor 1
only, the GL core draws instance by instance and `gl_InstanceID` reads 0 in each
draw: the GC refuses the draw (V0, a GL error or a MISMATCH on every instance but
0), or a back end that does not refuse draws wrong. Case 141 (`es3instdiv`) is
the divisor-2 case on its own.

## Case 244 (`w128tex`): two-plane RGBA32 textures on the GC7000UL

The board check of `docs/notes/gc-128bit-swizzle.md` section 6, for the session
that first draws a two-plane texture on the i.MX8MP (code, values and the
check numbering in `gl_test_es3_w128tex.inc`, included by `gl_test.c` like
instmix). Four 4x4 NEAREST textures with a distinct value in every lane of
every texel are drawn over the 64x64 target and compared bit for bit in the
shader: RGBA32F through a `sampler2D`, RGBA32UI through a `usampler2D` and
RGBA32I through an `isampler2D` (values above 2^24, negatives), and GL_RGB32F
whose sampled alpha must be 1.0. Each texel must read 0xffffffff; a byte 00
names the lane that read a wrong value. Then the RGBA32UI texture with
`GL_TEXTURE_SWIZZLE_R`/`_B` swapped is drawn: the interim guard refuses it by
name until the swizzle key lands, so no pixel changes and `glGetError` is
`GL_NO_ERROR`. One verdict line per sub-check:

```
gl_test: w128tex: rgba32f sampler2D: PASS (16 of 16 texels)
gl_test: w128tex: rgba32ui usampler2D: PASS (16 of 16 texels)
gl_test: w128tex: rgba32i isampler2D: PASS (16 of 16 texels)
gl_test: w128tex: rgb32f sampler2D, alpha 1.0: PASS (16 of 16 texels)
gl_test: w128tex: swizzle refused: PASS (0 of 4096 pixels changed, GL_NO_ERROR 0x0)
gl_test: w128tex: 5 of 5 sub-checks pass
```

On the board with no console the CASE record carries the first bad check:
1-16 rgba32f, 17-32 rgba32ui, 33-48 rgba32i, 49-64 rgb32f (texel ty * 4 + tx
is check base + that), 65 the swizzle draw's GL error, 66 the pixels it
changed. It needs the image with item gc-w128-flip (RGBA32F/UI/I in
`GC_SAMPLED_TEXFMTS`): before it the first four sub-checks fail and the
swizzle one passes only because the class itself is refused. When the swizzle
key lands, sub-check 5 must turn into a drawn check. GC7000 only, SKIP by name
on the other GPUs and in an ES 2.0 library. Opt-in, by number:

```sh
tools/cts/imx8mp-gltest-build.sh w128tex-<sha> 244
SEL=0 BOARD_BOOT=uboot-mmc tools/board.sh imx8mp run $IMX8MP_IMG_OUT/w128tex-<sha>/zephyr/zephyr.bin <logdir> w128tex
```

## Case 245 (`mrt4`): the fourth colour target on the V3D and the PowerVR

The board check of `docs/notes/mrt4-v3d-pvr.md` section 4 (plan #368, RC14; code
in `gl_test_es3_mrt4.inc`, included by `gl_test.c` like divmix). Four 64x64
`GL_RGBA8` texture attachments, `glDrawBuffers(4, ATT0..ATT3)`: part 1 clears
each draw buffer with `glClearBufferfv` (grey, light red, light green, light
blue), part 2 draws one quad of a four-output fragment shader (red, green, blue,
yellow; attachment 3 yellow is the proof of the fourth target); each is read back
at the centre. The one recorded check is the fail mask (bits 0-3 the clear, 4-7
the draw, bit n attachment n). The `GL_NONE`-slot parts of the note are not in
the body yet. Lines to read:

```
gl_test:   mrt4 clear attachment N = 0x........ want 0x........
gl_test:   mrt4 draw attachment N = 0x........ want 0x........
gl_test:   mrt4 fail mask (...)  = 0  want 0  ok  [check N]
gl_test: case 245 mrt4: PASS
```

The harness prints the PASS/FAIL line. Where `GL_MAX_DRAW_BUFFERS` or
`GL_MAX_COLOR_ATTACHMENTS` is below 4 (every image without the draw-target
knob) it prints `gl_test: case 245 mrt4: SKIP (GL_MAX_DRAW_BUFFERS N < 4)` and
the Pi 4 image's verdict line reads `v3d_gl_test: case 245 SKIP`. Opt-in, by
number (`CONFIG_V3D_GL_TEST_CASE=245` on the Pi 4, `CONFIG_GL_TEST_CASE=245` on
the AM62P).

## Case 248 (`tearbars`): moving bars and a frame counter for a camera

Made for the AM62P's tear check (`docs/notes/am62p-flip-latch.md`, "Camera
look procedure"): glmark2's scenes move little and are dark, so a torn frame
on the panel would not show in them. The case opens a 1024x600 XRGB8888 window
(`-DGL_TEST_TEAR_W`, `-DGL_TEST_TEAR_H`), a back-buffered one that the OSAL
presents where it can, and draws 600 frames (`-DGL_TEST_TEAR_FRAMES`, through
`EXTRA_CFLAGS`) with the plain `eglSwapBuffers` and the default swap interval:

- a white background and eight black bars 48 pixels wide, 128 apart, that move
  right by 64 pixels (1/16 of the width) a frame, wrapping: consecutive frames
  put the bars at opposite phases;
- in the top 32 rows a frame counter: 16 cells of 64 pixels, most significant
  bit at the left, black = 1.

A torn frame shows as bars at one phase above a horizontal line and at the other
below it; the counter says which two frames the exposure caught.

The case passes on its own: no GL error, one pixel of a bar black and one of the
background white in the last frame (read before its swap), every swap
`EGL_TRUE`. It ends with

```
gl_test: tear: frames 600, ms T, swaps 600, display_busy waits n/a
gl_test: tear: dss vsyncs V
```

`waits` is `n/a`: no API exposes how often a swap waited for the display. The
second line appears where the sample links `pvr_sample_vsync_count` (the AM62P
images) and counts the DSS's vertical periods since boot. SKIP by name when the
pool has no buffer for the window. It is not in the default list: run it by
number (`CONFIG_GL_TEST_CASES="248"`, or `tools/cts/common-images.sh --cases
248 am62p tools/cts/common-tree.txt <img-dir> GT`).

## Case 268 (`prordinary`): ordinary frames keep their clear

The check for frames with no partial render (issue #3). PowerVR only. With
`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER` on, the kick's partial-render block
(`frag_pr`) is filled for eligible frames and points at the SPM scratch. An
ordinary frame must still show its clear wherever no draw covers a pixel, not
what the scratch holds. Case 217 cannot see that: every frame it judges had a
partial render.

The target is case 217's: a 1024x1024 RGBA8 texture with a 16-bit depth buffer,
so the two use the same scratch. There are four frames, one kick and one
`glFinish` each, and each is read back whole and compared exactly:

| frame | what it does | shows a lost clear |
|---|---|---|
| 1 | a clear only | yes |
| 2 | another clear and one quad: most tiles untouched, some partly covered | yes |
| 3 | a third clear and a 4-pixel bar across every tile row: every tile touched, each with uncovered pixels | yes |
| 4 | no clear, one quad in front: the rest of frame 3 must be kept | no |

Frame 4 inherits frame 3's pixels. Its expected image is the ideal one, not
frame 3 as read back, so it repeats what frame 3 got wrong. For each frame the
log also counts the uncovered pixels that differ, apart for tiles a draw of the
frame touched and tiles none did.

PASS needs all four frames read and equal, and no stop, fence timeout, GPU
recovery or GL error. The partial-render count (expected 0) and the scratch are
printed and do not enter the verdict; a count other than 0 means the frames were
not ordinary. A knob-off build runs the same frames. It is not in the default
list: run it by number (`CONFIG_GL_TEST_CASES="268"`, or `gl_test_set_list`).

**The scratch line** says what the SPM scratch of the last kick given a filled
`frag_pr` holds: the dwords that are zero, that equal frame 1's clear, and the
others.

```
gl_test: prordinary: scratch: not read (R), partial-render option on|off
gl_test: prordinary: scratch: N dwords: zero Z, clear 0xff804020 C, other O, first other [I] = 0x...
```

`not read (-2)` means no kick was given a filled `frag_pr`. That is expected
with `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER` off.

The scratch is kept for the whole boot and never cleared, so a case 217 run
earlier in the same boot shows in it. That is the stronger test when case 217
really had a partial render: case 268's kicks then point at a scratch that holds
another picture, not the zeros of a new one. That needs the 512-page cap:

```
tools/cts/pr-session.sh <name> --knob on --cap-pages 512 --cases 217,268
```

A recorded run of both forms, with and without the cap, is in
`tools/cts/log/2026-12-30-am62p-gltest-7b443bde-pr-final217/`.
