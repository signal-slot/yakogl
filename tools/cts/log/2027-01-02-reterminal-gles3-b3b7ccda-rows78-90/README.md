<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-reterminal-gles3-b3b7ccda-rows78-90: Pi 4 dEQP-GLES3 rows78-90 at b3b7ccda, measured on the reTerminal (CM4)

commit: b3b7ccda65fc24f775256184b8f3fe09472e3d90

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2027-01-02-reterminal-pi4-gles3-b3b7ccda-rows78-90` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2027-01-02-reterminal-pi4-gles3-b3b7ccda-rows78-90`: rows 79-91 of `tools/cts/pi4-gles3-tree.txt` (13 images: T04 F3C1 F3C2 F3C3 F3C4 F3F1 F3F2 F3F3 F3F4 F3F5 F3S1 F3S2 T05a).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 79 | T04 | 112 | 0 | 12 | 0 | 16 s | 0 | 0 | DONE, none failed |
| 80 | F3C1 | 14 | 0 | 0 | 0 | 2 s | 0 | 0 | DONE, all passed |
| 81 | F3C2 | 14 | 0 | 0 | 0 | 2 s | 0 | 0 | DONE, all passed |
| 82 | F3C3 | 14 | 0 | 0 | 0 | 2 s | 0 | 0 | DONE, all passed |
| 83 | F3C4 | 14 | 0 | 0 | 0 | 2 s | 0 | 0 | DONE, all passed |
| 84 | F3F1 | 15 | 0 | 0 | 0 | 2 s | 0 | 0 | DONE, all passed |
| 85 | F3F2 | 15 | 0 | 0 | 0 | 3 s | 0 | 0 | DONE, all passed |
| 86 | F3F3 | 15 | 0 | 0 | 0 | 2 s | 0 | 0 | DONE, all passed |
| 87 | F3F4 | 14 | 0 | 1 | 0 | 2 s | 0 | 0 | DONE, none failed |
| 88 | F3F5 | 0 | 0 | 11 | 0 | 1 s | 0 | 0 | DONE, none failed |
| 89 | F3S1 | 13 | 0 | 0 | 0 | 1 s | 0 | 0 | DONE, all passed |
| 90 | F3S2 | 13 | 0 | 0 | 0 | 1 s | 0 | 0 | DONE, all passed |
| 91 | T05a | 192 | 0 | 4 | 0 | 9 s | 0 | 0 | DONE, none failed |

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4: BCM2711, V3D 4.2), not on the Raspberry Pi 4.**
Plan #638, item g3-78 (issue #339): rows 78-90 (0-based filter lines; images T04 to T05a) of tools/cts/pi4-gles3-tree.txt, built from a clean checkout of b3b7ccda65fc with DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh and no MSAA override, run once each with tools/board.sh reterminal tree. The console was read by board.sh from the leased serial adapter (BOARD_UART=rfc2217://...). Every image ran once; none was run again. The board was back on Linux after the last image.
Verdict lines as tools/board.sh printed them:
```
board.sh reterminal T04 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal F3C1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal F3C2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal F3C3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
board.sh reterminal F3C4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
board.sh reterminal F3F1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal F3F2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal F3F3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal F3F4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal F3F5 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal F3S1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal F3S2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal T05a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=355s measured_on=reTerminal(CM4)
```
