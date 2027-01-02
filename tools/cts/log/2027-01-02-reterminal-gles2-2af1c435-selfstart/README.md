<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-reterminal-gles2-2af1c435-selfstart: Pi 4 dEQP-GLES2 selfstart at 2af1c435, measured on the reTerminal (CM4)

commit: 2af1c43511dc60a5fc9ab785748f0b844e0c4c38

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2027-01-02-reterminal-pi4-gles2-2af1c435-selfstart` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2027-01-02-reterminal-pi4-gles2-2af1c435-selfstart`: rows 1-29 of `tools/cts/pi4-full-tree.txt` (29 images: AL D E F1 FB1 FB2 FF H LA MISC NS RT S1 S2 S3 S4 S5f S5v SMALL T1 T2 T3 T4 T5 TF U1 VA DR XT).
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
the one waiting behind it; `docs/notes/v3d-pending-start.md` (g)). Every row of
`tools/cts/pi4-full-tree.txt` ran once, one boot each; nothing was rerun.

Build: `tools/cts/pi4-deqp-images.sh` (stage 1: `tools/cts/deps-env.sh --build
--board rpi_4b DEQP_WORK`, VK-GL-CTS at 93bca01, `RUSTUP_TOOLCHAIN=nightly`, Zephyr `af17c0c8aa2a`, SDK 1.0.1), its cmake call
given one more argument, `-DCONFIG_YAKOGL_V3D_SELF_START=y`, by a shell function
named cmake. Each image's `.config` was checked for the option. After the first
image (FB2) the others started from a copy of its finished cargo directory;
the Rust archive is the same file in all 29. `CONFIG_YAKOGL_V3D_TFU` is off, as in
every dEQP image, so no TFU job was queued in this tree.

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
  read still takes longer with more rendering. The six earlier `-gles2-` slices of a V3D 4.2 board that hold it all warn.
  In this image the interrupt started parked jobs (below), so the GPU
  went on during the CPU's wait. The option off was not run at this commit.

## The interrupt's counters

From each image's close record (`parked jobs start from the interrupt`). No image
had an MMU fault, a GPU recovery or a hung job. dEQP reads back after nearly every
render, so only a few images park a job.

| image | jobs ended | parked jobs started | queued TFU jobs run | stops for the thread |
|---|---|---|---|---|
| AL | 57 | 0 | 0 | 0 |
| D | 427 | 0 | 0 | 0 |
| E | 547 | 0 | 0 | 0 |
| F1 | 7562 | 24 | 0 | 0 |
| FB1 | 392 | 0 | 0 | 0 |
| FB2 | 1091 | 0 | 0 | 0 |
| FF | 345 | 134 | 0 | 0 |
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
| XT | 3 | 0 | 0 | 0 |
| all | 38970 | 190 | 0 | 0 |

## Verdict lines

```
board.sh reterminal AL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=350s measured_on=reTerminal(CM4)
board.sh reterminal D rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal E rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal F1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=351s measured_on=reTerminal(CM4)
board.sh reterminal FB1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal FB2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal FF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
board.sh reterminal H rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_3 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
board.sh reterminal LA rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal MISC rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=350s measured_on=reTerminal(CM4)
board.sh reterminal NS rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal RT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal S1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal S2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=350s measured_on=reTerminal(CM4)
board.sh reterminal S3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
board.sh reterminal S4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal S5f rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=351s measured_on=reTerminal(CM4)
board.sh reterminal S5v rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=351s measured_on=reTerminal(CM4)
board.sh reterminal SMALL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
board.sh reterminal T1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal T2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal T3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal T4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=352s measured_on=reTerminal(CM4)
board.sh reterminal T5 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
board.sh reterminal TF rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal U1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
board.sh reterminal VA rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=354s measured_on=reTerminal(CM4)
board.sh reterminal DR rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=350s measured_on=reTerminal(CM4)
board.sh reterminal XT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
```

## Images (sha256)

```
AL 2343d0294c25a2c930e8321fd7036798d2a44de90319e27a73cc5c8b1f5799e0
D 7b48b3d77de47df534aee4cf4b5e59ce45d79cb7d431d6f63f97de7407e60bad
E 5050604bd36d76b5b72b3fc2a2c42940cfb76395e70ed3b1c683e32571c6d1cd
F1 6b66487b93d00a535badbc8ffa964a3c6f828769ca6c222882fe73d72d269d10
FB1 c23d303358df59dd6025b5ff26d2c6e942c8480c0c3373160e9394fc886b0755
FB2 e681e2bde76486cf4af703186187c3f9c7f5323dea4495fffe74762caa186286
FF 9ee65839a531336b4b8a8b8ba3f7a36c8798ce74f6567a90543d64de30d21969
H 3ad04b986e5e703aa7850bb90c2820ec3ff91f4f4ad96a841a3d7d41403cfd8a
LA 6d133fc829e92493689625d186babc0e3826237b96f9655c9b176f40edeb276b
MISC 781ba4c85bb902ec8e69402df79c4c53e150334dc078edeefde13f5f9f2bd4fa
NS 9f3d9e8d7666cbfffb358a7eb0a2a457fd240c7b12a2f7f8ccf543ae74dacd20
RT eeea6d5ee7067d7aa21f52617335745b1a84818db0b101a72cab943b871c7e28
S1 87af623bbec50b38ec1f72ee4e14e748f5e8901706b77a5580bae40bcf9ea2ba
S2 533adf3a2cee07211be300e6f9b4af427a6570052696c272ba693f905ae52214
S3 8ac08146de52eb2a8230d6bd1f51728df582d123ee57ea520960574e1f573be8
S4 7867e3cf69e35a907aa550ec2e51fb386ab3b95815f16a4a1d482610acfdab32
S5f a638fcb908af5d15d35b3a20409fc03fc8ec25052da3a2562b68d961820bfd1a
S5v e0e2a9dd41540556513090d78b6458f8933dd8b64778f2903077395684afe073
SMALL 6f06e7a65ef362b8a63973f8f810cc314e20d5c3d30daf2b0be6d171989ebbf6
T1 726ef3ce5451046a997cd30ddb07ed2900a5bfeee17cec42464364f6f43dbb19
T2 c11e1f97ae2e9b78fb3b46c8bee3e79567df5e7c8c6f7e94aceb0285a0456a96
T3 f310ea8d94ce05fe38db6b7f47ce17286661104b1b331977206777529f99563b
T4 61e8cfc8ec989bd02af8999b99b7d4d3775890d4c0d1cfdcca5790236694925b
T5 0e404f7d8d39f70f409991704066009a3c84fbf3c05369424f97de683c340919
TF fabaeed193d5b814dc48b281f7f18894db84b2ad648a954c2fae0713c783ea66
U1 d7e4b35b368fb9f435dc12df10259a737c381eb57eda5c11812219bedf7b55bc
VA d12298822e1285301845ce599e30b83716a78d35ada76c91f89b01566c508d8e
DR 8592b4c35dd1ff44e56132b44c598b12c60a0111be9007c02a6109c6b14017d2
XT 45cc8c66b616e412e5f4c91ec88b4733eca3d401f58766ced2ec226ca847cba7
```
