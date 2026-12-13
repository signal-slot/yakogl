<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-13-reterminal-gles3-84bc7a3e-rows80-95: Pi 4 dEQP-GLES3 rows80-95 at 84bc7a3e, measured on the reTerminal (CM4)

commit: 84bc7a3e33bc175fb62c9ff7be87c909bbdff620

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-13-reterminal-pi4-gles3-84bc7a3e-rows80-95` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2026-12-13-reterminal-pi4-gles3-84bc7a3e-rows80-95`: rows 81-96 of `tools/cts/pi4-gles3-tree.txt` (16 images: F3C2 F3C3 F3C4 F3F1 F3F2 F3F3 F3F4 F3F5 F3S1 F3S2 T05a T05b T05c T05ca T05cb T05cc).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 81 | F3C2 | 14 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 82 | F3C3 | 14 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 83 | F3C4 | 14 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 84 | F3F1 | 15 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 85 | F3F2 | 15 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 86 | F3F3 | 15 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 87 | F3F4 | 14 | 0 | 1 | 0 | - | - | - | DONE, none failed |
| 88 | F3F5 | 0 | 0 | 11 | 0 | - | - | - | DONE, none failed |
| 89 | F3S1 | 13 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 90 | F3S2 | 13 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 91 | T05a | 192 | 0 | 4 | 0 | - | - | - | DONE, none failed |
| 92 | T05b | 12 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 93 | T05c | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 94 | T05ca | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 95 | T05cb | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 96 | T05cc | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
