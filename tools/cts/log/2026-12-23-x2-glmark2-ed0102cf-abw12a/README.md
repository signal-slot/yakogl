<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-23-x2-glmark2-ed0102cf-abw12a

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

- commit: ed0102cf (ed0102cfd38288bfbaa958d3e97c643a9c9219a3), an origin/main commit; the board images were built from it.
- A one-boot A/B image (CONFIG_GLMARK2_GC_TILED_RT_AB): each scene ran with gc_tiled_rt off, then on. cases.tsv has one row per scene and arm, `glmark2 <scene> gc_tiled_rt=off|on`; value = ms a frame (the glmark2-frame line, frame us / 1000); slice.txt has `variant=tiledrtab`.
- console.txt is the console as given, whole (not split by position), after check-redaction.py found nothing in it.
- Written by `tools/cts/x2-glmark2-scenes.sh --ab-slice`; a development measurement, no score.
- **Screen buffers: 3** (`CONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS=3`; the console says `board: a copied window is shown through 3 1920x1080 screen buffer(s)`). The earlier A/B slices ran at the default of 1, where every show waited for the display latch; with 3 a show returns once the copy is done, so the frame times here are not comparable with those slices.

## Session

- Plan #304 item x2-glmark2-ab-w12a: the gain of W9 (depth tile status and fast depth clear, f855dcbed) and W12a (`ds_cache::shadow_depth_tiled_ok`, the shadow arm, d36d0eadb) beside W7 and W8. All are ancestors of ed0102cf (the origin/main tip when the session began) and sit behind gc_tiled_rt, so the on arm has them and the off arm does not.
- Image: `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh> -DGLMARK2_SRC=<glmark2 checkout> -DCONFIG_GLMARK2_ARGS="-b terrain -b shadow -b refract" -DCONFIG_GLMARK2_GC_TILED_RT_AB=y -DCONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS=3`, built from a clean checkout of ed0102cf, image sha256 `099d3dca…`. The image carries `gc_wdog_arm: armed` (`grep -aF`, one hit) and `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`. NETBOOT_NO_WATCHDOG was not set. `-b clear` was not added, so the rows are only the three scenes.
- Run with `X2_STOP_APPS=1 tools/board.sh x2 run` (kexec-dev), one jump, with `X2_TOOLS` naming loaders built with the Zephyr SDK's aarch64-zephyr-elf-gcc. X2_KEEP_KEY was not set, so nothing was persisted on the board. No container was running.
- console.txt was read afterwards from the console bridge from offset 0, read only (no character was sent). It runs from the image's first line, through the reset and U-Boot, to the first Linux line. CR LF became LF, and the byte garbled by the reset is shown as U+FFFD. Later in the same capture the board reached `armadillo login:`.

## Console-green (docs/notes/gc-tiled-wire.md, "Console-green (X2, one-boot A/B images)")

Arm off **console-green**, arm on **console-green**. The run ended `verdict=not_back`, and that verdict stands as board.sh printed it.

- (a) One boot ran both arms of one image.
- (b) The record is whole. Each scene and arm has a `glmark2-frame` and a `glmark2-picture` line. Arm off ends `score 28, ran 3, failed 0, unsupported 0` and arm on ends `score 31, ran 3, failed 0, unsupported 0`. The run has `GPU resets 0`, `draws refused 0`, `glmark2: PASS` and `yk-record: 594b120e fc3f001f 610c003f 00258320`.
- (c) The console shows the board back in Linux after `reset cause: watchdog`, at `armadillo login:` well inside the runner's limit. The `not_back` happened because the lease's ssh key lived only in the board's tmpfs and was gone after the reset. A re-lease did not install it again. The board did not hang.
- (d) The verdict line below is quoted as board.sh printed it. Because ssh never came back, board.sh read no SNVS record (`record=absent`), and the record words above come from the console.

## What to know when reading the numbers

- Linux had left the LCDIF at 1920x1080, so the image adopted it (`x2 display: adopt`). Every swap was shown (`shown yes`).
- Mode 4, the depth texture sampled in place: arm off logs `dtpu mode 4: a 1600x1200 depth texture sampled from its depth surface`. Arm on logs `... sampled from its super-tiled depth surface`. Shadow's knob-on picture has the same probes (c a0a0a0, tl/tr 000000, bl/br 4c4c4c) and the same per-channel mean (34 34 34) as knob off, so the texture unit read the super-tiled depth that the PE wrote, in place.
- Refract: knob on and knob off agree within one count in the per-channel mean (25 20 33 against 24 20 33). The centre probes are close (52334b against 52314f), and neither picture is black. The CRCs differ, as they did in the earlier A/B slice: each arm's last frame falls at a different point of the animation.
- **Terrain: the knob-on picture does not match.** Knob off has mean 119 129 45, the same as both arms of `2026-12-21-x2-glmark2-722a5b08-ab-ts`. Knob on has mean 174 176 139, with every probe brighter and bluer. At 722a5b08 (W7+W8), terrain's two arms agreed within one count, so the change came with a commit between 722a5b08 and ed0102cf. The candidates are W9, W12a and super-order-depth. Terrain's knob-on frame time is therefore the time of a wrong picture.

## Verdict lines (tools/board.sh, verbatim)

- `board.sh x2 gm-abw12a rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=unread record=absent back_after=?s (kexec-dev: a development run, never a row)`
