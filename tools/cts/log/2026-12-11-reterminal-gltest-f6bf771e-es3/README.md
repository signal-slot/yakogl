<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-11-reterminal-gltest-f6bf771e-es3: gl_test images gltest at f6bf771e, measured on the reTerminal (CM4)

commit: f6bf771e6fb4edad65ac2c768e3ffb68d0ba3009

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Records of `tools/board.sh reterminal run` (records/reterminal/, gitignored) made into a slice by tools/cts/pi4-slice.py: each image's console is `<name>.console.txt`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## gltest

- record: `20261211-2345-gltest-688cc057`
- image sha256: `688cc057d617ca8721dfef540da7866b444813ce0c8b938f06431d8c2086ad77`
- image build: V3D_BUILD=f6bf771e6
- board_measured: reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2), the Raspberry Pi 4's SoC and GPU; not measured on the Raspberry Pi 4

```
board.sh reterminal gltest rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=304s measured_on=reTerminal(CM4)
```

## Notes

- One image, one context, the ES 3.0 `gl_test` cases of the Pi 4 records
  `../2026-11-pi4-gltest/` and `../2026-11-pi4-gltest-87881c78/` together:
  `tools/cts/common-images.sh --cases 196,199,200,...,206,223,...,244
  reterminal tools/cts/common-tree.txt <dir> GT` (case 245 left out: without
  the `mrt4` knob it can only SKIP). The console was fed to `board.sh`
  through `BOARD_UART=file:` from the farm's `reterminal-console`.
- `verdict=failed` (rc 4) comes from case 228's FAIL; the board came back to
  Linux by itself after the PM watchdog reset.
- Cases 200 (`intrt`) and 201 (`usamp`) print a SKIP line and then a FAIL line:
  their dispatch in `driver/tools/pvrlab/gl_test.c` does not return the
  case's skip code (-3) as cases 202 and after do. The run's own summary counts them as
  skipped (`5 skipped`, `v3d_gl_test: case 200 SKIP`), but `cases.tsv` takes
  the last line, so it lists them as Fail. They are skips on this GPU (integer
  render targets and integer textures are the PowerVR's only).
