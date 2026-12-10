<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# reTerminal (CM4) dEQP-GLES3 rerun at 186be0e5: texture, texture-function and builtin cases

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).

commit: 186be0e57b140b8894b1f4e8afc282f2cd0a92d8 (`origin/main`, 2026-12-09)

Plan #428 (Pi 4 / V3D 4.2 half of ROADMAP stage 4), item `rt-verdict-tex`,
acceptance criterion c5 for the texture-side families fixed on the host:
texture.shadow (RC5, `186be0e57`), shaders.texture_functions, texture.mipmap,
texture.specification / texture.format, texture.units, texture.size,
samplers 3d, shaders.builtin_functions, and the ResourceError cases of tree
images S03-S08 and S32c1-S32c4. All fixes named are ancestors of `186be0e5`.

## What ran

The cases are the not-Pass (Fail, ResourceError) cases of the Pi 4 state
(`tools/cts/slices.py state --board pi4 --set gles3 --cases
Fail,QualityWarning,ResourceError`) in those families, mapped to the tree
images that hold them by `tools/cts/pi4-rerun-set.py --notpass` (871 cases of
the mustpass list). They ran as six images built with
`tools/cts/pi4-deqp-images.sh` (`DEQP_MODULE=gles3`) from a table whose
filters list exactly those cases, one image per group (the Pass cases of the
tree images and the NotSupported cases were not rerun):

| image | tree images (cases) | cases | sha256 | build |
|---|---|---|---|---|
| RT08 | T08 (texture.shadow 2d, 2d_array) | 288 | `40e229c50e0707ef26cb34a9c3cf7eaf85ad81b6dcaed1037ac13716c7daaf65` | 186be0e57 |
| RT09 | T09, T14, T14a1 (texture.shadow cube, texture.size, texture.units), with texture-2048.conf | 159 | `1c3d41b9150e6846f221349cc20b7f6c3e445446c573bf9b5dca5eb20e0d0685` | 186be0e57 |
| RS32 | S32a, S32b (shaders.texture_functions but the four shadow textureSize cases) | 294 | `497da3f96b4869252aed39319d96115c91fe06ceb1e401ad20b92fb81146f160` | 186be0e57 |
| RTMIX | T05a, T06, T07, T10, T11, T12, T13, R1 (texture.format, texture.mipmap, texture.specification, samplers 3d) | 67 | `3c6479b14570b8dabf566314f9a2a2dcef2d3106f2c031b1428b491519e7f704` | 186be0e57 |
| RBF | S03a4b, S03a5b, S03a7b (shaders.builtin_functions.precision Fails) | 54 | `9f930e80984aa4a5cbdb6c4da5e7d501e5ee964ac3035c6a7f10096efd6be569` | 186be0e57 |
| RRE | S03, S04, S05, S06, S08, S32c1-S32c4 (the nine ResourceError cases) | 9 | `67ebd0844b45704461b4b857c7dcfaaa5da394da4612d5f8b57bc71c9d6376e5` | 186be0e57 |

The images are the stock `rpi_4b` deqp sample (PM watchdog armed by the board
layer, `board: watchdog armed`, `V3D_DEQP_LIFETIME_S` default); only
`CONFIG_DEQP_CASE` (and RT09's texture-2048.conf, as T09 and T14 have in the
tree) differs from the tree's images. Stage 1:
`tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`, VK-GL-CTS
at 93bca01.

Not rerun: 50 Pi 4 Fail cases of these families that are outside the mustpass
list (`pi4-rerun-set.py` maps mustpass cases only): shaders.texture_functions
(35, texturelod, textureprojoffset, textureoffset and others), texture.mipmap
3d / cube (8), texture.specification.texstorage3d (1) and
texture.units.all_units (6).

## Commands, in order

The console is the farm's `reterminal-console` lease, whose MCP server holds
the serial bridge, so every run used the console-file route
(`RETERMINAL_CONSOLE_LOG`, `tools/board.sh` header "The pi5 console file"):
the session appended the MCP's `serial_read` replies through
`tools/console_unescape.py --json --since <offset>`. `RUN_BOUND` was set
above the default so that `board.sh` follows the console file while the
session relays it; the image's own lifetime and watchdog are unchanged.

