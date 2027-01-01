<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-reterminal-gles3-b3b7ccda-rows13-25: Pi 4 dEQP-GLES3 rows13-25 at b3b7ccda, measured on the reTerminal (CM4)

commit: b3b7ccda65fc24f775256184b8f3fe09472e3d90

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2027-01-01-reterminal-pi4-gles3-b3b7ccda-rows13-25` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2027-01-01-reterminal-pi4-gles3-b3b7ccda-rows13-25`: rows 14-26 of `tools/cts/pi4-gles3-tree.txt` (13 images: FO6 FR1 FR2 LT M1 PR R1 SQ S01 S02 S03 S03a1 S03a2a).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 14 | FO6 | 866 | 0 | 0 | 0 | 70 s | 0 | 0 | DONE, all passed |
| 15 | FR1 | 372 | 0 | 48 | 0 | 18 s | 0 | 0 | DONE, none failed |
| 16 | FR2 | 453 | 0 | 67 | 0 | 20 s | 0 | 0 | DONE, none failed |
| 17 | LT | 56 | 0 | 0 | 0 | 2 s | 0 | 0 | DONE, all passed |
| 18 | M1 | 465 | 0 | 42 | 0 | 22 s | 0 | 0 | DONE, none failed |
| 19 | PR | 504 | 0 | 0 | 0 | 26 s | 0 | 0 | DONE, all passed |
| 20 | R1 | 299 | 0 | 0 | 4 | 19 s | 0 | 0 | DONE, none failed |
| 21 | SQ | 937 | 0 | 9 | 0 | 29 s | 0 | 0 | DONE, none failed |
| 22 | S01 | 861 | 0 | 0 | 0 | 57 s | 0 | 0 | DONE, all passed |
| 23 | S02 | 392 | 0 | 0 | 0 | 17 s | 0 | 0 | DONE, all passed |
| 24 | S03 | 1 | 0 | 0 | 0 | 0 s | 0 | 0 | DONE, all passed |
| 25 | S03a1 | 1 | 0 | 0 | 0 | 1 s | 0 | 0 | DONE, all passed |
| 26 | S03a2a | 82 | 0 | 0 | 0 | 41 s | 0 | 0 | DONE, all passed |

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4: BCM2711, V3D 4.2), not on the Raspberry Pi 4.**
Plan #638, item g3-13 (issue #339): rows 13-25 (0-based filter lines; images FO6 to S03a2a) of tools/cts/pi4-gles3-tree.txt, built from a clean checkout of b3b7ccda65fc with DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh and no MSAA override, run once each with tools/board.sh reterminal tree. The console was read by board.sh from the leased serial adapter (BOARD_UART=rfc2217://...). Every image ran once; none was run again.
Verdict lines as tools/board.sh printed them:
```
board.sh reterminal FO6 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=353s measured_on=reTerminal(CM4)
board.sh reterminal FR1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal FR2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal LT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal M1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
board.sh reterminal PR rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=351s measured_on=reTerminal(CM4)
board.sh reterminal R1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_5 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
board.sh reterminal SQ rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
board.sh reterminal S01 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal S02 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal S03 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal S03a1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal S03a2a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
```
