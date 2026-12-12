<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-11-x2-glmark2-36e658e4-ab

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

- commit: 36e658e4 (36e658e4c7cd2d54bb6d6398d60c44f0e8211d9f), an origin/main commit; the board images were built from it.
- A one-boot A/B image (CONFIG_GLMARK2_GC_TILED_RT_AB): each scene ran with gc_tiled_rt off, then on. cases.tsv has one row per scene and arm, `glmark2 <scene> gc_tiled_rt=off|on`; value = ms a frame (the glmark2-frame line, frame us / 1000); slice.txt has `variant=tiledrtab`.
- console.txt is the console of the run, from the image's first line to U-Boot and the first Linux line after the reset (cut there by position; the Linux boot log is left out). console-back.txt is the same console's Linux login prompt after that boot. check-redaction.py found nothing in either.
- Written by `tools/cts/x2-glmark2-scenes.sh --ab-slice`; a development measurement, no score.

## Verdict lines (tools/board.sh, verbatim)

- `board.sh x2 gm-ab rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s (kexec-dev: a development run, never a row)`

## Console-green grade (docs/notes/gc-tiled-wire.md, "Console-green (X2, one-boot A/B images)")

Grade beside the verdict line above, not instead of it: arm off **console-green**, arm on **console-green**.
This is not `green`, because the run did not end `verdict=done`.

- (a) One boot ran both arms. It was one image (sha256 `1ab6fddd…` in the record) built with `CONFIG_GLMARK2_GC_TILED_RT_AB=y` and `CONFIG_GLMARK2_ARGS="-b terrain -b shadow -b refract"`.
- (b) The record is whole. console.txt has both knob lines (`glmark2: arm=off: gc_debug_set_tiled_rt(0) ...` and `glmark2: arm=on: gc_debug_set_tiled_rt(1) ...`). It has a `glmark2-frame` and a `glmark2-picture` line for every scene and arm, and `score 18, ran 3, failed 0, unsupported 0` for each arm. The watchdog marker `gc_wdog_arm: armed` is printed before the console starts, so it was checked in the image instead (`grep -aF`, one hit). `CONFIG_GC_BOARD_WDOG_SELF_ARM=y` is set, and `NETBOOT_NO_WATCHDOG` was not set.
- (c) The board came back in Linux. The console shows `board: resetting the SoC`, then U-Boot's `reset cause: watchdog`, then Linux booting to `armadillo login:` (console-back.txt), all well inside the runner's 1500 s. Ssh then answered `Permission denied (publickey,...)`. The lent machine's lease key had been in the board's tmpfs and did not survive the reset. That is why the run ended `not_back`: it was not a hang.
- (d) The verdict line above is quoted as board.sh printed it.

## What to know when reading the numbers

- Linux had left the display cold before the jump (console: `x2 display: cold (LCDIF3 not scanning), 1920x1200`). On every swap the image tried a cold HDMI bring-up, and every attempt failed (`E: hdmi: failed in stage 2: -116`, then `eglSwapBuffers: the display refused the window's buffer: -116`). So every `swap` figure includes one failed HDMI bring-up a frame, and the run showed no picture on HDMI. Both arms paid the same cost, so the off/on comparison holds. Do not compare the absolute ms with a run whose display was scanning.
- Pictures (`glmark2-picture`): neither arm is black. The means agree within one count per channel (terrain 119 129 45 in both arms, shadow 33 against 34, refract 25 20 32 against 24 20 32). The crc16 values differ, as they do between any two runs of a time-animated scene (driver/docs/glmark2.md, "The picture value").
