<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-21-x2-glmark2-722a5b08-ab-ts

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

- commit: 722a5b08 (722a5b0827da509932d2b0326d1e61f0107d4be1), an origin/main commit; the board images were built from it.
- A one-boot A/B image (CONFIG_GLMARK2_GC_TILED_RT_AB): each scene ran with gc_tiled_rt off, then on. cases.tsv has one row per scene and arm, `glmark2 <scene> gc_tiled_rt=off|on`; value = ms a frame (the glmark2-frame line, frame us / 1000); slice.txt has `variant=tiledrtab`.
- console.txt is the console as given, whole (not split by position), after check-redaction.py found nothing in it.
- Written by `tools/cts/x2-glmark2-scenes.sh --ab-slice`; a development measurement, no score.

## Session

- Plan #304 item x2-glmark2-ab-ts: the gain of tile status, W7 (colour TS, e2143bc42) and W8 (fast clear, PE TS update, TS-sourced copy back, 1dd0e707b). Both are ancestors of 722a5b08 and are behind gc_tiled_rt, so the on arm has them and the off arm does not.
- Image: `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh> -DGLMARK2_SRC=<glmark2 checkout> -DCONFIG_GLMARK2_ARGS="-b terrain -b shadow -b refract" -DCONFIG_GLMARK2_GC_TILED_RT_AB=y`, from a clean checkout of 722a5b08, image sha256 `c763835a…`. It carries `gc_wdog_arm: armed` (`grep -aF`, one hit) and `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`. NETBOOT_NO_WATCHDOG was not set.
- Run with `X2_KEEP_KEY=1 tools/board.sh x2 run` (kexec-dev), one jump. The persisted authorized_keys was put back after the return, as board.sh reports. No container was running.
- console.txt was read from the console bridge, read only (no character was sent). It runs from the image's first line, through the reset and U-Boot, to the first Linux line. CR LF became LF, and the byte garbled by the reset is shown as U+FFFD.
- The slice was written with `--suffix abts`, because the script accepts only one word. The directory and its name lines were then renamed to `-ab-ts`, the name the item asks for.

## Console-green (docs/notes/gc-tiled-wire.md, "Console-green (X2, one-boot A/B images)")

Arm off **console-green**, arm on **console-green**, and the run ended `verdict=done`.

- (a) One boot ran both arms of one image.
- (b) The record is whole. Each scene and arm has a `glmark2-frame` and a `glmark2-picture` line. Both arms end `score 19, ran 3, failed 0, unsupported 0`. The run has `GPU resets 0`, `draws refused 0`, `glmark2: PASS` and `yk-record: 594b120e fc3f0013 610c003f`, the same words as the verdict line.
- (c) The board came back in Linux after `reset cause: watchdog`. board.sh had ssh back after 318 s.
- (d) The verdict line above is quoted as board.sh printed it.

## What to know when reading the numbers

- Linux had left the LCDIF scanning at 1920x1080, so the image adopted it (`x2 display: adopt`). Every swap was shown (`shown yes`), and `swap` is the wait for the 60 Hz display in both arms.
- Pictures: no scene is black in either arm, and the per-channel means of the two arms agree within one count.

## Verdict lines (tools/board.sh, verbatim)

- `board.sh x2 gm-ab-ts rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=unread record=594b120e,fc3f0013,610c003f back_after=318s unsupported=0 (kexec-dev: a development run, never a row)`
