<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-23-reterminal-gltest-0e958d2a: gl_test images GT at 0e958d2a, measured on the reTerminal (CM4)

commit: 0e958d2a8c345477560f54472be2256da21b9077

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Records of `tools/board.sh reterminal` (records/reterminal/, gitignored) made into a slice by tools/cts/pi4-slice.py: each image's console is `<name>.console.txt`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## GT

- record: `20261223-0153-GT-0164514d`
- image sha256: `0164514d3c777f18ebdb9f6d3b112344786ff674fa152b32ed2f6d4afdecf123`
- image build: V3D_BUILD=0e958d2a8
- board_measured: reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2), the Raspberry Pi 4's SoC and GPU; not measured on the Raspberry Pi 4

```
board.sh reterminal GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=305s measured_on=reTerminal(CM4)
```
