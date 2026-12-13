<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-13-reterminal-gles3-44a4ad06-fbods: Pi 4 dEQP-GLES3 fbods at 44a4ad06, measured on the reTerminal (CM4)

commit: 44a4ad06140f490bc6ef2da4e4ee4479d396df9c

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-13-reterminal-pi4-gles3-44a4ad06-fbods` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).

Plan #377 (Pi 4 / V3D 4.2 half of ROADMAP stage 4), item `rt-verdict-fbo-ds`:
the board verdict of the family `v3d-fbo-render-depth-stencil`
(`tools/cts/pi4-gles3-families.txt`). Item `fix-fbo-render-ds` found no
depth/stencil defect on the host and made no fix commit, so the images were
built from the newest `origin/main` at the time of the session, `44a4ad061`
(2026-12-13). It holds every commit on main that touches these cases,
`4f01651bd` (a D24S8 attached as stencil only) included.

## What ran

Two images built with `tools/cts/pi4-deqp-images.sh` (`DEQP_MODULE=gles3`)
from a table whose filters list exactly these cases, one image per group
(stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`,
`BOARD=rpi_4b`, VK-GL-CTS at 93bca01):

| image | cases | sha256 | build |
|---|---|---|---|
| RFBDS | the 24 cases of `v3d-fbo-render-depth-stencil` (recreate_depth_stencil 11, shared_depth_stencil 10, stencil_clear 3), the Fail cases of the family in the Pi 4 state | `bbc66bb85506128e73b0b8662dc7eb4561da1fdc144e23fbb099fe2aee200f44` | 44a4ad061 |
| RFBC | one colour-only control, `fbo.render.shared_colorbuffer_clear.rbo_rgba8` (family `v3d-fbo-render-color`), as `fix-fbo-render-ds`'s hand-off asked: does a colour case of `fbo.render` fail the same way when run alone | `8d6a3a89c1064a7b9aafef273bd623e7e29ccaea1decd5759dd9c15939e20e9c` | 44a4ad061 |

The images are the stock `rpi_4b` deqp sample (PM watchdog armed by the board
layer, `board: watchdog armed`); only `CONFIG_DEQP_CASE` differs from the
tree's images. Each image ran its cases alone, on a freshly booted board: no
`fbo.invalidate`, `fbo.msaa` or other `fbo.render` case ran before them, as they
did in the tree image FB4 and in the earlier rerun image of the same cases.

## Commands, in order

The console is the farm's `reterminal-console` lease, so every run used the
console-file route (`RETERMINAL_CONSOLE_LOG`): the session appended the
console MCP's `serial_read` replies through `tools/console_unescape.py --json
--since <offset>`, each reply checked against its own byte count before it
was appended, from the reboot line to the image's end line.

1. Watchdog image first (`docs/notes/reterminal-cm4.md`, "What differs", 5):
   `gl_test` with `CONFIG_V3D_GL_TEST_CASE=66` (a clear alone), built with
   `tools/cts/common-images.sh --cases 66 reterminal` at 44a4ad061 (sha256
   `99f3b82d72d4174ddf453983ce1778f1e8d2edfda29bb546379d596ee6339379`),
   `tools/board.sh reterminal run <zephyr.bin> <rundir> gltest`. It came back
   to Linux through the PM watchdog; only then the dEQP images ran.
2. `RUN_BOUND=3600 tools/board.sh reterminal run <image> <rundir> RFBDS`
   (`RETERMINAL_HOST`, `RETERMINAL_CONSOLE_LOG` from the environment).
3. The same for RFBC.

## Verdict lines (as `tools/board.sh` printed them)

```
board.sh reterminal gltest rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_case resets=0 record=absent back_after=302s measured_on=reTerminal(CM4)
board.sh reterminal RFBDS rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=351s measured_on=reTerminal(CM4)
board.sh reterminal RFBC rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
```

The images' end lines:

```
RFBDS  v3d_deqp: build 44a4ad061 DONE, all passed: 24 cases, P 24 F 0 R 0 N 0 other 0
RFBC   v3d_deqp: build 44a4ad061 DONE, all passed: 1 cases, P 1 F 0 R 0 N 0 other 0
```

Both images: `complete=1`, `N cases begun, N with a result, 0 without`,
`FIRST FAILURE: none (no timeout)`, 0 GPU recoveries, 0 MMU faults, no hung
job, 0 binner out-of-memory jobs, 0 allocations refused for lack of GPU
memory. Every run came back to Linux through the PM watchdog (a new boot_id
each time); no run needed a person.

## Result against the Pi 4 state

Every case of `v3d-fbo-render-depth-stencil` passes when it runs alone:

- recreate_depth_stencil: 11 of 11 Pass.
- shared_depth_stencil: 10 of 10 Pass.
- stencil_clear: 3 of 3 Pass.

None still fails in this run. The colour-only control
`shared_colorbuffer_clear.rbo_rgba8` passes alone too. All of them were
`Image comparison failed` in the Pi 4 state, where they ran after other
cases in one image (tree image FB4: `fbo.invalidate`, `fbo.msaa`, then
`fbo.render`). So the board failure of these cases is not a depth/stencil
defect: it depends on what ran before them in the same image, the cause
common to the whole `fbo.render` group. This run does not show which earlier
case leaves the state behind; an image that runs a chosen prefix (say the
`fbo.invalidate.unbind_blit_msaa_*` cases, or the first `fbo.render` groups)
before the same cases would.

## Files

- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`, then `check`).
- `<image>.console.txt`: the UART console of each run, from the firmware's
  first line to the image's `v3d_deqp: build ... DONE` line, carriage returns
  and NUL bytes removed. The root partition's PARTUUID on the firmware's
  command-line echo is replaced by `<partuuid>`. The Linux shutdown before
  each tryboot and the login banner after the watchdog reset are not kept.
