<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-29-reterminal-gles2-0e958d2a: Pi 4 dEQP-GLES2 AL D E F1 FB1 FB2 FF H LA MISC NS RT S1 S2 S3 S4 S5f S5v SMALL T1 T2 T3 T4 T5 TF U1 VA DR XT at 0e958d2a, measured on the reTerminal (CM4)

commit: 0e958d2a8c345477560f54472be2256da21b9077

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-29-reterminal-pi4-gles2-0e958d2a` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2026-12-29-reterminal-pi4-gles2-0e958d2a`: rows 1-29 of `tools/cts/pi4-full-tree.txt` (29 images: AL D E F1 FB1 FB2 FF H LA MISC NS RT S1 S2 S3 S4 S5f S5v SMALL T1 T2 T3 T4 T5 TF U1 VA DR XT).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 1 | AL | 57 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 2 | D | 292 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 3 | E | 352 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 4 | F1 | 1923 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 5 | FB1 | 390 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 6 | FB2 | 319 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 7 | FF | 4 | 0 | 0 | 1 | - | - | - | DONE, none failed |
| 8 | H | 651 | 0 | 0 | 3 | - | - | - | DONE, none failed |
| 9 | LA | 19 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 10 | MISC | 54 | 0 | 16 | 0 | - | - | - | DONE, none failed |
| 11 | NS | 633 | 0 | 9 | 0 | - | - | - | DONE, none failed |
| 12 | RT | 200 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 13 | S1 | 2949 | 0 | 0 | 0 | - | - | - | complete |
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

The whole dEQP-GLES2 tree: every row of `tools/cts/pi4-full-tree.txt`, one session, `tools/cts/board-stage.sh reterminal deqp` from a clean checkout of the commit above. The console came through the console file route (`RETERMINAL_CONSOLE_LOG`), filled from the leased serial console by `tools/cts/imx8mp-glmark2-console-relay.py` (lost 0 bytes); `RETERMINAL_END_RE` was unset, the default end line.
The runner (`tools/board.sh reterminal tree`) gave 28 rows `rc=0 verdict=done boot_verdict=complete resets=0` and row 13 (S1) `rc=4 verdict=failed boot_verdict=complete result=legacy:v3d_deqp_INCOMPLETE resets=0`: image S1 took its record at the photo deadline while dEQP was still running, and dEQP ended after it (`deqp: summary: 2949 cases begun, 2949 with a result, 0 without`, then `v3d_deqp: build 0e958d2a8 INCOMPLETE END (dEQP ended after the record)`). The capture went on to that last line, so every case of S1 has its case line, the `unary_operator.pre_increment_*` cases among them.
The tree tally (`tools/board.sh reterminal tally`, `tools/cts/es2-tree-gate.py`): `Fail 0`, `NoResult 0`, `crashes 0`, `NotSupported 34`, all in `tools/cts/es2-accepted.txt`; `stage1: PASS`. No GPU recovery and no reset in any row; nothing was rerun.
