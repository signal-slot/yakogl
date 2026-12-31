<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# V3D 7.1 TFU probe on the Raspberry Pi 5: raster to tiled copies

Two runs of `tools/probes/rpi_5/rpi5_tfu` through `tools/board.sh pi5 run`
(tryboot), one image built from the commit in `slice.txt` with the command in
the probe's README, image sha256
69cb6bfc7b297d146a7d250378d94aba9260d096ae9dd50e4d90a56fc964c44c.
`run1.console.txt` and `run2.console.txt` hold each boot from BL31 to the
probe's last line (the firmware's boot log before it is left out);
`run1.meta.txt` and `run2.meta.txt` are the runner's facts. The console's
time stamps are when the runner read a line from the console file; the
probe's own times come from the CPU's counter.

## Runner's verdict lines

    board.sh pi5 tfu1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_tfu_pass resets=0 record=absent back_after=200s
    board.sh pi5 tfu2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_tfu_pass resets=0 record=absent back_after=198s

## What the probe's README draws from the verdict lines (both runs alike)

- Level 0 copy: every one of A1 to A7 passes as R32F and as RGBA8, so the
  driver can copy level 0 as R32F, whatever the texel's format. None of the
  shapes tried has to stay on the CPU.
- B1 passes at both sizes: level 0 and the mips can come from one job.
- Not covered, as the probe says: the UBLINEAR layouts, texels that are not
  4 bytes, sizes above 800x600. Also not run: a UIF source in place.
