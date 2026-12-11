<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-11-reterminal-gles3-84bc7a3e-rows00-15: Pi 4 dEQP-GLES3 rows00-15 at 84bc7a3e, measured on the reTerminal (CM4)

commit: 84bc7a3e33bc175fb62c9ff7be87c909bbdff620

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-11-reterminal-pi4-gles3-84bc7a3e-rows00-15` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2026-12-11-reterminal-pi4-gles3-84bc7a3e-rows00-15`: rows 1-16 of `tools/cts/pi4-gles3-tree.txt` (16 images: A1 B1 C1 D1 FB1 FB2 FB3 FB4 FO1 FO2 FO3 FO4 FO5 FO6 FR1 FR2).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 1 | A1 | 470 | 2 | 0 | 0 | - | - | - | DONE |
| 2 | B1 | 695 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 3 | C1 | 602 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 4 | D1 | 367 | 0 | 76 | 0 | - | - | - | DONE, none failed |
| 5 | FB1 | 573 | 0 | 7 | 0 | - | - | - | DONE |
| 6 | FB2 | 464 | 0 | 146 | 0 | - | - | - | DONE, none failed |
| 7 | FB3 | 293 | 0 | 36 | 0 | - | - | - | DONE, none failed |
| 8 | FB4 | 126 | 317 | 66 | 0 | - | - | - | DONE |
| 9 | FO1 | 677 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 10 | FO2 | 475 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 11 | FO3 | 227 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 12 | FO4 | 450 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 13 | FO5 | 475 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 14 | FO6 | 866 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 15 | FR1 | 372 | 0 | 48 | 0 | - | - | - | DONE, none failed |
| 16 | FR2 | 427 | 26 | 67 | 0 | - | - | - | DONE |
