<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-14-x2-glmark2-0eaeba2e

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
Plan #366 item x2-after-slice: the "after" reading of glmark2 terrain, shadow and refract, against the before slice `2026-12-13-x2-glmark2-72972ba4`.

- commit: 0eaeba2e (0eaeba2e258ce813e9481173678f4dbdb5157216), the origin/main tip when the session ran. Its `src/vivante/depth_sample.rs` has `DEPTH_TPU_DEFAULT = DEPTH_TPU_D24X8_FLUSH`: mode 4, the depth view plus a texture-cache flush, is the default, and that change is what this reading measures. The image was built from a worktree of that commit.
- How the image was built: `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<that commit's tools/cts/zephyr-modules.sh> -DGLMARK2_SRC=<glmark2 checkout> -DCONFIG_GLMARK2_ARGS="-b terrain -b shadow -b refract"`. One image, one boot, the three scenes in that order. image sha256 `193d29c0…` (the record's meta.txt). No knob was set, so this is a single-arm run.
- The image carries `gc_wdog_arm: armed` (`grep -aF`, one hit) and has `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`. NETBOOT_NO_WATCHDOG was not set. The dry run (`tools/board.sh --dry-run x2 run`) passed before the jump.
- Run with `X2_KEEP_KEY=1 tools/board.sh x2 run` (kexec-dev) from the same commit. No container was running (readiness `containers=0`). The lease's ssh key was persisted for the reset, and the persisted authorized_keys was put back byte for byte after the return (meta.txt: `key_restore=persisted copy back after the return`).
- cases.tsv has one row per scene, `glmark2 <scene>`, with arm=none in the detail. The value is ms a frame: the scene's `glmark2-frame` line, frame us / 1000. This is the same measure as the before slice.
- console.txt is the console of the run (target:x2-console, read only: no character was sent). It runs from the image's first line through U-Boot to the first Linux line after the reset. The Linux crash-route panic before the image and the Linux boot log after it are left out. It is one read of the console bridge from offset 0. CR LF became LF, and the byte the reset garbled is shown as U+FFFD. check-redaction.py found nothing in it.
- Written by hand in the `--ab-slice` format. `tools/cts/x2-glmark2-scenes.sh --ab-slice` read only the refract row of this console. Terrain's `FPS:` line is split from its `[terrain]` tag by the window and HDMI bring-up lines. Shadow's is split by `I: vivante: dtpu mode 4: ...`. The script also takes the FrameTime, not the `glmark2-frame` frame. This is a development measurement, not a score.

## Verdict line (tools/board.sh, verbatim)

- `board.sh x2 gm-0eaeba2e rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=unread record=594b120e,fc3f0013,610c003f back_after=81s unsupported=0 (kexec-dev: a development run, never a row)`

## Console-green (docs/notes/gc-tiled-wire.md, "Console-green (X2, one-boot A/B images)"), for one arm

The arm is **console-green**, and the run is also `verdict=done`.

- (a) One boot ran one image with `-b terrain -b shadow -b refract`. There was no knob, so there is one arm.
- (b) The record is whole. console.txt has a `glmark2-frame` and a `glmark2-picture` line for each of the three scenes, `3 scenes ran, 0 failed, 0 unsupported`, `GPU resets 0`, `draws refused 0` and `glmark2: PASS`. The record words agree with the verdict line (`yk-record: 594b120e fc3f0013 610c003f`).
- (c) The board came back in Linux: `board: resetting the SoC`, U-Boot's `reset cause: watchdog`, then Linux. board.sh had ssh back after 81 s.
- (d) The verdict line above is quoted as board.sh printed it.

## What to know when reading the numbers

- The display state differs from the before slice. Here Linux had HDMI disconnected and the LCDIF not scanning (`x2 display: cold`). The image brought HDMI up cold at the first swap (`I: hdmi: up, 60.121 Hz`), and every swap after that was shown (`shown yes`). In the before slice every swap was refused (`E: the LCDIF is not scanning`, -19). So `swap` here is the wait for a real 60 Hz display and is not comparable with the before slice. `gl` and the `glmark2-steps` figures are comparable.
- Shadow and refract: the `textures` step that held nearly the whole frame before (the CPU depth resolve) is now 15 to 16 us a frame. The console prints `dtpu mode 4: a 1600x1200 depth texture sampled from its depth surface`, so the texture unit samples the D24S8 surface itself. The frame is now almost all `swap`, the display's pace.
- Terrain: the frame is still the `gc frame` step, the wait for the GPU's kicks. Mode 4 does not touch terrain.
- Pictures (`glmark2-picture`): no scene is black.
