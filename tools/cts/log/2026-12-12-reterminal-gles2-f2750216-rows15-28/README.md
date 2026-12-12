<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-12-reterminal-gles2-f2750216-rows15-28: Pi 4 dEQP-GLES2 rows15-28 at f2750216, measured on the reTerminal (CM4)

commit: f275021684a89eab8615abd57a69b1ecbf6eaef8

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-12-reterminal-pi4-gles2-f2750216-rows15-28` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2026-12-12-reterminal-pi4-gles2-f2750216-rows15-28`: rows 16-29 of `tools/cts/pi4-full-tree.txt` (14 images: S4 S5f S5v SMALL T1 T2 T3 T4 T5 TF U1 VA DR XT).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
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

Plan #376 item rt-g2-b: rows 15-28 of tools/cts/pi4-full-tree.txt (dEQP-GLES2; the last row is XT), images built with tools/cts/pi4-deqp-images.sh from a clean checkout of origin/main f275021684a89eab8615abd57a69b1ecbf6eaef8 (the commit of the rows 0-14 slice), run with TREE_ROWS=15-28 tools/board.sh reterminal tree. The console came from the farm's reterminal-console through BOARD_UART=file: (serial_read replies appended with the MCP's \xNN escapes undone); each console here is the run's console.raw through tools/cts/console-redact.py, with the Linux login banner's IPv6 address written <addr6>. Every row: rc=0 verdict=done boot_verdict=complete resets=0, back in Linux by the PM watchdog (back_after 338-353 s).
