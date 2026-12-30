<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-24-pi4-gles3-61366b85-fixed-b: Pi 4 dEQP-GLES3 fixed-b at 61366b85

commit: 61366b8568be3bdd53f8520417b4ee2a387a5670

The images were built and run as
`e75391c8394d9d5ad8d2350af20d699195aae971`. Main's history was rewritten
later; `61366b8568be3bdd53f8520417b4ee2a387a5670` is the same commit
there (same tree `a011f1ecdfd45f0118d70be3ffb16dc9ca096b0b`, author, dates and
message, different parent). The consoles therefore still print the old id.

Measured on the Raspberry Pi 4 (BCM2711 / V3D 4.2).

Session `fixed-b`: images T05c T05ca T05cb T05cc T05d T06 T07 T08 T09 T10 T11 T12 T13 T14 T14a1 T14aa T14aa1 TF1 TF1a TF1a1 TF1aa TF1aaa TF1aaaa TF1b TF1b1 TF1ba TF1baa TF1baaa TF1c TF2 TF2a TF2a1 TF2aa TF2aaa TF2aaaa TF2b TF2b1 TF2ba TF2baa TF2c1 TF2ca TF2caa UB1 UB2 UB3 UA1 UA2 UA3 of `tools/cts/pi4-gles3-tree.txt`, written as a slice by `tools/cts/pi4-session-readme.py --slice` from the session's records (redacted by `tools/cts/console-redact.py`). Files: `<LABEL>.console.txt`, `<LABEL>.tally.txt` and `cycles.txt` where the session kept them. `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`.
