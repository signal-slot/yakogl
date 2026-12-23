<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 glmark2-es2 at 0e958d2a (kexec-dev, HDMI adopted)

Plan #554 item x2-common-9, issue #1196. **Measured on the Armadillo-X2**
(Atmark Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL), which stands in
for the Verdin iMX8M Plus (same SoC and GPU), off the farm. Run 2026-12-23,
about 06:23 UTC.

The suffix `kexec` tells this slice apart from
`2026-12-23-x2-glmark2-0e958d2a` (plan #555, the same commit booted by
U-Boot from the eMMC, `x2 display: cold`). This run is the crash-route
kexec-dev jump from Linux, and the image adopted the scan-out Linux left:
`x2 display: adopt (LCDIF3 scanning a frame buffer), 1920x1080 32 bpp`.
Every scene was looked at through x2-display (the NanoKVM on HDMI) while
it ran; the verdicts are in the session's report for issue #1196, not here.

- Commit `0e958d2a8c345477560f54472be2256da21b9077`, the head of gate run
  51186703501 on main (green). Image built by `tools/cts/board-stage.sh x2
  common` from a clean worktree of exactly that commit:
  `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2`
  (the sample's default 33-entry list, 800x600), `zephyr.bin` sha256
  `79bfba30a830f209e72bd860156eada224f653f0a44c0f534a9efaae30fefb9a`,
  the image printed `sample: build tree=0e958d2a8`, Zephyr `af17c0c8aa2a`.
- Run: `BOARD_BOOT=kexec-dev X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1
  tools/board.sh x2 run <image> records/x2 x2-glmark2-0e958d2a`, the console
  captured by board.sh from the leased bridge. Before the jump HDMI-A-1 read
  `connected` with a 256-byte EDID and x2-display showed Linux's console.
- The picture lines were judged with `tools/cts/common-tally.py
  --gm-pictures console.txt x2` against the imx8mp column of
  `tools/cts/glmark2-pictures.txt` (not edited).

Runner verdict line:

    board.sh x2 x2-glmark2-0e958d2a rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=0 record=594b120e,fc3f002f,6184003f back_after=383s unsupported=0 (kexec-dev: a development run, never a row)
