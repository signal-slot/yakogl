<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-11-reterminal-gles3-84bc7a3e-rows16-31: Pi 4 dEQP-GLES3 rows16-31 at 84bc7a3e, measured on the reTerminal (CM4)

commit: 84bc7a3e33bc175fb62c9ff7be87c909bbdff620

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-11-reterminal-pi4-gles3-84bc7a3e-rows16-31` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2026-12-11-reterminal-pi4-gles3-84bc7a3e-rows16-31`: rows 17-32 of `tools/cts/pi4-gles3-tree.txt` (16 images: LT M1 PR R1 SQ S01 S02 S03 S03a1 S03a2a S03a2b S03a3a S03a3b S03a3c S03a4a S03a4b).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 17 | LT | 56 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 18 | M1 | 443 | 6 | 58 | 0 | - | - | - | DONE |
| 19 | PR | 504 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 20 | R1 | 285 | 2 | 12 | 4 | - | - | - | DONE |
| 21 | SQ | 931 | 6 | 9 | 0 | - | - | - | DONE |
| 22 | S01 | 861 | 0 | 0 | 0 | - | - | - | DONE |
| 23 | S02 | 392 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 24 | S03 | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 25 | S03a1 | 1 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 26 | S03a2a | 82 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 27 | S03a2b | 108 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 28 | S03a3a | 83 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 29 | S03a3b | 81 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 30 | S03a3c | 26 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 31 | S03a4a | 85 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 32 | S03a4b | 87 | 18 | 0 | 0 | - | - | - | DONE |
