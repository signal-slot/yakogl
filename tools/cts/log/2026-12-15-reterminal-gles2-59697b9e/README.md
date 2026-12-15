<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-15-reterminal-gles2-59697b9e: Pi 4 dEQP-GLES2 AL D E F1 FB1 FB2 FF H LA MISC NS RT S1 S2 S3 S4 S5f S5v SMALL T1 T2 T3 T4 T5 TF U1 VA DR XT at 59697b9e, measured on the reTerminal (CM4)

commit: 59697b9e09d6fa1ef80b359b02ecd68fbfaafa8d

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-15-reterminal-pi4-gles2-59697b9e` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2026-12-15-reterminal-pi4-gles2-59697b9e`: rows 1-29 of `tools/cts/pi4-full-tree.txt` (29 images: AL D E F1 FB1 FB2 FF H LA MISC NS RT S1 S2 S3 S4 S5f S5v SMALL T1 T2 T3 T4 T5 TF U1 VA DR XT).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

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

Plan #300 item reterminal-tree-4: the whole tools/cts/pi4-full-tree.txt (29 rows, dEQP-GLES2) in one session, images built with tools/cts/pi4-deqp-images.sh from a clean checkout of origin/main 59697b9e09d6fa1ef80b359b02ecd68fbfaafa8d (it holds 281d80a66, the V3D r5 C-term fix of the two S2 shaders.conversions fragment cases, and tests/es2_v3d_conv_cterm.rs), run with tools/board.sh reterminal tree. Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4. Every row: rc=0 verdict=done boot_verdict=complete resets=0, back in Linux by the PM watchdog.
The console came from the farm's reterminal-console through BOARD_UART=file:, the file filled by tools/cts/imx8mp-glmark2-console-relay.py (the console MCP's serial_read, once a second; it reported 0 bytes lost). Each console here is the run's console.txt with its NUL bytes removed, then tools/cts/console-redact.py.

## Prediction against the record

`predictions.txt` was written at 2026-12-15T01:27Z, before the images were built (the first tryboot is 01:34:43Z). Whole tree, mustpass view (tools/board.sh reterminal tally, es2-tree-gate.py):

| | predicted | record |
|---|---|---|
| Fail | 0 | 0 |
| crashes | 0 | 0 |
| NoResult | 0 | 0 |
| NotSupported | 34 (es2-accepted.txt) | 34, all in es2-accepted.txt |
| Pass | 17127 | 17127 |
| other | 4 (FF 1, H 3) | 4 (CompatibilityWarning flush_finish.flush_wait; QualityWarning rasterization.interpolation basic.lines, projected.lines, projected.lines_wide) |
| S2 | 1910 Pass, 0 Fail | 1910 Pass, 0 Fail |
| stage1 | PASS | PASS |

The two Fail of tools/cts/log/2026-12-13-reterminal-gles2-fd155f8f/ now pass on the board:
dEQP-GLES2.functional.shaders.conversions.matrix_to_matrix.mat2_to_mat4_fragment (Pass) and
dEQP-GLES2.functional.shaders.conversions.vector_combine.bool_ivec2_to_ivec3_fragment (Pass).
Every other row gives fd155f8f's counts.
