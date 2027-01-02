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
a refused grow; this case checks the picture. Run it with the global free lists
capped at 512 pages (`CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=512`: no
grow is possible). A frame is n overlapping 512x512 rectangles in a 1024x1024
target with a 16-bit depth buffer and the depth test on (LESS). Each rectangle
has its own depth rank in a scrambled order, so the winner at a pixel is not the
last one drawn, and a partial render in the middle of the draw must keep the
depth it has already tiled. Colours repeat every 256 layers.

**The sweep.** Each step clears, draws n rectangles and calls `glFinish` once
(one kick a step).

- n starts at `CONFIG_GL_TEST_FORCEDPR_LAYERS` (default and range: its entry in
  `driver/samples/zephyr/gl_test/Kconfig`).
- Each further step takes n + n / 4 (integer division), at least n + 1, at most
  4093.
- The sweep ends after the first step in which the firmware ran out of
  parameter memory (a grow request, served or not, or an out-of-memory notice
  alone, as at the capped list), the driver stopped, a fence wait timed out or
  the GPU was recovered; otherwise after the 4093 step.

Only the last step is read back. The case compares the whole colour buffer with
the image it computes from the layers (a channel may differ by 1; a pixel no
rectangle covers is the opaque black clear). It then samples the depth texture
into the 64x64 window and compares each sample with the winning layer's depth
(within 2 of 255). An ES 2.0 library without `GL_OES_depth_texture` checks the
colour only. After a stop, a fence timeout or a GPU recovery nothing is read
back.

**The printed lines.** One line a step, where `<outcome>` is `asked for a grow`,
`out of memory at the list's maximum (no grow request)` or `no grow request`:

```
gl_test: forcedpr: step S: N layers: <outcome>
```

After the sweep, only with the partial-render knob on, what the SPM scratch
holds (`clear` counts the dwords equal to the opaque black clear), or why it was
not read. It is a diagnostic and does not enter the verdict:

```
gl_test: forcedpr: scratch: D dwords: zero Z, clear 0xff000000 C, other O, first other [I] = 0x........
gl_test: forcedpr: scratch: not read (E)
```

Then the verdict line, and after it up to one line each for a colour and a depth
mismatch (`(steps)` is `step` when S is 1):

```
gl_test: forcedpr: <verdict>: N layers (S steps): requests R (served V, refused F), notices O, stop C, partial renders P, GPU recoveries H
gl_test: forcedpr: D of 1048576 pixels differ; first at (x,y) from the bottom left: got 0x........ want 0x........
gl_test: forcedpr: D of 4096 depth samples differ; first at window pixel (x,y) from the top left: got G want W (of 255)
```

A target that fails to set up prints `gl_test: forcedpr: FBO incomplete`.

N is the last step's layer count. The other numbers cover the whole sweep:
`requests`, `notices` and `partial renders` are deltas of the driver's free-list
counters (`pvr_render_fl_counters`; `partial renders` is the firmware's
UPDATE_STATS count), `stop` is the driver's stop cause (0: none) and
`GPU recoveries` is the delta of the firmware's HWR count
(`pvr_render_hwr_recoveries`). UPDATE_STATS can arrive after the fence, so when
nothing failed and P has not moved, the case serves the render service and
polls for up to 1 s before the verdict.

`<verdict>` is the first of these that applies:

| verdict | meaning |
|---|---|
| `FAIL stopped` | the driver's stop cause is not 0 |
| `FAIL fence timeout` | a fence wait timed out |
| `FAIL GPU recovery` | the firmware recovered the GPU during the case |
| `FAIL pixels` | the colour differs |
| `FAIL depth` | the colour matches and a depth sample differs |
| `NOT EXERCISED` | no partial render was counted, so the mechanism was not reached |
| `PASS` | none of the above |

The case returns success only with the colour and depth equal, a partial render,
no stop, no fence timeout and no GPU recovery.
`NOT EXERCISED` after the 4093 step means the frame fitted the list, and one
that ended on `asked for a grow` means the list could grow: check the cap in
both cases.

- **Knob off (the known negative).** The geometry phase runs out of parameter
  memory with nothing to render. At the 512-page cap the firmware sends the
  out-of-memory notice alone and the driver stops at once (cause 2); where the
  firmware asks for a grow that is refused, the 10 s stop ends it (cause 4).
  Either way the verdict is `FAIL stopped`.
- **Knob on** (`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=y`): at the cap the
  driver waits for the firmware's partial render instead of stopping (still
  bounded by the 10 s stop), and the expected verdict is `PASS`. It passes at
  the default background placement, D
  (`tools/cts/log/2026-12-30-am62p-gltest-08ae0984-pr-217/`,
  `tools/cts/log/2026-12-30-am62p-gltest-7b443bde-pr-final217/`).

**It is not in the default list and must not join it until the knob lands on:**
with the knob off it stops the run by design. Run it by number
(`CONFIG_GL_TEST_CASES="217"`, or `gl_test_set_list`).

