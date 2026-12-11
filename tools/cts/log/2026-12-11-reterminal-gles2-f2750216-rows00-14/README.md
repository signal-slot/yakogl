<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-11-reterminal-gles2-f2750216-rows00-14: Pi 4 dEQP-GLES2 rows00-14 at f2750216, measured on the reTerminal (CM4)

commit: f275021684a89eab8615abd57a69b1ecbf6eaef8

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-11-reterminal-pi4-gles2-f2750216-rows00-14` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2026-12-11-reterminal-pi4-gles2-f2750216-rows00-14`: rows 1-15 of `tools/cts/pi4-full-tree.txt` (15 images: AL D E F1 FB1 FB2 FF H LA MISC NS RT S1 S2 S3).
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

Plan #376 item rt-g2-a: rows 0-14 of tools/cts/pi4-full-tree.txt (dEQP-GLES2), images built with tools/cts/pi4-deqp-images.sh from a clean checkout of origin/main f275021684a89eab8615abd57a69b1ecbf6eaef8, run with TREE_ROWS=0-14 tools/board.sh reterminal tree. The console came from the farm's reterminal-console through BOARD_UART=file: (serial_read replies appended through tools/console_unescape.py --json); each console here is the run's console.raw through tools/cts/console-redact.py, with the Linux login banner's IPv6 address written <addr6>. Every row: rc=0 verdict=done boot_verdict=complete resets=0, back in Linux by the PM watchdog (back_after 339-354 s). S1's closing v3d_deqp block is missing: the watchdog reset came right after its 'deqp: summary: 2949 cases begun, 2949 with a result' line (complete=1), so its verdict is board.sh's result=legacy:deqp_summary.
