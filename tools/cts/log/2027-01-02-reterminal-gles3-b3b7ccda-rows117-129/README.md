<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-reterminal-gles3-b3b7ccda-rows117-129: Pi 4 dEQP-GLES3 rows117-129 at b3b7ccda, measured on the reTerminal (CM4)

commit: b3b7ccda65fc24f775256184b8f3fe09472e3d90

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2027-01-02-reterminal-pi4-gles3-b3b7ccda-rows117-129` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2027-01-02-reterminal-pi4-gles3-b3b7ccda-rows117-129`: rows 118-130 of `tools/cts/pi4-gles3-tree.txt` (13 images: T17b TF1 TF1a TF1a1 TF1aa TF1aaa TF1aaaa TF1b TF1b1 TF1ba TF1baa TF1baaa TF1c).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 118 | T17b | 180 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 119 | TF1 | 5 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 120 | TF1a | 3 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 121 | TF1a1 | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 122 | TF1aa | 2 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 123 | TF1aaa | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 124 | TF1aaaa | 177 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 125 | TF1b | 8 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 126 | TF1b1 | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 127 | TF1ba | 2 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 128 | TF1baa | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 129 | TF1baaa | 177 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 130 | TF1c | 66 | 0 | 0 | 0 | - | - | - | DONE, all passed |

Plan #638, item g3-117 (issue #339): rows 117-129 (0-based filter lines; images T17b to TF1c) of tools/cts/pi4-gles3-tree.txt, built from a clean checkout of b3b7ccda65fc with DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh and no MSAA override, run once each with tools/board.sh reterminal tree. The console was read by board.sh from the leased serial adapter (BOARD_UART=rfc2217://...). Every image ran once; none was run again. The board was back on Linux after the last row, with no tryboot.txt and no staged image left in /boot/firmware.
Verdict lines as tools/board.sh printed them:
```
board.sh reterminal T17b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal TF1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=351s measured_on=reTerminal(CM4)
board.sh reterminal TF1a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=353s measured_on=reTerminal(CM4)
board.sh reterminal TF1a1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
board.sh reterminal TF1aa rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal TF1aaa rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal TF1aaaa rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal TF1b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal TF1b1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
board.sh reterminal TF1ba rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=350s measured_on=reTerminal(CM4)
board.sh reterminal TF1baa rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal TF1baaa rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal TF1c rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=350s measured_on=reTerminal(CM4)
```