**The two images** come from `driver/tools/pvrlab/forcedpr-images.sh <out-dir>`
(`--dry-run` prints the two `west build` argument lists and needs nothing;
`--layers N` sets the sweep's start). Both are the `gl_test` sample for
`verdin_am62p/am62p54/a53` with `CONFIG_GL_TEST_CASES="217"`,
`CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=512` and the board's watchdog
self-arm (`CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`,
`CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`, what `tools/board.sh` wants), and
differ in one line:

| image | knob | expected |
|---|---|---|
| `<out-dir>/off` | `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=n` | `FAIL stopped`, stop cause 2 |
| `<out-dir>/on` | `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=y` | `PASS` |

It needs `ZEPHYR_WS` (and `WEST_VENV`) as `tools/cts/common-images.sh` does and
`driver/src/fw/pvr_fw_blob.h` (`driver/tools/mkfwblob.sh`). Run an image with
`tools/board.sh am62p run <out-dir>/<off|on>/zephyr/zephyr.bin <logdir>`.

## Case 271 (`prvariants`): forced partial renders on other targets

Case 217 forces a partial render on one target only. The back end also has a
scratch-load shader for two output dwords (RGBA16F) and one for 4 samples
(`src/pvr/spm.rs`, `spm_load_for`), and its scratch follows the target's size.
This case (issue #2) draws case 217's layers on those targets. PowerVR only.

| arm | target | first layer count | partial renders wanted |
|---|---|---|---|
| `a` | RGBA8, 800x600, one sample | `CONFIG_GL_TEST_FORCEDPR_LAYERS` | 1 |
| `b` | RGBA16F, 1024x1024, one sample | the same | 1 |
| `c` | RGBA8, 1024x1024, 4 samples, resolved by `glBlitFramebuffer` | the same | 1 |
| `d` | RGBA8, 1024x1024, one sample | three times that (at most 4093) | 2 |
| `e` | RGBA16UI, 1024x1024, one sample; only when selected | `CONFIG_GL_TEST_FORCEDPR_LAYERS` | 1 |
| `f` | two RGBA8 attachments, 1024x1024, one sample; only when selected, alone | the same | none: a stop is expected |
| `g` | RGBA8, 1024x1024, one sample, in a reused scratch slot; only when selected | the same | 1 |
| `h` | a 16-bit depth texture, 1024x1024, no colour attachment; only when selected | the same | 1 |
| `i` | RGBA8, 1024x1024, one sample, in a reused slot that kept its memory; only when selected | the same | 1 |

Every arm has a depth buffer and depth test LESS. Arm `h` has layers of its own
(below); in the others the rectangles are 512x512 at
whole pixels inside the target (x = 173k mod (width - 512), y = 97k mod
(height - 512)), so arm `c`'s resolved picture is exact. Arm `b`'s colours have
11 significant bits a channel, each channel in its own power of two, so a lost
or swapped half shows. The colour is read back whole and compared; a channel may
differ by 1 (arm `b`: by 1 in the half's last place). The depth is not read back but in arm `h`:
a lost depth shows as a wrong winner. The sweep ends at the first step that ran
out of parameter memory, so arm `d` reaches two partial renders only when
`CONFIG_GL_TEST_FORCEDPR_LAYERS` is not far below that point (its default is
past it at the 512-page cap).

**Building.** As case 217's knob-on image, plus `CONFIG_YAKOGL_MSAA_FBO=y` for
arm `c`. With `MODS` and the environment of `tools/cts/pr-configs/README.md`,
"Building with a fragment":

```sh
(cd "$ZEPHYR_WS" && west build -p always -b verdin_am62p/am62p54/a53 \
    -d <build> <repo>/driver/samples/zephyr/gl_test -- \
    -DZEPHYR_MODULES="$MODS" -DYAKOGL_DIR=<repo> \
    -DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y -DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n \
    '-DCONFIG_GL_TEST_CASES="271"' -DCONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=y \
    -DCONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=512 -DCONFIG_YAKOGL_MSAA_FBO=y)
```

`CONFIG_GL_TEST_PRVARIANTS_ARMS` (default `"abcd"`) picks the arms:
`'-DCONFIG_GL_TEST_PRVARIANTS_ARMS="c"'` runs arm `c` alone, in a fresh boot.
Arms `e` to `i` run only when named there; `e` and `f` need an ES 3.0 library, `h`
depth textures (ES 3.0 or `GL_OES_depth_texture`).

**Arm `e`** checks the partial-render state of an integer target of two dwords.
Its pixels are four 16-bit integers, each channel in its own quarter of the range
(R below 0x4000, G from 0x4000, B from 0x8000, A from 0xc000), so the four differ
in every pixel. They are read back with `GL_RGBA_INTEGER` and must be equal; the
mismatch line counts the two dwords separately, as arm `b`'s does.

**Arm `f`** asks what a frame without partial-render state does when it runs out of
parameter memory. The back end makes no such state for two colour attachments, so
the kick carries no 3D_PR and the expected outcome is the driver's 10 s stop, with
a line that names the kick (`render: kick N, the oldest that did not complete, has
no partial-render state (2 colour store(s); several colour attachments): it queued
no 3D_PR`). The missing state does not leave the sweep out here. Attachment 0 has
case 217's colours, attachment 1 their complements in R, G and B. The verdict is one
of:

| arm `f`'s verdict | meaning |
|---|---|
| `STOPPED` | the driver stopped: the expected outcome |
| `COMPLETED with right pixels` | memory ran out, the kick completed, both attachments are right |
| `COMPLETED with wrong pixels` | the same, and an attachment differs: colour was lost without a stop |
| `NOT EXERCISED` | no step ran out of memory |
| `FAIL ...` | a fence timeout, a GPU recovery or a GL error, as below, or `FAIL pixels`: wrong before memory ran out |

None of them is a `PASS`, so the case itself reports a failure, and
`tools/cts/pr-verdict.py --expect stop --arms f` judges the log. The stop leaves the
driver unusable: `"f"` must be the whole selection (the case refuses it beside
another letter) and case 271 the image's only case.

**Arm `g`** forces the partial render in a scratch slot that was reused. The back
end keeps four scratches (`PR_SCRATCH_SLOTS` in `src/pvr/backend.rs`), one for each
size, sample count and load shader; a fifth combination takes over the least
recently used one whose kicks have completed. Before its sweep the arm draws one
layer and a `glFinish` into each of these, all RGBA8 with a 16-bit depth buffer:

1. the 1024x1024 target, which then owns a slot;
2. 96x80, 128x96, 160x112 and 192x128, which then own all four, the target's included;
3. the target again, which takes over the slot of 96x80.

After each it asks the back end whether the last filled scratch has that frame's
size. If not, a line names the step, the sweep is left out and the verdict is
`NOT EXERCISED`. The order holds whatever the slots had before. The back end does
not report which slot a kick used: that step 3 reuses one follows from
`pr_scratch_for`, not from a printed line. The picture is case 217's.

**Arm `h`** runs a frame that stores no colour out of parameter memory: the kind of
frame that draws a shadow map. Its kick has no scratch and no partial-render
state of its own, and the driver queues a byte copy of its 3D command as the 3D_PR.
What has to survive is the depth. The target is a grid of 8x8 cells of 128x128, and
one frame draws, in this order, all at depth test LESS:

1. the opening: a quad on every cell, at the cell's own depth, but far behind on a
   late cell;
2. the sweep's 512x512 layers, behind every cell's own depth and in front of the late
   cells' opening, above the bottom row of cells only;
3. the closing: a quad on every late cell, at the cell's own depth.

Memory runs out in step 2, so the opening comes before the partial render and the
closing after it. Every cell ends at its own depth, and each region names the side
that was lost:

| region | nearest | if that side is lost |
|---|---|---|
| early: half the cells above the bottom row | the opening | a layer or the clear |
| early only: the bottom row | the opening, which alone covers it | the clear |
| late: the other half | the closing | a layer or the far opening |

Every frame would leave the same picture, so a frame that only clears the texture to
depth 0 runs before each: a tile that is not stored reads 0, which no cell has.

A frame of its own then samples the depth texture, texel for texel, into an RGBA8
target (the depth's high byte in red, the low byte in green), which is read back whole
and compared, within 16 counts of 65535; two cells' depths are at least 256 apart. The
same read-back runs once before the sweep, on a frame with no layers: if that is wrong
already, the verdict is `FAIL depth` with 0 steps and the partial render is not the
cause. The picture would also be right without a partial render, so `PASS` needs the
count, as in the other arms.

**Arm `i`** is arm `g` where the slot the target takes **keeps its scratch memory**.
`pr_scratch_for` replaces a slot's memory only when it is smaller than the new
scratch; else it zeroes it and writes it in place. The order is arm `g`'s, with a
larger first other size:

1. the 1024x1024 target, whose scratch is 4194304 bytes;
2. 1088x1024 (4456448 bytes, rows 1088 pixels apart), then 128x96, 160x112 and
   192x128;
3. the target again, which takes over the slot of 1088x1024 and its memory.

The 1088x1024 frame draws the sweep's layers until memory runs out, so a partial
render leaves that layout's pixels in the scratch before it is taken over. The
picture of the sweep is case 217's.

The log shows it in three lines; without them the sweep is not run:

```
gl_test: prvariants: arm i: 1088x1024: N layers, P partial renders; D of its 1114112 scratch dwords are not 0
gl_test: prvariants: arm i: sizes before the sweep: 1024x1024, 1088x1024, 128x96, 160x112, 192x128, 1024x1024: each kick got a scratch of its size
gl_test: prvariants: arm i: the 1088x1024 slot (4456448 bytes of scratch) went to 1024x1024 (4194304 bytes): the back end held K KiB before that kick and K KiB after it: the slot kept its memory
```

The test cannot read a scratch's address: "kept its memory" follows from the KiB
the back end holds (`pvr_backend_pool_owners`, which also prints its `pool owner`
lines twice), which are 256 fewer had a 1024x1024 scratch replaced the larger
one. The host test `tests/pvr_pr_scratch_reuse.rs` runs the two arms' orders
through the real back end and sees the address: kept in arm `i`'s, another one in
arm `g`'s. If the KiB differ, or the 1088x1024 frame left no partial render, a line
says so, the sweep is left out and the verdict is `NOT EXERCISED`.

`tools/cts/pr-session.sh <name> --leg 270-e-on`, `--leg 270-f-on`, `--leg 270-g-on`,
`--leg 270-h-on` and `--leg 270-i-on` build, run and judge the five arms, each in a
boot of its own.

**Arm `c` and GPU memory.** At 1024x1024 the arm needs about 57 MiB: 4 for the
colour, 16 each for the sample store, the depth and the scratch, 4 for the
resolve's target and 1 for the vertices. The AM62P's render pool is 59200 KiB, and
the driver's own buffers come out of it too. This is computed, not measured. Expect
`NOT EXERCISED` there, and build the arm alone with
`-DCONFIG_GL_TEST_PRVARIANTS_MSAA_SIZE=704` (about 27 MiB; range 640 to 1024) to
run the 4-sample shader. The back end keeps each arm's scratch for the
whole boot, so after `a` and `b` even that may not fit.

**The printed lines.** An arm first draws one layer, to see whether a kick into
its target gets partial-render state; without it the frame that runs out of memory
could only stop the driver, so the sweep is left out and the next arm runs. (Arm
`h` has no such state to ask for and reads its depth back instead.) Then
one line a step (outcomes as case 217's), up to one mismatch line (arm `h`: a count
for each read-back, and a second line when it is not 0), and the arm's
verdict line; after the arms, the total:

```
gl_test: prvariants: arm A: the kick got no partial-render state (no SPM scratch of B bytes: no room in the render pool?); the sweep was not run
gl_test: prvariants: arm g: step T (<which>): the WxH kick got no scratch of its size (want B dwords, last filled D, rc E); the sweep was not run
gl_test: prvariants: arm g: sizes before the sweep: 1024x1024, 96x80, 128x96, 160x112, 192x128, 1024x1024: each kick got a scratch of its size
gl_test: prvariants: arm A: step S: N layers: <outcome>
gl_test: prvariants: arm A: D of T pixels differ; first at (x,y) from the bottom left: got 0x........ want 0x........
gl_test: prvariants: arm b: D of T pixels differ (dword 0, RG: E; dword 1, BA: F); first at (x,y) from the bottom left: got 0x........ 0x........ want 0x........ 0x........
gl_test: prvariants: arm e: (as arm b)
gl_test: prvariants: arm f: attachment I: D of T pixels differ; first at (x,y) from the bottom left: got 0x........ want 0x........
gl_test: prvariants: arm h: <before|after> the sweep: D of T pixels differ in depth: early E, early only O, late L
gl_test: prvariants: arm i: (the lines of arm g with its letter, and the two under "Arm `i`" above)
gl_test: prvariants: arm h: <before|after> the sweep: the wrong pixels hold: the clear C, a filler layer F, a late cell's opening P, the frame before (0) B, not drawn by the read-back U, other X; first at (x,y) from the bottom left: got V want W (of 65535), word 0x........
gl_test: prvariants: arm A (<target>): <verdict>: N layers (S steps): requests R (served V, refused F), notices O, stop C, partial renders P (want W or more), GPU recoveries H
gl_test: prvariants: arm A (<target>): NOT SUPPORTED: <reason>
gl_test: prvariants: arm A (<target>): not run: <reason>
gl_test: prvariants: P of S selected arms passed (arms "abcd")
```

The numbers mean what they mean in case 217's line, counted for this arm alone
(from after its kicks before the sweep); `partial renders` is taken before the
read-back. Arm `b`'s words are the pixel's two dwords, a half in each 16 bits, R
and B in the low ones; arm `e`'s are the same with a 16-bit integer in each half.
`<verdict>` is the first that applies (arm `f`: the table above):

| verdict | meaning |
|---|---|
| `FAIL stopped`, `FAIL fence timeout`, `FAIL GPU recovery` | as in case 217; the case ends here |
| `FAIL GL error` | setup, a draw or the read-back failed (the error is on its own line) |
| `NOT EXERCISED`, 0 steps | the kick got no partial-render state (arms `g` and `i`: a step before the sweep) |
| `FAIL pixels` | the picture differs |
| `FAIL depth` | arm `h`: the depth differs; with 0 steps, already before the sweep |
| `NOT EXERCISED` | fewer partial renders than the arm wants |
| `PASS` | none of the above |

`NOT SUPPORTED` (an ES 2.0 library, for arm `h` one without `GL_OES_depth_texture`,
`GL_MAX_SAMPLES` below 4, or a program of arm `e`, `f` or `h` that does not link) is not a pass. The
arms after a stop, a timeout or a recovery are named `not run`; so is an arm that
would start more than 80 s into the case, because the image feeds the board's
watchdog for 150 s only. The case returns success only when every selected arm
passed. With the partial-render knob off the first arm ends in `FAIL stopped`,
by design, so it is **not in the default list**.

`tools/cts/forcedpr-expected.py --arm a|b|c|d|e|g|h|i [--layers N] [--size S]` computes
an arm's expected image on the host.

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

## Case 284 (`lodbound`): no draw shows a mipmap level above its bound

The check of what `src/gl/lod_bound.rs` assumes about a GPU (issue #1199). That
module computes, for a draw, the highest mipmap level a sampler can read, so that
a back end may leave the levels above it unbuilt. Its answer holds if the GPU's
rho is at most the larger screen axis' `|du| + |dv|` (`RhoModel::AxisLength`) and
the error of its LOD stays below `LOD_MARGIN`, 1/16 of a level. The case is GL
calls only and runs on every GPU.

A 256x256 texture gets its levels one by one, each a flat colour in a channel of
its own: level 0 red, 1 green, 2 blue, 3 and higher alpha. A channel of a drawn
pixel is then the weight its level had. Each quad is drawn with
`LINEAR_MIPMAP_LINEAR`, `LINEAR_MIPMAP_NEAREST` and `NEAREST_MIPMAP_LINEAR`, and
the whole 256x256 target is read back:

| draws | texels a pixel |
|---|---|
| `1:1` | exactly 1 |
| `terrain ...` | the slopes of glmark2 terrain's 1:1 passes, LOD 0.0001 to 0.019 (`docs/notes/terrain-mip-usage.md`) |
| `under ...` | less than 0.002 of a level below the point where the bound goes up, for each filter |
| `just below 2:1`, `just above 2:1` | 1.99 and 2.01 |
| `45 deg ...`, `22.5 deg ...` | the quad rotated, where the approximations of rho differ most |

Run it by number:

```
tools/cts/common-images.sh --cases 284 am62p tools/cts/common-tree.txt <img-dir> GT
tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin <logdir>
tools/cts/common-images.sh --cases 284 pi4 tools/cts/common-tree.txt <img-dir> GT
tools/board.sh pi4 run <img-dir>/GT/zephyr/zephyr.bin <logdir>
```

(or `CONFIG_GL_TEST_CASES="284"`, on the Pi 4 `CONFIG_V3D_GL_TEST_CASE=284`, in
a build made by hand; use an `<img-dir>` for each board). The image needs the
in-process shader compiler. It is not in the default list.

**The verdict lines**, one for each draw and filter, then the count:

```
gl_test: lodbound: <draw>, <filter>: <verdict>: shows level S, bound B; most of level 0/1/2/3+ in a pixel: a/b/c/d of 255; N of M pixels above the bound
gl_test: lodbound: P of T draws passed
```

`S` is the highest level whose colour shows in any pixel, `a` to `d` the largest
value of each channel.

| verdict | meaning |
|---|---|
| `PASS` | no pixel shows a level above the bound |
| `FAIL above the bound` | the GPU read a level the bound calls unread: a back end must not leave levels unbuilt on this GPU with today's `LOD_MARGIN` and `RhoModel` |
| `FAIL no minification` | a draw near 2:1 or smaller shows level 0 alone: the chain was not sampled, and the other lines say nothing |
| `BAD PICTURE` | the quad's pixels are missing or their weights do not add up to 1: a fault of the draw or the upload, not an answer about the LOD |

**What `FAIL above the bound` means for `lod_bound.rs`:**

- The quads along the axes fail by most of a level: `1:1` with
  `LINEAR_MIPMAP_NEAREST` shows level 1, `under 2:1` with a `*_MIPMAP_LINEAR`
  filter is mostly level 2. The GPU adds `|du|` and `|dv|` of different screen
  axes, which the specification allows. `RhoModel::AxisLength` is wrong for it;
  use `RhoModel::SpecUpper`. A wider `LOD_MARGIN` is not the fix.
- `under ...` lines fail with a small weight of the level above the bound. The
  LOD's error is larger than `LOD_MARGIN`, which has to be more than
  1/16 + w/255 for this GPU, where w is the largest such weight of the
  `*_MIPMAP_LINEAR` lines.
- Only `under the nearest ...` lines with `LINEAR_MIPMAP_NEAREST` fail. The LOD
  is rounded in steps too coarse for the margin (2 fractional bits do this; a
  trilinear fetch hides it). `LOD_MARGIN` has to be more than half a step.
- Only rotated quads fail, by more than such an error. The GPU's rho is above
  `|du| + |dv|` of one axis. `RhoModel::SpecUpper` does not help at 45 degrees,
  where it gives the same value: do not use the bound on this GPU before its rho
  is known.

**What `PASS` means:** both assumptions held at the borders where they matter
most, for 2D RGBA8 and these filters. It does not count the LOD's fractional bits:
3 would pass too. The weight of level 1 (`b`) in the line `terrain tilt-shift V`
with `LINEAR_MIPMAP_LINEAR` says more, if the GPU rounds to nearest: 0 is 4 bits
or fewer, 8 is 5, 4 is 6 or 7, and 5 is 8 or more. A weight below half of 1/255 does
not show; such a level adds nothing to the picture either.

**The constants** are compared with the module by `tests/gl_lod_bound_case.rs`.
It compiles the case, takes the uniforms of each draw and asks `lod_bound.rs`
about them, so a change of the table, of `LOD_MARGIN` or of the rule fails there:

```
cargo test --no-default-features --features host-test,gpu-powervr --test gl_lod_bound_case
```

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

## Case 270 (`uniinplace`): uniforms read in place by fmad and fmul

The check for an ALU instruction that names a uniform's shared register itself.
PowerVR only. Our compiler and Mesa's copy a uniform to a temporary (mbyp)
before an fmad or fmul reads it. The encoding has room for the shared register
in fmad slots 0 and 2 and in fmul slot 0, but no compiled program uses it, so
only the hardware can say whether it works and what it saves.

Each form is a pair of fragment programs that compute the same value: `copy`
with the moves, `direct` without. Both are drawn over a 512x512 RGBA8 target
that holds the 32 bits of the result's float, and every pixel is read back.

| form | what `direct` reads in place |
|---|---|
| `fmad slot 0` | the first factor |
| `fmad slot 2` | the addend |
| `fmad slots 0 and 2, two registers` | both, from two registers |
| `fmad slots 0 and 2, one register` | both, from the same register |
| `fmul slot 0` | the first factor |
| `negate` | sources with the negate modifier |
| `abs` | sources with the abs modifier (fmad has none on slot 2) |
| `negate of abs` | sources with both |
| `long` | 64 fmad a pixel, slots 0 and 2: also timed |
| `registers past sh255` | sh260 and sh266, which need the 11-bit register field |

**Run it in a boot of its own.** A wrong encoding can hang the GPU, and then
nothing after it in the boot counts. It is not in the default list:

```
tools/cts/common-images.sh --cases 270 am62p tools/cts/common-tree.txt <img-dir> GT
tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin <logdir>
```

(or `CONFIG_GL_TEST_CASES="270"` in a build made by hand).

**The verdict lines**, one for each form:

```
gl_test: uniinplace: <form>: <verdict>: D of 262144 pixels differ, R copy pixels not the expected value
```

`D` counts the pixels where `direct` is not `copy`, bit for bit. `R` counts the
pixels where `copy` is not the value the CPU computes, within rounding.

| verdict | meaning |
|---|---|
| `PASS` | the form reads uniforms in place correctly |
| `FAIL pixels` | `direct` gives another value: this form must not be emitted |
| `NO REFERENCE` | `copy` itself is wrong, so nothing is said about `direct`; fails the case |
| `WRAP` | only `registers past sh255`: every pixel is the value of the register number & 255. Known for mbyp (case 150), and the compiler emits no such read, so it does not fail the case |
| `FAIL program` | a program did not compile or link, or did not take the hand-built words; the run ends |
| `FAIL stopped`, `FAIL fence timeout`, `FAIL GPU recovery`, then `in copy` or `in direct` | that program stopped the GPU; the run ends and the later forms say nothing |

**The other lines:**

- `<form>: drawing copy|direct (N dwords)` is printed before each program's
  first draw. If the log ends there, that program hung the board.
- `<form>: first at (x,y) from the bottom left: direct 0x... copy 0x... (float bits)`
  follows a verdict with `D` above 0 and gives the first differing pixel.
- `time: copy A us, direct B us 3D busy a frame (median of 15, 64 fmad a pixel, 512x512): direct/copy r.rr`
  compares the two `long` programs, drawn in turns. Below 1.00, reading in place
  is faster. It counts only when `long` is `PASS`. `time: FAIL ...` means the
  GPU stopped during the timed frames.
- `N of 10 forms compared, F failed` closes the case. Fewer than 10 means the
  run ended early. The case passes when all ran and none failed.

**The words** in `gl_test.c` are generated, never edited.
`tests/pvr_uniform_in_place_words.rs` builds them with the repository's encoder,
and checks that the file holds exactly its output and that the two versions of
a form differ only in where they read the uniforms. After a change to a form:

```
YAKOGL_WRITE_UNIINPLACE=1 cargo test --no-default-features \
  --features host-test,gpu-powervr,shaderc-online --test pvr_uniform_in_place_words
```

then run it again without the variable.

## Case 272 (`ditrpwide`): many varying components by one `ditrp`

The check for a `ditrp` (the instruction that evaluates varyings, with the
divide by W) that iterates more than four components. PowerVR only. Our compiler
and Mesa's give each varying its own `ditrp` inside eight instruction groups.
The count field has 4 bits and holds 1 to 16 (16 is stored as 0), so one `ditrp`
could do all the varyings of most programs, but no compiled program uses that.
Only the hardware can say whether it works and what it saves.

Each form is a pair of fragment programs that compute the same value, a weighted
sum of all the components: `narrow` with a `ditrp` a varying, `wide` with one
`ditrp`. Both are drawn over a 512x512 RGBA8 target that holds the 32 bits of
the result's float, and every pixel is read back. W goes from 16 to 2 across the
quad, so a component that is not divided by W, or is read from another's
coefficients, changes the value.

| form | varyings, next to each other in the coefficients |
|---|---|
| `5 components` | vec2, vec3 |
| `8 components` | vec4, vec4 |
| `14 components` | vec3, vec3, vec3, vec2, vec3 (glmark2 terrain's) |
| `mixed widths` | float, vec3, vec2, vec4, vec3, float (14 components) |
| `16 components` | four vec4, the most the field can name |
| `long` | terrain's five varyings, iterated four times over: also timed |

**Run it in a boot of its own.** A wrong encoding can hang the GPU, and then
nothing after it in the boot counts. It is not in the default list:

```
tools/cts/common-images.sh --cases 272 am62p tools/cts/common-tree.txt <img-dir> GT
tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin <logdir>
```

(or `CONFIG_GL_TEST_CASES="272"` in a build made by hand). The image needs the
in-process shader compiler, as every `am62p` image of that script has: the
case's GLSL is in no offline table.

**The verdict lines**, one for each form:

```
gl_test: ditrpwide: <form>: <verdict>: D of 262144 pixels differ, R narrow pixels not the expected value
```

`D` counts the pixels where `wide` is not `narrow`, bit for bit. `R` counts the
pixels where `narrow` is not the value the CPU computes, within 1/4096 of it.

| verdict | meaning |
|---|---|
| `PASS` | one `ditrp` iterates these varyings correctly |
| `FAIL pixels` | `wide` gives another value: a `ditrp` of this many components must not be emitted |
| `NO REFERENCE` | `narrow` itself is wrong, so nothing is said about `wide`; fails the case |
| `FAIL program` | a program did not compile or link, or did not take the hand-built words; the run ends |
| `FAIL stopped`, `FAIL fence timeout`, `FAIL GPU recovery`, then `in narrow` or `in wide` | that program stopped the GPU; the run ends and the later forms say nothing |

**The other lines:**

- `<form>: drawing narrow|wide (N dwords)` is printed before each program's
  first draw. If the log ends there, that program hung the board.
- `<form>: first at (x,y) from the bottom left: wide 0x... narrow 0x... (float bits)`
  follows a verdict with `D` above 0 and gives the first differing pixel.
- `time: narrow A us, wide B us 3D busy a frame (median of 15, 20 against 4 ditrp a pixel, 512x512): wide/narrow r.rr`
  compares the two `long` programs, drawn in turns. Below 1.00, the single
  `ditrp` is faster. A - B is the time of 16 iterations (128 groups) a pixel,
  so a quarter of it is what terrain's five varyings would save over 512x512
  pixels. It counts only when `long` is `PASS`. `time: FAIL ...` means the GPU
  stopped during the timed frames.
- `N of 6 forms compared, F failed` closes the case. Fewer than 6 means the run
  ended early. The case passes when all ran and none failed.

**The words**, the GLSL and the planes in `gl_test.c` are generated, never
edited. `tests/pvr_ditrp_wide_words.rs` builds them with the repository's
encoder, and checks that the file holds exactly its output and that the two
versions of a form differ only in how the varyings are iterated. After a change
to a form:

```
YAKOGL_WRITE_DITRPWIDE=1 cargo test --no-default-features \
  --features host-test,gpu-powervr,shaderc-online --test pvr_ditrp_wide_words
```

then run it again without the variable.

## Case 273 (`vtxorder`): a vertex shader reads this frame's render

The check that a draw whose vertex shader samples a render target sees the
finished render, as GL orders it. On the PowerVR a kick's geometry phase may run
beside an earlier kick's fragment phase, and the kick then has to wait for it on
the GPU (`PvrRenderKick::frag.geom_after`; the host test of that field is
`tests/pvr_vertex_tex_order.rs`). The case is GL calls only and runs on every
GPU.

Each frame draws a slow pass into a 256x256 RGBA8 map: full-screen layers, a
64-iteration loop a pixel, blended with `GL_ONE, GL_ONE`, of which only the last
adds a value, one that depends on the frame number. Then, with no `glFinish` and
no read-back, a 32x32-cell grid is drawn whose vertex shader samples the map and
passes the value to the fragment shader, and the grid's 256x256 target is read
back whole. One frame sets the map and 30 are compared.

| form | what is sampled |
|---|---|
| `one map` | level 0 of one map |
| `two maps` | two maps written by two slow passes, as glmark2 terrain has |
| `mipmapped map` | levels 0, 4 and 8 of one map, after `glGenerateMipmap` |

The number of layers is doubled from 8 until one pass alone takes 20 ms (512 at
most), so that the pass is still running when the grid's geometry could start.

Run it by number:

```
tools/cts/common-images.sh --cases 273 am62p tools/cts/common-tree.txt <img-dir> GT
tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin <logdir>
```

(or `CONFIG_GL_TEST_CASES="273"` in a build made by hand). The image needs the
in-process shader compiler: the case's GLSL is in no offline table.

**It is not in the default list.** The regression set (`SET_ORDER`,
`runner/src/lib.rs`) runs in every image, including those without the compiler
where this case cannot link, and this case is slow by design (three forms of 31
frames, each with a pass of about 20 ms or more a map). It is run by number, as
the other cases added for one question are.

**The verdict lines**, one for each form:

```
gl_test: vtxorder: <form>: PASS|FAIL: W of 1966080 pixels wrong, S of them the previous frame's (30 frames)
```

A pixel is wrong when a channel is more than 1 from this frame's value (or alpha
is not 255): the grid's vertex shader did not read the finished map. `S` counts
the wrong pixels whose every wrong channel holds the previous frame's value: the
vertex fetch ran before this frame's pass had stored that part of the map. The
rest, `W - S`, hold something else: a mix of old and new values interpolated
across a grid cell, or neither frame's value (a cleared or partly made level, or
a wrong draw). `PASS` needs `W` = 0. A form whose grid program does not link
prints `<form>: FAIL program`.

**The other lines:**

- `gl_test: vtxorder: slow pass: N layers, M ms alone` is printed before the
  forms. With `M` far below 20 (the 512-layer limit was reached) a `PASS` says
  little: the pass may have ended before the grid was submitted.
- `gl_test: case 273 vtxorder: SKIP (GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS N < 2)`.

A `PASS` of `mipmapped map` does not show where the ordering came from: where
`glGenerateMipmap` waits for the render on the CPU, nothing is left for the GPU
to order.

## Case 283 (`parkedjob`): V3D jobs parked behind a running one

The check of the V3D 4.2's waiting jobs (issue #1209,
`docs/notes/v3d-pending-start.md`). The OSAL runs one job and keeps one more
parked; with `CONFIG_YAKOGL_V3D_SELF_START` the interrupt starts it when the
running one ends, after the TFU jobs queued between the two. No other case
parks a job on purpose. The case is GL calls only and runs on every GPU.

Each frame, with nothing that waits before the read-back:

1. a slow render into a 256x256 texture: layers with a 64-iteration loop a
   pixel that add zero, then 8x8 cells of one colour each, with a one-texel
   checkerboard of +-16 on them;
2. `glGenerateMipmap` of that texture, a TFU chain queued behind the render;
3. a 64x64 render that samples levels 1, 2, 3 and 4 of the chain, one texel a
   pixel. The slow render still runs, so this job is parked;
4. a render to the window that samples the 64x64 picture, read back whole.

The cells' colours change every frame by more than 16 in every channel. A job
that started too early shows black or the previous frame's colours, and a draw
that read level 0 shows the checkerboard, which the levels below average away.
The layers are doubled from 8 until the slow render alone takes 20 ms (512 at
most). 34 frames are compared; the first 4 are left out of the counts, because
the back end lays the texture out again for its chain in them.

Run it alone on the Raspberry Pi 4, with the option on:

```
west build -p always -b rpi_4b driver/samples/zephyr/gl_test -- \
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=$PWD -DCONFIG_V3D_GL_TEST_CASE=283 \
  -DCONFIG_YAKOGL_V3D_TFU=y -DCONFIG_YAKOGL_V3D_SELF_START=y
tools/board.sh pi4 run build/zephyr/zephyr.bin <logdir>
```

The reTerminal takes the same image: `tools/board.sh reterminal run ...`.
`CONFIG_YAKOGL_V3D_TFU` is off in the gl_test image unless given. Without it
`glGenerateMipmap` waits for the render and filters on the CPU, and no job is
parked. `tools/cts/common-images.sh --cases 283 pi4 ...` therefore builds an
image that checks the pixels only.

It is not in the default list: it is slow by design. It needs the in-process
shader compiler.

**The lines:**

```
gl_test: parkedjob: slow render: N layers, M ms alone
gl_test: parkedjob: pixels: PASS|FAIL: W of 139264 wrong, S of them the previous frame's (34 frames)
gl_test: parkedjob: path: 30 frames: Q TFU chains queued behind a running job
gl_test: parkedjob: path: USED|FAIL NOT USED: the interrupt started P parked jobs and ran T queued TFU jobs
```

- `slow render`: with `M` far below 20 (the 512-layer limit was reached) the
  render may have ended before the next job was submitted.
- `pixels`: a pixel is wrong when a channel is more than 1 from the computed
  value. Before the line, `first wrong: ...` gives the first one with its frame,
  position and both values.
- The first `path` line is the V3D 4.2's. `Q` is 30 when every frame queued its
  chain behind the render. Other GPUs print `path: no counters on this GPU`.
- The second needs the option. `P` and `T` must each be at least 30, one a
  frame; fewer is `FAIL NOT USED` and fails the case, since right pixels then
  say nothing about the interrupt. With the option off the line says so, and the
  pixels alone decide.

`tests/v3d_parked_job_case.rs` runs the case's C on the host against the V3D
back end. It checks that each counted frame submits a render, a chain and a
parked job with no wait between, that the expected pixels are those of the
case's own vertex data, and that a wrong picture or an unused path fails.

## Case 274 (`fetchgang`): several texture fetches behind one wait

The check for a fragment program that issues several texture fetches (`smp`)
and then waits once (`wdf`) for all of them. PowerVR only. Mesa's compiler
waits after every fetch, and so does ours without its `pvr-fetch-gang` feature
(on in the AM62P's images, docs/notes/pvr-terrain-heavy-kick.md). glmark2
terrain's fragment shader has five fetches that do not depend on each other. No
other compiler is known to emit the one-wait order, so only the hardware can
say whether it works and what it saves (issue #1199).

Each form is a fragment program of generated words. It fetches from five
mipmapped 512x512 textures with a trilinear filter, at five coordinates, sums
the twenty channels and writes the 32 bits of the sum's float to a 512x512 RGBA8
target. Every program declares 41 temporaries. The number in a name is the
length of `each` in instruction groups; the other forms of that length have the
same groups but for the waits (`alu`: and the fetches).

| form | what it does |
|---|---|
| `each 50`, `each 255` | five times a fetch and its wait: the reference |
| `gang 50`, `gang 255` | five fetches, one wait |
| `pair 255` | two fetches, one wait (2 + 2 + 1) |
| `split 255` | fetches on data-return channels 0 and 1 in turn, then both waits |
| `alu 255` | the same arithmetic on the coordinates, no fetch |
| `trivial` | a constant colour |

Each form is drawn in two geometries: `quad`, one quad over the whole target,
and `grid`, 12482 triangles of 21 pixels each. The quad isolates the cost of
waiting. On the grid, a 2x2 pixel quad that a triangle's edge cuts is shaded
once for each triangle: those are extra runs of the shader.

**Run it in a boot of its own.** A wrong program can hang the GPU, and then
nothing after it in the boot counts. It is not in the default list:

```
tools/cts/common-images.sh --cases 274 am62p tools/cts/common-tree.txt <img-dir> GT
tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin <logdir>
```

(or `CONFIG_GL_TEST_CASES="274"` in a build made by hand). The image needs the
in-process shader compiler, as every `am62p` image of that script has: the
case's GLSL is in no offline table.

**The verdict lines**, one for each geometry and form:

```
gl_test: fetchgang: <geometry>: <form>: <verdict>: D of 262144 pixels differ from each
```

`pair`, `gang` and `split` are compared bit for bit with the `each` of their
length, drawn just before in the same geometry. The line of `each` and `alu`
ends in `are not the expected value` (the value the CPU computes, within 0.08
of a sum of 0 to 16 for `each`, which a wrong texture exceeds, and 1/256 for
`alu`), that of `trivial` in `are not the constant`.

| verdict | meaning |
|---|---|
| `PASS` | every pixel is right: for `pair`, `gang` and `split`, equal to `each` |
| `FAIL pixels` | wrong pixels: fetches must not share a wait in this way |
| `NO REFERENCE` | the `each` before it is wrong, so nothing is said about this form; fails the case |
| `FAIL program` (no geometry) | a program did not compile or link, or did not take the hand-built words; the run ends |
| `FAIL stopped`, `FAIL fence timeout`, `FAIL GPU recovery` | that program stopped the GPU; the run ends and the later forms say nothing |

**The other lines:**

- `<geometry>: drawing <form> (N dwords)` is printed before each form's first
  draw in a geometry. If the log ends there, that program hung the board.
- `<geometry>: <form>: first at (x,y) from the bottom left: 0x...` follows a
  verdict with wrong pixels and gives the first one (float bits), with `each`'s
  value where the form is compared with it.
- `time: <geometry>: <form>: N us 3D busy a frame (median of 15, 512x512)`: the
  GPU's fragment time, all forms and geometries drawn in turns. `time: FAIL ...`
  means the GPU stopped during the timed frames.
- `saved: <geometry>: <form>: N us, P % of each 50|255`: what the form saves
  against its `each`; negative when it is slower. It counts only when the form
  is `PASS`.
- `edges: alu less trivial: quad A us, grid B us: grid/quad r.rr`: `r.rr` is how
  many times as much shader work the grid's edges make.
- `N of 16 pictures compared, F failed` closes the case. Fewer than 16 means the
  run ended early. The case passes when all ran and none failed.

**The decision rule.** Go on to a compiler change only if both hold:

1. the pixels match: `quad: gang 255` and `grid: gang 255` are `PASS`;
2. `saved: quad: gang 255` is at least 5.00 % of `each 255`.

Otherwise the compiler keeps one wait a fetch.

**The words**, the GLSL and the planes in `gl_test.c` are generated, never
edited. `tests/pvr_fetch_gang_words.rs` builds them with the repository's
encoder, and checks that the file holds exactly its output, that no result or
coordinate register is touched between a fetch and its wait, and that the forms
give one value on the host model. After a change to a form:

```
YAKOGL_WRITE_FETCHGANG=1 cargo test --no-default-features \
  --features host-test,gpu-powervr,shaderc-online --test pvr_fetch_gang_words
```

then run it again without the variable.

## Case 280 (`negabs`): the negate of an absolute value in one group

The check for an instruction that takes the absolute value of a source and
negates it. PowerVR only. `fadd`, `fmul` and `fmad` have a bit for each, but
Mesa's output never sets both on one source, so our compiler takes the absolute
value in a group of its own. glmark2 terrain's noise shader has 34 such groups
(issue #1199). Only the hardware can say whether one group computes `-|a| + b`.

Each form is a pair of fragment programs that compute the same value: `split`
with the absolute value in its own group, `joined` with both bits set. The
operands are temporaries.

| form | the source with both bits |
|---|---|
| `fadd -\|a\| + b` | slot 0, the only slot of `fadd` that has both |
| `fadd -\|a\| + \|b\|` | slot 0, with abs on slot 1 |
| `long` | slot 0: 64 times `t = -\|t\| + b`, also timed |
| `fmul -\|a\| * b` | slot 0, the only slot of `fmul` that has both |
| `fmul -\|a\| * \|b\|` | slot 0, with abs on slot 1 |
| `fmad -\|a\| * b + c` | slot 0 |
| `fmad -\|a\| * b - c` | slot 0, with negate on slot 2 |
| `fmad a * -\|b\| + c` | slot 1 (the two-byte form of `fmad`) |
| `fmad a * b - \|c\|` | slot 2 (the two-byte form of `fmad`) |

The picture is 512x512, 16x16 cells. `a` goes by column and `b` by row through
+0, -0 and both signs of 1, 1.5, 0.3, 7.25, 100.7, 2^60 and 2^-60. `c` is +0, -0,
2.625 or -0.7. The shader multiplies `a` and `b` by a factor that grows from 1 to
2 across the target. Where `|a|` is `b` the sum is zero. A pixel holds the 32 bits
of the result's float, and every pixel is read back. Denormals, infinities and
NaNs are not tested.

**Run it in a boot of its own.** A wrong encoding can hang the GPU, and then
nothing after it in the boot counts. It is not in the default list:

```
tools/cts/common-images.sh --cases 280 am62p tools/cts/common-tree.txt <img-dir> GT
tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin <logdir>
```

(or `CONFIG_GL_TEST_CASES="280"` in a build made by hand). The image needs the
in-process shader compiler, as case 274's does.

**The rule for reading it.** The compiler may emit only a form whose own line
says `PASS`, with exactly the modifiers the form's name shows. A form that says
anything else, or has no line, stays split. `PASS` says the form is right, not
that it is faster: that is the `time:` line.

**The verdict lines**, one for each form:

```
gl_test: negabs: <form>: <verdict>: D of 262144 pixels differ (Z only in a zero's sign), R split pixels not the expected value
```

`D` counts the pixels where `joined` is not `split`, bit for bit. `Z` of them are
zero in both, with different signs. `R` counts the pixels where `split` is not
the value the CPU computes, within rounding; a zero of either sign is accepted.

| verdict | meaning |
|---|---|
| `PASS` | the group with both bits computes what the split groups do |
| `FAIL pixels` | it gives another value, or a zero of the other sign: this form must not be emitted |
| `NO REFERENCE` | `split` itself is wrong, so nothing is said about `joined`; fails the case |
| `FAIL program` | a program did not compile or link, or did not take the hand-built words; the run ends |
| `FAIL stopped`, `FAIL fence timeout`, `FAIL GPU recovery`, then `in split` or `in joined` | that program stopped the GPU; the run ends and the later forms say nothing |

**The other lines:**

- `drawing <form>, split|joined (N dwords)` is printed before each program's
  first draw, and `drawing long, timed frames` before the timed ones. If the log
  ends there, that program hung the board.
- `input: PASS: D of 262144 pixels not the value of a, S zeros of the other sign`
  comes first: a program that only writes `a`. `FAIL pixels` ends the run, since
  the shader did not get the cells' values. If `S` is not 0, the inputs had no
  -0, and the run says nothing about one.
- `<form>: N split zeros have the other sign than IEEE 754's` is printed only
  when there are any. It is about the hardware's zeros, not about the form, and
  does not fail the case.
- `<form>: first at (x,y) from the bottom left, cell a I b J: joined 0x... split 0x... (float bits)`
  follows a verdict with `D` above 0 and gives the first differing pixel.
- `time: split A us, joined B us 3D busy a frame (median of 31, 64 fadd a pixel, 512x512): joined/split r.rr`
  compares the two `long` programs, drawn in turns as one quad. Below 1.00, one
  group is faster. It counts only when `long` is `PASS`. `time: FAIL ...` means
  the GPU stopped during the timed frames.
- `N of 9 forms compared, F failed` closes the case. Fewer than 9 means the run
  ended early. The case passes when all ran and none failed.

**The words** and the cells' values in `gl_test.c` are generated, never edited.
`tests/pvr_neg_abs_words.rs` builds them with the repository's encoder, and
checks that the file holds exactly its output, that every joined operation has
both bits and no split group has, and that the versions differ in nothing else.
After a change to a form:

```
YAKOGL_WRITE_NEGABS=1 cargo test --no-default-features \
  --features host-test,gpu-powervr,shaderc-online --test pvr_neg_abs_words
```

then run it again without the variable.

## Case 285 (`vidarms`): a draw with only constant attributes and `gl_VertexID`

Cases 241 and 242 hang the GC7000UL on every draw (issue #24). Their draws have
constant attributes plus `gl_VertexID`, so no vertex stream has a stride, and a
128-bit integer target. This case draws case 241's `highp +` program into a 4x4
target in eight arms, with the likely hangs last. The constants are the two
addends, at locations 1 and 2. The GC7000 back end puts an attribute in the
register of its location and `gl_VertexID` in the register after the highest
one; vertex elements and streams follow the order of the declarations. So the
arms differ in these:

| order | arm | vertex input | target | a strided stream | an attribute in r0 | stream 0 strided |
|---|---|---|---|---|---|---|
| 1 | C | a position array and the constants, no `gl_VertexID` | RGBA32I | yes | yes | yes |
| 2 | D | as A, plus an array of zeros at location 0 that the shader adds to the position | RGBA32I | yes | yes | yes |
| 3 | F | as D, the array at location 3, declared after the constants | RGBA32I | yes | no | no |
| 4 | G | as D, location 0 a constant (stride 0) instead of the array | RGBA32I | no | yes | no |
| 5 | H | `gl_VertexID` alone, no attributes; the addends are literals | RGBA32I | no | no (the ID is) | no |
| 6 | E | as A, the position from `float(gl_VertexID)`, no shift or and | RGBA32I | no | no | no |
| 7 | B | as A | R32I | no | no | no |
| 8 | A | the constants and `gl_VertexID` (the control, expected to hang) | RGBA32I | no | no | no |

Each arm prints `gl_test: vidarms <arm> (...): drawing`, then `PASS` or `FAIL`
with the GPU resets and the lost work it caused. A hang costs a fence timeout and
a GPU reset, and the next arm still runs. Where A and B hung and D passed, the
`meaning:` lines name one cause from F and G:

| F | G | cause |
|---|---|---|
| pass | hang | no strided stream |
| hang | pass | r0 not filled |
| hang | hang | stream 0 not strided |
| pass | pass | r0 not filled and no strided stream, only together |

H has a line of its own. Without attributes the back end binds Mesa's stride-0
dummy element, outside r0, and the ID is in r0. If H hangs, that dummy does not
avoid the hang. If H passes, a draw with no attributes is safe without a strided
stream, so a "no strided stream" or "stream 0 not strided" cause holds only for
draws that have attributes. If F, G or H fails without a hang, no cause is named.

The other lines: E alone of the ID arms passing, the integer operations on the
ID; B passing, the 128-bit target.
The case passes only when all eight arms do. It is not in the default list; run it
by number (`CONFIG_GC_GL_TEST_CASE=285` on the Armadillo-X2) in a boot of its
own.
