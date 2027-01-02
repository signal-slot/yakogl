<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-reterminal-gles3-b3b7ccda-rows26-38: Pi 4 dEQP-GLES3 rows26-38 at b3b7ccda, measured on the reTerminal (CM4)

commit: b3b7ccda65fc24f775256184b8f3fe09472e3d90

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2027-01-02-reterminal-pi4-gles3-b3b7ccda-rows26-38` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2027-01-02-reterminal-pi4-gles3-b3b7ccda-rows26-38`: rows 27-39 of `tools/cts/pi4-gles3-tree.txt` (13 images: S03a2b S03a3a S03a3b S03a3c S03a4a S03a4b S03a5a S03a5b S03a6a S03a6b S03a6c S03a6d S03a7a).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 27 | S03a2b | 108 | 0 | 0 | 0 | 97 s | 0 | 0 | DONE, all passed |
| 28 | S03a3a | 83 | 0 | 0 | 0 | 124 s | 0 | 0 | DONE, all passed |
| 29 | S03a3b | 81 | 0 | 0 | 0 | 49 s | 0 | 0 | DONE, all passed |
| 30 | S03a3c | 26 | 0 | 0 | 0 | 58 s | 0 | 0 | DONE, all passed |
| 31 | S03a4a | 85 | 0 | 0 | 0 | 59 s | 0 | 0 | DONE, all passed |
| 32 | S03a4b | 105 | 0 | 0 | 0 | 43 s | 0 | 0 | DONE, all passed |
| 33 | S03a5a | 68 | 0 | 0 | 0 | 54 s | 0 | 0 | DONE, all passed |
| 34 | S03a5b | 122 | 0 | 0 | 0 | 94 s | 0 | 0 | DONE, all passed |
| 35 | S03a6a | 45 | 0 | 0 | 0 | 57 s | 0 | 0 | DONE, all passed |
| 36 | S03a6b | 12 | 0 | 0 | 0 | 41 s | 0 | 0 | DONE, all passed |
| 37 | S03a6c | 12 | 0 | 0 | 0 | 41 s | 0 | 0 | DONE, all passed |
| 38 | S03a6d | 121 | 0 | 0 | 0 | 61 s | 0 | 0 | DONE, all passed |
| 39 | S03a7a | 88 | 0 | 0 | 0 | 48 s | 0 | 0 | DONE, all passed |

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4: BCM2711, V3D 4.2), not on the Raspberry Pi 4.**
Plan #638, item g3-26 (issue #339): rows 26-38 (0-based filter lines; images S03a2b to S03a7a) of tools/cts/pi4-gles3-tree.txt, built from a clean checkout of b3b7ccda65fc with DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh and no MSAA override, run once each with tools/board.sh reterminal tree. The console was read by board.sh from the leased serial adapter (BOARD_UART=rfc2217://...). Every image ran once; none was run again.

Verdict lines as tools/board.sh printed them:
```
board.sh reterminal S03a2b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
board.sh reterminal S03a3a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=350s measured_on=reTerminal(CM4)
board.sh reterminal S03a3b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=354s measured_on=reTerminal(CM4)
board.sh reterminal S03a3c rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal S03a4a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal S03a4b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal S03a5a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal S03a5b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal S03a6a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal S03a6b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
board.sh reterminal S03a6c rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal S03a6d rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal S03a7a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
board.sh reterminal S03a2b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
board.sh reterminal S03a3a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=350s measured_on=reTerminal(CM4)
board.sh reterminal S03a3b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=354s measured_on=reTerminal(CM4)
board.sh reterminal S03a3c rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal S03a4a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal S03a4b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal S03a5a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=342s measured_on=reTerminal(CM4)
board.sh reterminal S03a5b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal S03a6a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=344s measured_on=reTerminal(CM4)
board.sh reterminal S03a6b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=348s measured_on=reTerminal(CM4)
board.sh reterminal S03a6c rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal S03a6d rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=349s measured_on=reTerminal(CM4)
board.sh reterminal S03a7a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
```
