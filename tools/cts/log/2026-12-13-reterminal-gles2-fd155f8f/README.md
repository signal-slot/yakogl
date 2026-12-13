<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-13-reterminal-gles2-fd155f8f: Pi 4 dEQP-GLES2 AL D E F1 FB1 FB2 FF H LA MISC NS RT S1 S2 S3 S4 S5f S5v SMALL T1 T2 T3 T4 T5 TF U1 VA DR XT at fd155f8f, measured on the reTerminal (CM4)

commit: fd155f8fb8ae5c153755787e0dab6e1c19669c2f

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-13-reterminal-pi4-gles2-fd155f8f` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2026-12-13-reterminal-pi4-gles2-fd155f8f`: rows 1-29 of `tools/cts/pi4-full-tree.txt` (29 images: AL D E F1 FB1 FB2 FF H LA MISC NS RT S1 S2 S3 S4 S5f S5v SMALL T1 T2 T3 T4 T5 TF U1 VA DR XT).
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
| 14 | S2 | 1908 | 2 | 0 | 0 | - | - | - | DONE |
| 15 | S3 | 2171 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 16 | S4 | 2012 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 17 | S5f | 98 | 0 | 0 | 0 | - | - | - | complete |
| 18 | S5v | 100 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 19 | SMALL | 227 | 0 | 0 | 0 | - | - | - | complete |
| 20 | T1 | 181 | 0 | 0 | 0 | - | - | - | complete |
| 21 | T2 | 248 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 22 | T3 | 304 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 23 | T4 | 67 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 24 | T5 | 7 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 25 | TF | 17 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 26 | U1 | 1267 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 27 | VA | 571 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 28 | DR | 101 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 29 | XT | 3 | 0 | 9 | 0 | - | - | - | complete |

## Refusing cases

| image | case | cause | issue |
|---|---|---|---|
| S2 | dEQP-GLES2.functional.shaders.conversions.matrix_to_matrix.mat2_to_mat4_fragment | Image comparison failed (fragment variant only); same Fail on the reTerminal at f2750216 | draft: v3d: two dEQP-GLES2 shaders.conversions fragment cases fail image comparison on the reTerminal (CM4) |
| S2 | dEQP-GLES2.functional.shaders.conversions.vector_combine.bool_ivec2_to_ivec3_fragment | Image comparison failed (fragment variant only); same Fail on the reTerminal at f2750216 | draft: v3d: two dEQP-GLES2 shaders.conversions fragment cases fail image comparison on the reTerminal (CM4) |

Plan #300 item reterminal-tree-2: the whole tools/cts/pi4-full-tree.txt (29 rows, dEQP-GLES2) in one session, images built with tools/cts/pi4-deqp-images.sh from a clean checkout of origin/main fd155f8fb8ae5c153755787e0dab6e1c19669c2f (it holds a7afdca48, the DEPTH_COMPONENT24 fix), run with tools/board.sh reterminal tree. Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4. Every row: rc=0 verdict=done boot_verdict=complete resets=0, back in Linux by the PM watchdog (back_after 340-837 s; the longer ones waited for the console copy, not the board).
The console came from the farm's reterminal-console through BOARD_UART=file: (serial_read replies appended with the MCP's escapes undone by tools/console_unescape.py). Each console here is the run's console.raw with its NUL bytes removed (a reset glitch byte before the firmware log), the Linux login banner's IPv6 address written <addr6>, then tools/cts/console-redact.py.
S1's console lacks its first 8491 bytes: they fell out of the console MCP's 1 MiB buffer before they were copied (the Linux shutdown, the firmware log and the image's first lines up to its 'board: PM watchdog resets ...' line). Every S1 test case line is there (2949 begun, 2949 with a result); the build is named by S1's 'v3d_deqp: build fd155f8fb INCOMPLETE' line. That line is the image's record deadline (210 s after boot) reached at case 2880 and printed in the middle of the run; dEQP went on and finished all 2949 cases ('deqp: summary: 2949 cases begun, 2949 with a result'), and the watchdog reset cut the closing block after that summary line.
