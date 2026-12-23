<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-23-reterminal-glmark2-0e958d2a: glmark2-es2 images GM at 0e958d2a, measured on the reTerminal (CM4)

commit: 0e958d2a8c345477560f54472be2256da21b9077

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Records of `tools/board.sh reterminal` (records/reterminal/, gitignored) made into a slice by tools/cts/pi4-slice.py: each image's console is `<name>.console.txt`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## GM

- record: `20261223-0143-GM-3c320b74`
- image sha256: `3c320b74008a8554b6c9abf2b7da7347722b88438b7d63598f39269a6af4779b`
- image build: YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=0e958d2a8
- board_measured: reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2), the Raspberry Pi 4's SoC and GPU; not measured on the Raspberry Pi 4

```
board.sh reterminal GM rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00b1,6184003f,00258320 back_after=580s measured_on=reTerminal(CM4) unsupported=0
```
