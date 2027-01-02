<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# Armadillo-X2 glmark2-es2 800x600 at ca15caad, after the last derived copy is deleted (kexec-dev)

Plan #583 item x2-glmark2-nocopies, issues #24 and #1204. **Measured on the
Armadillo-X2** (Atmark Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL),
which stands in for the Verdin iMX8M Plus (same SoC and GPU), off the farm.
Run 2027-01-02, 12:00 to 12:07 UTC (host clock).

## What ran

- Commit `ca15caad5cbdf17fbba63784d773dd0b5e761e77`, on origin/main.
  `src/vivante/wide_target.rs`, `tiled_rt.rs` and `ds_cache.rs` are absent in it.
- Image: `west build -p always -b armadillo_x2/mimx8ml8/a53
  driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<zephyr-modules.sh>
  -DYAKOGL_DIR=<tree> -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y
  -DGLMARK2_SRC=<glmark2 22c527c>`, `RUSTUP_TOOLCHAIN=nightly` (rustc
  1.101.0-nightly 5d8fec066), Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1. The
  sample's default list of 33 entries at 800x600.
- `zephyr.bin` 13681160 bytes, sha256
  `ea9ddbc6d159a5d111706987b054dedf582400ede0daaf23e5723500c4322ce0`.
- Run: `X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 X2_TOOLS=... BOARD_HOST=...
  BOARD_UART=... tools/board.sh x2 run <zephyr.bin> records/x2
  x2-glmark2-ca15caad-nocopies` (kexec-dev, a development run, never a row).
  No container was running. The image adopted the 1920x1080 HDMI scan-out
  Linux left.

## Verdict lines

```
board.sh x2 x2-glmark2-ca15caad-nocopies rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=0 record=594b120e,fc3f0033,6184003f back_after=388s unsupported=0 (kexec-dev: a development run, never a row)
glmark2: score 51: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
yakogl: draws refused 0
glmark2: PASS
```

## Against the earlier full lists

Compared: `2026-12-25-x2-glmark2-8316b958` (uboot-mmc, the newest earlier slice
with the full list) and `2026-12-23-x2-glmark2-0e958d2a-kexec` (kexec-dev, the
same boot route as this run). Many commits lie between either of them and this
one, so no difference here is attributed to one change.

- No scene is slower than in either by more than 0.5 % in milliseconds a frame.
- Terrain, shadow and refract, ms a frame (8316b958, 0e958d2a-kexec, this run):
  terrain 122.12, 118.574, 99.702; shadow 33.297, 33.31, 17.99; refract 48.305,
  46.121, 33.823.

## Pictures

No picture was looked at: x2-display was not part of the session. The only means
is the image's read of each scene's last frame. All 33 lines are there and none
is black. `common-tally.py --gm-pictures console.txt x2` against the imx8mp
column of `tools/cts/glmark2-pictures.txt`: 22 match, 11 mismatch:

- `[texture]` nearest, linear, mipmap
- `[desktop]` blur
- `[buffer]` all three
- `[jellyfish]`, `[terrain]`, `[refract]`
- `[function]` fragment-complexity=medium

The same command gives 8 mismatches on the console of 8316b958 and 10 on that of
0e958d2a-kexec. The sets differ from run to run. The scenes move and the line is
of the last frame drawn, which may explain it, but this run does not show that.
So these 11 pictures are **not shown to be right, and not shown to be wrong**.
`[shadow]` matches on probes and mean (its crc16 differs), `[terrain]` and
`[refract]` do not (centre probe; terrain `8f9a1f` against `595f12`, refract
`70437a` against `52334b`). The probe that misses in
`[buffer] ... interleave=false ... update-method=map` (centre `eaf5fb` against
`f9fcfe`) is in neither of the two earlier consoles' mismatches.

## Files

- `slice.txt`, `cases.tsv` (33 scenes and the score, written by `slices.py cases`).
- `console.txt`: the console board.sh captured, from Linux's last crash-route
  lines to U-Boot's `reset cause: watchdog`, without the runner's time column.
