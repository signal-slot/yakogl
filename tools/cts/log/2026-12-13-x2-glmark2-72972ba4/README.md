<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-13-x2-glmark2-72972ba4

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
Plan #304 item x2-before-72972ba4: the "before" reading of glmark2 terrain, shadow and refract.

- commit: 72972ba4 (72972ba4f2b361cb49fac627c2555493ca12ac45), the before commit, an ancestor of origin/main. The image was built from a worktree of it.
- How the image was built: `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<that commit's tools/cts/zephyr-modules.sh> -DGLMARK2_SRC=<glmark2 checkout> -DCONFIG_GLMARK2_ARGS="-b terrain -b shadow -b refract"`. One image, one boot, the three scenes in that order. image sha256 `29bdfb53…` (the record's meta.txt). The knob gc_tiled_rt does not exist at this commit, so this is a single-arm run.
- The image carries `gc_wdog_arm: armed` (`grep -aF`, one hit) and has `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`. NETBOOT_NO_WATCHDOG was not set.
- Run with `X2_KEEP_KEY=1 tools/board.sh x2 run` (kexec-dev) from main 249bd25de. The lease's ssh key was persisted for the reset and the persisted authorized_keys was put back byte for byte after the return (meta.txt: `key_restore=persisted copy back after the return`).
- cases.tsv has one row per scene, `glmark2 <scene>`, with arm=none in the detail. The value is ms a frame: the scene's `glmark2-frame` line, frame us / 1000, the same measure as the A/B slice `2026-12-11-x2-glmark2-36e658e4-ab`.
- console.txt is the console of the run (target:x2-console, read only: no character was sent). It runs from the image's first line through U-Boot to the first Linux line after the reset, and the Linux boot log is left out. It was put together from the console bridge's reads, and its length and line boundaries were checked against the bridge's byte offsets. CR LF became LF, and the byte the reset garbled is shown as U+FFFD. check-redaction.py found nothing in it.
- Written by hand in the `--ab-slice` format. `tools/cts/x2-glmark2-scenes.sh --ab-slice` does not read this console: the `E: the LCDIF is not scanning` lines split each scene's `FPS:` line from its `[scene]` tag. This is a development measurement, not a score.

## Verdict line (tools/board.sh, verbatim)

- `board.sh x2 gm-72972ba4 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=absent record=594b120e,fc3f0001,610c003f back_after=82s unsupported=0 (kexec-dev: a development run, never a row)`

## Console-green (docs/notes/gc-tiled-wire.md, "Console-green (X2, one-boot A/B images)"), for one arm

The arm is **console-green**, and the run is also `verdict=done`.

- (a) One boot ran one image with `-b terrain -b shadow -b refract`. There was no knob, so there is one arm.
- (b) The record is whole. console.txt has a `glmark2-frame` and a `glmark2-picture` line for each of the three scenes, `3 scenes ran, 0 failed, 0 unsupported`, `GPU resets 0`, `draws refused 0` and `glmark2: PASS`. The record words agree with the verdict line (`yk-record: 594b120e fc3f0001 610c003f`).
- (c) The board came back in Linux: `board: resetting the SoC`, U-Boot's `reset cause: watchdog`, then Linux. board.sh had ssh back after 82 s.
- (d) The verdict line above is quoted as board.sh printed it.

## What to know when reading the numbers

- Linux had left the LCDIF not scanning. The image adopts the running display and never brings up a chain, so every swap printed `E: the LCDIF is not scanning: nothing to adopt` and the display refused the window's buffer (-19). The `swap` figure of each frame is that refusal, and there was no picture on HDMI. The A/B slice `2026-12-11-x2-glmark2-36e658e4-ab` ran under a different display state: there every swap tried a cold HDMI bring-up that failed (-116). Compare its `gl` figures with these, not only the frame.
- The `glmark2-steps` lines say where each frame went at this commit. For shadow and refract it is the `textures` step, and for terrain it is the `gc frame` step.
- Pictures (`glmark2-picture`): no scene is black.
