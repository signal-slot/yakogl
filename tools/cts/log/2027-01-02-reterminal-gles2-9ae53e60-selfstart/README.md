<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-reterminal-gles2-9ae53e60-selfstart: Pi 4 dEQP-GLES2 selfstart at 9ae53e60, measured on the reTerminal (CM4)

commit: 9ae53e603e9ab5d0c86462b237be3e0686d4a94d

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2027-01-02-reterminal-pi4-gles2-9ae53e60-selfstart` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2027-01-02-reterminal-pi4-gles2-9ae53e60-selfstart`: rows 1-29 of `tools/cts/pi4-full-tree.txt` (29 images: AL D E F1 FB1 FB2 FF H LA MISC NS RT S1 S2 S3 S4 S5f S5v SMALL T1 T2 T3 T4 T5 TF U1 VA DR XT).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 1 | AL | 57 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 2 | D | 292 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 3 | E | 352 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 4 | F1 | 1923 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 5 | FB1 | 390 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 6 | FB2 | 319 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 7 | FF | 5 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 8 | H | 651 | 0 | 0 | 3 | - | - | - | DONE, none failed |
| 9 | LA | 19 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 10 | MISC | 54 | 0 | 16 | 0 | - | - | - | DONE, none failed |
| 11 | NS | 633 | 0 | 9 | 0 | - | - | - | DONE, none failed |
| 12 | RT | 200 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 13 | S1 | 2949 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 14 | S2 | 1910 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 15 | S3 | 2171 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 16 | S4 | 2012 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 17 | S5f | 98 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 18 | S5v | 100 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 19 | SMALL | 227 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 20 | T1 | 181 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 21 | T2 | 248 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 22 | T3 | 304 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 23 | T4 | 67 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 24 | T5 | 7 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 25 | TF | 17 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 26 | U1 | 1267 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 27 | VA | 571 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 28 | DR | 101 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 29 | XT | 3 | 0 | 9 | 0 | - | - | - | DONE, none failed |

## Session

Plan #278 item v3d-self-start-deqp-board, issue #1209: the whole dEQP-GLES2 tree
with `CONFIG_YAKOGL_V3D_SELF_START=y` (the V3D's interrupt ends a job and starts
the one waiting behind it; `docs/notes/v3d-pending-start.md` (g)), so the slice is
`variant=self-start`. One boot a row; nothing was rerun.

Build: `tools/cts/pi4-deqp-images.sh` (stage 1: `tools/cts/deps-env.sh --build
--board rpi_4b DEQP_WORK`, VK-GL-CTS at 93bca01, `RUSTUP_TOOLCHAIN=nightly`, Zephyr
`af17c0c8aa2a`, SDK 1.0.1), its cmake call given one more argument,
`-DCONFIG_YAKOGL_V3D_SELF_START=y`, by a shell function named cmake. Each image's
`.config` was checked for the option. After the first image (FB2) the others
started from a copy of its finished cargo directory; the Rust archive is the same
file in all. `CONFIG_YAKOGL_V3D_TFU` is off, as in every dEQP image, so no TFU
job was queued in this tree.

Run: `RUN_BOUND=900 TREE_IMAGE_DIR=<img-dir> TREE_ROWS=<row> tools/board.sh
reterminal tree`, the texture and fbo rows first, the console over `BOARD_UART`.
Consoles: redacted by `tools/cts/console-redact.py`, the root PARTUUID replaced by
`<partuuid>`.

## Against the reference

Reference: `2026-12-30-pi4-gles2-4ae3a3a6`, the newest whole-tree GLES2 slice of a
V3D 4.2 board. It lacks 202 of the 17367 cases; those are compared with
`2026-12-29-reterminal-gles2-0e958d2a`, the newest slice that has them. One status
differs, and no case is missing:

- `dEQP-GLES2.functional.flush_finish.flush_wait`: CompatibilityWarning before, Pass
  here. The case flushes, waits on the CPU, then reads back, and warns when the
  read still takes longer with more rendering. The six earlier `-gles2-` slices of a
  V3D 4.2 board that hold it all warn. In this image (FF) the interrupt started
  parked jobs (below), which fits a GPU that goes on during the CPU's wait. The
  option off was not run at this commit, so the cause is not proven here.

No image had a slow or hung job, an MMU fault or a GPU recovery. dEQP reads back
after nearly every render, so only a few images park a job.

## The interrupt's counters

From each image's close record (`parked jobs start from the interrupt`).

