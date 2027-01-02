<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-reterminal-gles3-b3b7ccda-rows104-116: Pi 4 dEQP-GLES3 rows104-116 at b3b7ccda, measured on the reTerminal (CM4)

commit: b3b7ccda65fc24f775256184b8f3fe09472e3d90

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2027-01-02-reterminal-pi4-gles3-b3b7ccda-rows104-116` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2027-01-02-reterminal-pi4-gles3-b3b7ccda-rows104-116`: rows 105-117 of `tools/cts/pi4-gles3-tree.txt` (13 images: T13 T14 T14a1 T14aa T14aa1 T14b T15 T16 T17 T17a1 T17aa T17aaa T17aaaa).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 105 | T13 | 312 | 0 | 0 | 0 | 17 s | 0 | 0 | DONE, all passed |
| 106 | T14 | 225 | 0 | 0 | 0 | 30 s | 0 | 0 | DONE, all passed |
| 107 | T14a1 | 1 | 0 | 0 | 0 | 1 s | 0 | 0 | DONE, all passed |
| 108 | T14aa | 15 | 0 | 0 | 0 | 26 s | 0 | 0 | DONE, all passed |
| 109 | T14aa1 | 1 | 0 | 0 | 0 | 2 s | 0 | 0 | DONE, all passed |
| 110 | T14b | 174 | 0 | 0 | 0 | 23 s | 0 | 0 | DONE, all passed |
| 111 | T15 | 0 | 0 | 432 | 0 | 14 s | 0 | 0 | DONE, none failed |
| 112 | T16 | 0 | 0 | 504 | 0 | 16 s | 0 | 0 | DONE, none failed |
| 113 | T17 | 181 | 0 | 72 | 0 | 19 s | 0 | 0 | DONE, none failed |
| 114 | T17a1 | 1 | 0 | 0 | 0 | 0 s | 0 | 0 | DONE, all passed |
| 115 | T17aa | 1 | 0 | 0 | 0 | 0 s | 0 | 0 | DONE, all passed |
| 116 | T17aaa | 1 | 0 | 0 | 0 | 0 s | 0 | 0 | DONE, all passed |
| 117 | T17aaaa | 68 | 0 | 0 | 0 | 7 s | 0 | 0 | DONE, all passed |

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4: BCM2711, V3D 4.2), not on the Raspberry Pi 4.**
Plan #638, item g3-104 (issue #339): rows 104-116 (0-based filter lines; images T13 to T17aaaa) of tools/cts/pi4-gles3-tree.txt, built from a clean checkout of b3b7ccda65fc with DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh and no MSAA override, run once each with tools/board.sh reterminal tree. The console was read by board.sh from the leased serial adapter (BOARD_UART=rfc2217://...). Every image ran once; none was run again. The board was back on Linux after the last image.
Verdict lines as tools/board.sh printed them:
```
board.sh reterminal T13 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal T14 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal T14a1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal T14aa rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=351s measured_on=reTerminal(CM4)
board.sh reterminal T14aa1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal T14b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
board.sh reterminal T15 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
board.sh reterminal T16 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal T17 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal T17a1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal T17aa rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal T17aaa rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal T17aaaa rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=352s measured_on=reTerminal(CM4)
```
