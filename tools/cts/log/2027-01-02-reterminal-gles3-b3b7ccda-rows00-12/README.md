<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-reterminal-gles3-b3b7ccda-rows00-12: Pi 4 dEQP-GLES3 rows00-12 at b3b7ccda, measured on the reTerminal (CM4)

commit: b3b7ccda65fc24f775256184b8f3fe09472e3d90

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2027-01-02-reterminal-pi4-gles3-b3b7ccda-rows00-12` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2027-01-02-reterminal-pi4-gles3-b3b7ccda-rows00-12`: rows 1-13 of `tools/cts/pi4-gles3-tree.txt` (13 images: A1 B1 C1 D1 FB1 FB2 FB3 FB4 FO1 FO2 FO3 FO4 FO5).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 1 | A1 | 472 | 0 | 0 | 0 | 55 s | 0 | 0 | DONE, all passed |
| 2 | B1 | 695 | 0 | 0 | 0 | 27 s | 0 | 0 | DONE, all passed |
| 3 | C1 | 602 | 0 | 0 | 0 | 31 s | 0 | 0 | DONE, all passed |
| 4 | D1 | 367 | 0 | 76 | 0 | 23 s | 0 | 0 | DONE, none failed |
| 5 | FB1 | 580 | 0 | 0 | 0 | 17 s | 0 | 0 | DONE, all passed |
| 6 | FB2 | 464 | 0 | 146 | 0 | 35 s | 0 | 0 | DONE, none failed |
| 7 | FB3 | 293 | 0 | 36 | 0 | 22 s | 0 | 0 | DONE, none failed |
| 8 | FB4 | 444 | 0 | 65 | 0 | 35 s | 0 | 0 | DONE, none failed |
| 9 | FO1 | 677 | 0 | 0 | 0 | 37 s | 0 | 0 | DONE, all passed |
| 10 | FO2 | 475 | 0 | 0 | 0 | 26 s | 0 | 0 | DONE, all passed |
| 11 | FO3 | 227 | 0 | 0 | 0 | 14 s | 0 | 0 | DONE, all passed |
| 12 | FO4 | 450 | 0 | 0 | 0 | 28 s | 0 | 0 | DONE, all passed |
| 13 | FO5 | 475 | 0 | 0 | 0 | 49 s | 0 | 0 | DONE, all passed |

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4: BCM2711, V3D 4.2), not on the Raspberry Pi 4.**
Plan #638, item g3-00 (issue #339): rows 0-12 (0-based filter lines; images A1 to FO5) of tools/cts/pi4-gles3-tree.txt, built from a clean checkout of b3b7ccda65fc with DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh and no MSAA override, run once each with tools/board.sh reterminal tree. The console was read by board.sh from the leased serial adapter (BOARD_UART=rfc2217://...). Every image ran once; none was run again. The board was back on Linux after the last row, with no tryboot.txt and no staged image left in /boot/firmware.
D1 reports one job past 1000 ms that ended (3170 ms); no image reports an MMU fault, a recovery or a hang.
Verdict lines as tools/board.sh printed them:
```
board.sh reterminal A1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal B1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal C1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=340s measured_on=reTerminal(CM4)
board.sh reterminal D1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal FB1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal FB2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=340s measured_on=reTerminal(CM4)
board.sh reterminal FB3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
board.sh reterminal FB4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=340s measured_on=reTerminal(CM4)
board.sh reterminal FO1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal FO2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=352s measured_on=reTerminal(CM4)
board.sh reterminal FO3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal FO4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
board.sh reterminal FO5 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=354s measured_on=reTerminal(CM4)
```