| image | jobs ended | parked jobs started | queued TFU jobs run | stops for the thread |
|---|---|---|---|---|
| AL | 57 | 0 | 0 | 0 |
| D | 427 | 0 | 0 | 0 |
| E | 547 | 0 | 0 | 0 |
| F1 | 7562 | 21 | 0 | 0 |
| FB1 | 392 | 0 | 0 | 0 |
| FB2 | 1091 | 0 | 0 | 0 |
| FF | 345 | 133 | 0 | 0 |
| H | 742 | 0 | 0 | 0 |
| LA | 19 | 0 | 0 | 0 |
| MISC | 116 | 4 | 0 | 0 |
| NS | 642 | 0 | 0 | 0 |
| RT | 200 | 0 | 0 | 0 |
| S1 | 2949 | 0 | 0 | 0 |
| S2 | 6952 | 0 | 0 | 0 |
| S3 | 2190 | 0 | 0 | 0 |
| S4 | 2355 | 0 | 0 | 0 |
| S5f | 100 | 0 | 0 | 0 |
| S5v | 100 | 0 | 0 | 0 |
| SMALL | 1581 | 28 | 0 | 0 |
| T1 | 1152 | 0 | 0 | 0 |
| T2 | 3232 | 0 | 0 | 0 |
| T3 | 3127 | 0 | 0 | 0 |
| T4 | 289 | 0 | 0 | 0 |
| T5 | 7 | 0 | 0 | 0 |
| TF | 20 | 0 | 0 | 0 |
| U1 | 1267 | 0 | 0 | 0 |
| VA | 1142 | 0 | 0 | 0 |
| DR | 364 | 0 | 0 | 0 |
| XT | 8 | 0 | 0 | 0 |
| all | 38975 | 186 | 0 | 0 |

## Verdict lines

```
board.sh reterminal AL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal D rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=339s measured_on=reTerminal(CM4)
board.sh reterminal E rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal F1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal FB1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
board.sh reterminal FB2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal FF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal H rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_3 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
board.sh reterminal LA rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal MISC rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
board.sh reterminal NS rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal RT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=340s measured_on=reTerminal(CM4)
board.sh reterminal S1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=339s measured_on=reTerminal(CM4)
board.sh reterminal S2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal S3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal S4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal S5f rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=340s measured_on=reTerminal(CM4)
board.sh reterminal S5v rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=352s measured_on=reTerminal(CM4)
board.sh reterminal SMALL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal T1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal T2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
board.sh reterminal T3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal T4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=351s measured_on=reTerminal(CM4)
board.sh reterminal T5 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal TF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal U1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal VA rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=354s measured_on=reTerminal(CM4)
board.sh reterminal DR rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal XT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
```

## Images (sha256)

```
AL dc10da1648e8db510b25b4cd8ed0708b2e5a40728a08ab9ec47b4518ec16e945
D 3dee6028969f402d3acc7c3fa2b7f51a7bf8e31867ebea38b91f541df23136e6
E adaeeb71b0dae59d6195ac904f2a146f38a67016c1ebc5b259259375b844b21f
F1 405d505430a432be51f678a1540e7697b29323523fb885d4796239be6daa4207
FB1 214e5ae5d21bbbcdadbdbb26e0ca2fc3e4a9ebef162ff9759b2fbb2a303a74f6
FB2 8ae1c5624ca30ff4a0ebb024ae619f09724b23fcf7a0714497da58be592ddca2
FF addc263ddc7d70a7bd5453887743de702a7f84104af2efb1d78dd26de871e711
H 57332d542c1f0ce56f596fcb0067c89536ac01145e5402cd68bafabf4bfe5537
LA 41e40b42b674f739390d71a602e4fb5540d92c90f1ccdfee85c668d4eaf3d0b1
MISC 1c3811b4da3f1b4da6becf1c88e44d94c78c239ebc0e119ea96892ffb65166fc
NS dbe96d199d828f142b28e4d006642de08967a6af68793023f19b8e41a57e15aa
RT afafbd25b0528a4f13899bb6595ffbdd13635fe7130b10f2b08b0229c071718f
S1 855905ccfaeeb47e4ce91f259708969b120f581622e55b393beb1592ebbd833b
S2 ca8b018be65ea023f4d7986a452081091109c29997936277b436e51a4a502b90
S3 28199e4805a4d0996f49c6b5ab09416aa5e667d125bba9b9a9897680384707a8
S4 54826546379e175828267c0b433fea744dab287888953444dedbd7ae686b2ffd
S5f 9151628fa0fafcac1b08fefa7d95f762ae5dcb378dccbb4e0b1dd0ad291aa39d
S5v 8c4d87e54fe7c1ace3b0181fa80ea7bb8bdff704c1e6a645972aeb6c56a40d1e
SMALL f9c518accd1f741708a9871533bdd3d6480d56589799daa9e9001e0394c42181
T1 6f8b827a7247aff9a320524d043c545a1c0e1cf0f0d3297ee6531ba3b5fb54b8
T2 1bf9679a65d2fa3b6e72005412a151d1c533477775256c752491bc09867854ef
T3 dd4a51a45ccf46943247d78c159307287d55138adf1abef52a72541aee53985b
T4 ef5227eb414f75dda84e49dbd9ce0f266e8cc0c9cbe785d4b1f15cdd361051dd
T5 19f0891fd71f79f26fb496e73f8b0099862eb11c7cb03930e92a2fd74f2f8cdc
TF 903d1995d70df2263b5aee6f169d6e6761efb42f34ec5196365fd254bd65c4a6
U1 4882d8817f8a0650e20a7306ddc161c2eb8f270ff28b32072d84b4c6dbf0dc1f
VA 23c9de636434d8a044f0b00b87c09ca0b329d11685c135229818a6b4063d393b
DR 716c7a05379d46b614c00dd218e24120619156c70be6f80b8742fea27ef6ba44
XT 35f6eb3cd23dfd5d1cddbffb3ccc8e3cac41e1016553fe7e12437a28b500e4fb
```
