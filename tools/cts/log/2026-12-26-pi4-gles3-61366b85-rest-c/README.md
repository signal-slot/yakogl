<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-26-pi4-gles3-61366b85-rest-c: Pi 4 dEQP-GLES3 rest-c at 61366b85

commit: 61366b8568be3bdd53f8520417b4ee2a387a5670

The images were built and run as
`e75391c8394d9d5ad8d2350af20d699195aae971`. Main's history was rewritten
later; `61366b8568be3bdd53f8520417b4ee2a387a5670` is the same commit
there (same tree `a011f1ecdfd45f0118d70be3ffb16dc9ca096b0b`, author, dates and
message, different parent). The consoles therefore still print the old id.

Measured on the Raspberry Pi 4 (BCM2711 / V3D 4.2).

Session `rest-c`: images S22 S23 S24 S25 S26 S27 S5f S5v S30 S31 T01 T02 T03 T04 F3C1 F3C2 of `tools/cts/pi4-gles3-tree.txt`, written as a slice by `tools/cts/pi4-session-readme.py --slice` from the session's records (redacted by `tools/cts/console-redact.py`). Files: `<LABEL>.console.txt`, `<LABEL>.tally.txt` and `cycles.txt` where the session kept them. `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`.
