<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-11-reterminal-gltest-1258e7c7: gl_test images gltest at 1258e7c7, measured on the reTerminal (CM4)

commit: 1258e7c79a2c984d5d6b36e7ef3e590e9401a43c

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Records of `tools/board.sh reterminal run` (records/reterminal/, gitignored) made into a slice by tools/cts/pi4-slice.py: each image's console is `<name>.console.txt`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## gltest

- record: `20261211-1453-gltest-e61815ff`
- image sha256: `e61815ffe9b82bf5d500f1107eb5067e1fac683e2ba596c22e198e708360f5c4`
- image build: V3D_BUILD=1258e7c79
- board_measured: reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2), the Raspberry Pi 4's SoC and GPU; not measured on the Raspberry Pi 4

```
board.sh reterminal gltest rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=299s measured_on=reTerminal(CM4)
```
