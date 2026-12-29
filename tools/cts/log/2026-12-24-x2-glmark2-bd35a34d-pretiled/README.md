<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 glmark2 terrain before the tiled-storage change, at bd35a34d

Plan #583 item x2-baseline-terrain, issue #24. **Measured on the Armadillo-X2**
(Atmark Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS
3.24, U-Boot 2020.04-at30), which stands in for the Verdin iMX8M Plus (same SoC
and GPU), off the farm. This is the before-measurement for the
x2-glmark2-terrain after-run: terrain re-tiles its two vertex maps every frame
through the derived tiled twin (docs/notes/gc-terrain-tiled-copy.md).
**Boot form: `uboot-mmc`** (one U-Boot one-shot from a file on the eMMC; the
hook was installed for the session and uninstalled after it, `status`: absent).
Run: 2026-12-24, 10:37 UTC.

## What ran

- Commit `bd35a34d` (`bd35a34db473dba07f4e2b5f7454e469d9a9d7cb`), origin/main's
  tip at the session's start, built from a clean worktree of exactly that commit
  (`build tree=bd35a34db`). Main's newest gate.yml runs were cancelled
  (scheduled), the newest finished one succeeded (0e958d2a, 2026-12-22): main
  was not red.
- Image: the glmark2 sample, `CONFIG_GLMARK2_ARGS="-b terrain"`, 800x600,
  `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2
  -- -DZEPHYR_MODULES=<zephyr-modules.sh> -DYAKOGL_DIR=<worktree>
  -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y -DGLMARK2_SRC=<glmark2 22c527c>`, Zephyr
  `af17c0c8aa2a`, `CONFIG_FPU_SHARING=y`, `CONFIG_SMP=y`. `zephyr.bin` sha256
  `324eff942ea1eb8d12cb9eca891b8cabac4097c477fa9d59a26a3b2f10f1e58f`, 13491944
  bytes. Watchdog marker `gc_wdog_arm: armed` present;
  `tools/x2-image-preflight.py` printed `PASS`.
- Four boots of the same image with `BOARD_BOOT=uboot-mmc X2_KEEP_KEY=1`: no
  selector (the GLMARK2 record), then SEL=0x1000, 0x1004 and 0x1001 (the PERF
  pages).

## The runner's verdict lines

```
board.sh x2 zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:GLMARK2 resets=unread record=594b120e,fc3f0008,6104003f back_after=70s unsupported=0 uptime=22s
board.sh x2 zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:PERF resets=unread record=594b0c00,ffff0054,7208ffff back_after=71s uptime=23s
board.sh x2 zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:PERF resets=unread record=594b0c04,000001f4,00000000 back_after=71s uptime=23s
board.sh x2 zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:PERF resets=unread record=594b0c01,02d5ffff,ffff1fef back_after=63s uptime=15s
```

Decoded: `GLMARK2 (18) seq 14: score 8 status 1 scenes ran 1 failed 0
unsupported 0`. PERF page 0: 84 frames, frame and gl time saturated at 65535 us,
swap 29192 us. Page 4: 500 GPU mipmap chains per 100 frames, 0 CPU-filter
mipmaps, 0 CPU waits outside the swap, 0 KiB a frame of CPU passes over the
carve-out. Page 1: 725 waits per 100 frames, 8175 gc_render_wait sleeps per 100
frames (the other values saturated).

## What this slice does not have

No serial console was leased to this session (target:x2-console), so the runner
ran with `resets=unread` and there is no `console.txt`, no per-scene
`glmark2-picture` line and no picture; the display was not looked at.
cases.tsv is therefore not read from a console: the ms a frame of the terrain
row is 10000 ms / 84 frames from PERF page 0 (the scene's 10 s window is an
assumption; the 33-scene slice of d5fbcede, 2026-12-24, measured 120.085 ms for
the same scene with the same table). The score 8 is the record's. The
frame-to-frame time (page 0 v5) is not stored on the X2.

## Files

- `slice.txt`, `cases.tsv`, this README. The runner's own records stay under
  `records/x2/` (gitignored).
