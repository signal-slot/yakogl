<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-15-reterminal-gltest-7819eb3e-mrt4knob: gl_test images g245-mrt4knob at 7819eb3e, measured on the reTerminal (CM4)

commit: 7819eb3e351fe5847bb660d23ebfdb5ac62c3457

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Records of `tools/board.sh reterminal` (records/reterminal/, gitignored) made into a slice by tools/cts/pi4-slice.py: each image's console is `<name>.console.txt`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## g245-mrt4knob

- record: `20261215-2314-g245-mrt4knob-e0a0480a`
- image sha256: `e0a0480a3e4b885d437733d41a716becead476017236bd1623bee5e9912ce899`
- image build: V3D_BUILD=7819eb3e3
- board_measured: reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2), the Raspberry Pi 4's SoC and GPU; not measured on the Raspberry Pi 4

```
board.sh reterminal g245-mrt4knob rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:gl_test_case resets=0 record=absent back_after=314s measured_on=reTerminal(CM4)
```