1. Watchdog image first (`docs/notes/reterminal-cm4.md`, "What differs", 5):
   `RETERMINAL_HOST RETERMINAL_CONSOLE_LOG tools/board.sh reterminal run
   <gl_test rpi_4b zephyr.bin> <rundir> gltest` (gl_test built with `west
   build -b rpi_4b driver/samples/zephyr/gl_test` at 186be0e57). It came
   back to Linux through the PM watchdog (13 of 13 gl_test cases passed);
   only then the dEQP images ran. Its console was relayed to `board.sh` from
   the verdicts block to the end line only; it is not part of this slice.
2. `RETERMINAL_HOST RETERMINAL_CONSOLE_LOG tools/board.sh reterminal run
   <image> <rundir> <label>` for RT08, RT09, RS32, RTMIX, RBF and RRE, in that
   order.

Before the first run the boot partition held a `tryboot.txt` naming
`yakogl-RLT.bin` and that image, left by an earlier session's run; both were
board.sh's own files (its header line), and were removed so that the card was
as `docs/notes/reterminal-cm4.md` describes it (no `tryboot.txt`).

## Verdict lines (as `tools/board.sh` printed them)

```
board.sh reterminal gltest rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=306s measured_on=reTerminal(CM4)
board.sh reterminal RT08 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=339s measured_on=reTerminal(CM4)
board.sh reterminal RT09 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
board.sh reterminal RS32 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal RTMIX rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
board.sh reterminal RBF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal RRE rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
```

The images' end lines:

```
RT08   v3d_deqp: build 186be0e57 DONE, all passed: 288 cases, P 288 F 0 R 0 N 0 other 0
RT09   v3d_deqp: build 186be0e57 DONE, all passed: 159 cases, P 159 F 0 R 0 N 0 other 0
RS32   v3d_deqp: build 186be0e57 DONE, all passed: 294 cases, P 294 F 0 R 0 N 0 other 0
RTMIX  v3d_deqp: build 186be0e57 DONE, all passed: 67 cases, P 67 F 0 R 0 N 0 other 0
RBF    v3d_deqp: build 186be0e57 DONE: 54 cases, P 0 F 54 R 0 N 0 other 0
RRE    v3d_deqp: build 186be0e57 DONE, all passed: 9 cases, P 9 F 0 R 0 N 0 other 0
```

Every image: `complete=1`, `N cases begun, N with a result, 0 without`,
`FIRST FAILURE: none (no timeout)`, 0 GPU recoveries, 0 MMU faults, no hung
job, 0 binner out-of-memory jobs, 0 allocations refused for lack of GPU
memory. Every run came back to Linux through the PM watchdog; no run needed
a person.

## Result against the Pi 4 state

Moved to Pass (all were Fail on the Pi 4 unless named):

- texture.shadow: all 432 (2d, 2d_array, cube).
- shaders.texture_functions: all 294 rerun Fails, and the four shadow
  textureSize cases of S32c1-S32c4 (were ResourceError).
- texture.mipmap (28), texture.specification (17), texture.format (8),
  texture.units (9), texture.size (6), samplers single_tex_3d / multi_tex_3d
  (14).
- shaders.builtin_functions.precision abs, cosh, fract, mix and sub
  highp_fragment.scalar (5, were ResourceError).

Still Fail:

- shaders.builtin_functions.precision matrixcompmult, outerproduct and
  transpose, the mat4, mat4x2 and mat4x3 cases of every precision and stage
  (54): `glLinkProgram: link error: fragment output at location 3 ends at 4,
  beyond the 3 draw buffers`, then `Shader compilation failed at
  glsBuiltinPrecisionTests.cpp:4967`. A four-column matrix output takes
  locations 0-3; the V3D reports 3 draw buffers. This is the draw-buffer
  count (RC14, plan #368), not a builtin-function defect.

## Files

- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
- `<image>.console.txt`: the UART console of each run, up to the image's end
  line: from the firmware's first line for RS32, RTMIX, RBF and RRE, and from
  the Zephyr boot banner for RT08 and RT09 (the relay of those two started
  there). Carriage returns and terminal control bytes are removed, the root
  partition's PARTUUID on the firmware's command-line echo is replaced by
  `<partuuid>`, and the driver's per-draw cube-map trace lines (`  cube-bind:`
  and `  cube(draw) @`, 15,113 lines over the six runs, no verdict in them)
  are left out. The Linux shutdown before each tryboot and the login banner
  after the watchdog reset are not kept.
