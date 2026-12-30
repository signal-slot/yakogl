<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-29-reterminal-gltest-f521b3ae-mrt4flip: gl_test images g245-mrt4flip at f521b3ae, measured on the reTerminal (CM4)

commit: f521b3ae963c37312a16561a3e1b209ea62800c8

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Records of `tools/board.sh reterminal` (records/reterminal/, gitignored) made into a slice by tools/cts/pi4-slice.py: each image's console is `<name>.console.txt`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## g245-mrt4flip

- record: `20261229-1457-g245-mrt4flip-43057ea2`
- image sha256: `43057ea2f2f8d33fe4ca0991644c428aed626f998fd7d938c789b663da425f17`
- image build: V3D_BUILD=f521b3ae9
- board_measured: reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2), the Raspberry Pi 4's SoC and GPU; not measured on the Raspberry Pi 4

```
board.sh reterminal g245-mrt4flip rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_case resets=0 record=absent back_after=302s measured_on=reTerminal(CM4)
```
