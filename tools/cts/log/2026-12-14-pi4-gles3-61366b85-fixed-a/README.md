<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-14-pi4-gles3-61366b85-fixed-a: Pi 4 dEQP-GLES3 fixed-a at 61366b85

commit: 61366b8568be3bdd53f8520417b4ee2a387a5670

The images were built and run as
`e75391c8394d9d5ad8d2350af20d699195aae971`. Main's history was rewritten
later; `61366b8568be3bdd53f8520417b4ee2a387a5670` is the same commit
there (same tree `a011f1ecdfd45f0118d70be3ffb16dc9ca096b0b`, author, dates and
message, different parent). The consoles therefore still print the old id.

Measured on the Raspberry Pi 4 (BCM2711 / V3D 4.2).

Session `fixed-a`: images FB2 FB3 FB4 FR2 LT M1 R1 SQ S02 S03 S03a1 S03a2a S03a2b S03a3a S03a3b S03a3c S03a4a S03a4b S03a5a S03a5b S03a6a S03a6b S03a6c S03a6d S03a7a S03a7b S04 S05 S06 S07 S08 S10 S16 S32a S32b S32c1 S32c2 S32c3 S32c4 S32d T05a T05b of `tools/cts/pi4-gles3-tree.txt`, written as a slice by `tools/cts/pi4-session-readme.py --slice` from the session's records (redacted by `tools/cts/console-redact.py`). Files: `<LABEL>.console.txt`, `<LABEL>.tally.txt` and `cycles.txt` where the session kept them. `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`.
