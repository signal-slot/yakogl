<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-23-reterminal-gltest-78491f36-mrt4knob: gl_test images g245-mrt4knob at 78491f36, measured on the reTerminal (CM4)

commit: 78491f36461eac7e25e91449b684e6c772aa7557

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Records of `tools/board.sh reterminal` (records/reterminal/, gitignored) made into a slice by tools/cts/pi4-slice.py: each image's console is `<name>.console.txt`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## g245-mrt4knob

- record: `20261223-1433-g245-mrt4knob-43884838`
- image sha256: `438848382debe9c16f156728e4b96313f75886c5860c778b91ab144bc440d9a4`
- image build: V3D_BUILD=78491f364
- board_measured: reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2), the Raspberry Pi 4's SoC and GPU; not measured on the Raspberry Pi 4

```
board.sh reterminal g245-mrt4knob rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_case resets=0 record=absent back_after=310s measured_on=reTerminal(CM4)
```
