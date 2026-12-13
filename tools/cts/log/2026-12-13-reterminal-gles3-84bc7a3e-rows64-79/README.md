<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-13-reterminal-gles3-84bc7a3e-rows64-79: Pi 4 dEQP-GLES3 rows64-79 at 84bc7a3e, measured on the reTerminal (CM4)

commit: 84bc7a3e33bc175fb62c9ff7be87c909bbdff620

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-13-reterminal-pi4-gles3-84bc7a3e-rows64-79` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2026-12-13-reterminal-pi4-gles3-84bc7a3e-rows64-79`: rows 65-80 of `tools/cts/pi4-gles3-tree.txt` (16 images: S5f S5v S30 S31 S32a S32b S32c1 S32c2 S32c3 S32c4 S32d T01 T02 T03 T04 F3C1).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 65 | S5f | 66 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 66 | S5v | 70 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 67 | S30 | 915 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 68 | S31 | 648 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 69 | S32a | 522 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 70 | S32b | 34 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 71 | S32c1 | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 72 | S32c2 | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 73 | S32c3 | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 74 | S32c4 | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 75 | S32d | 118 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 76 | T01 | 0 | 0 | 266 | 0 | - | - | - | DONE, none failed |
| 77 | T02 | 117 | 0 | 12 | 0 | - | - | - | DONE, none failed |
| 78 | T03 | 122 | 0 | 12 | 0 | - | - | - | DONE, none failed |
| 79 | T04 | 112 | 0 | 12 | 0 | - | - | - | DONE, none failed |
| 80 | F3C1 | 14 | 0 | 0 | 0 | - | - | - | DONE, all passed |
