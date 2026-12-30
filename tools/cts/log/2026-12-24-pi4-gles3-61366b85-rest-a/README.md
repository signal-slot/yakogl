<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-24-pi4-gles3-61366b85-rest-a: Pi 4 dEQP-GLES3 rest-a at 61366b85

commit: 61366b8568be3bdd53f8520417b4ee2a387a5670

The images were built and run as
`e75391c8394d9d5ad8d2350af20d699195aae971`. Main's history was rewritten
later; `61366b8568be3bdd53f8520417b4ee2a387a5670` is the same commit
there (same tree `a011f1ecdfd45f0118d70be3ffb16dc9ca096b0b`, author, dates and
message, different parent). The consoles therefore still print the old id.

Measured on the Raspberry Pi 4 (BCM2711 / V3D 4.2).

Session `rest-a`: images A1 B1 C1 D1 FB1 FO1 FO2 FO3 FO4 FO5 FO6 FR1 PR S01 of `tools/cts/pi4-gles3-tree.txt`, written as a slice by `tools/cts/pi4-session-readme.py --slice` from the session's records (redacted by `tools/cts/console-redact.py`). Files: `<LABEL>.console.txt`, `<LABEL>.tally.txt` and `cycles.txt` where the session kept them. `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`.
