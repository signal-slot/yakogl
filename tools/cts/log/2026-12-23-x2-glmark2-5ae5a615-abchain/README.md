<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-23-x2-glmark2-5ae5a615-abchain

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

- commit: 5ae5a615 (5ae5a6158f0846d976cf07d6fda2ad5b9e6e2645), an origin/main commit; the board images were built from it.
- A one-boot A/B image (CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB): each scene ran with chain_open_kick (gc_debug_set_chain_open_kick) off, then on. cases.tsv has one row per scene and arm, `glmark2 <scene> chain_open_kick=off|on`; value = ms a frame (the glmark2-frame line, frame us / 1000); slice.txt has `variant=chainkickab`.
- console.txt is the console as given, whole (not split by position), after check-redaction.py found nothing in it.
- Written by `tools/cts/x2-glmark2-scenes.sh --ab-slice`; a development measurement, no score.
- **Screen buffers: 3** (`CONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS=3`; the console says `board: a copied window is shown through 3 1920x1080 screen buffer(s)`), as in `2026-12-23-x2-glmark2-ed0102cf-abw12a`.

## Session

- Plan #304 item x2-glmark2-ab-chain-kick. The measured cause is terrain's CPU waits on GPU kicks. The knob is `gc_debug_set_chain_open_kick` (gc-kick-continue.md C5: the mipmap chain stays in the open kick). gc_tiled_rt was left at its default (off) in both arms. The host pins it is compared with are in tests/gc_chain_open_kick.rs: terrain goes from 11 kicks to 1, refract from 3 to 2, and shadow stays at 2.
- Image: `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh> -DGLMARK2_SRC=<glmark2 checkout> -DCONFIG_GLMARK2_ARGS="-b terrain -b shadow -b refract" -DCONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB=y -DCONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS=3`. It was built from a clean checkout of 5ae5a615, the origin/main tip when the session began. The image sha256 is `db499729…`. The image carries `gc_wdog_arm: armed` (`grep -aF`, one hit) and `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`. NETBOOT_NO_WATCHDOG was not set.
- Run with `X2_STOP_APPS=1 tools/board.sh x2 run` (kexec-dev), without BOARD_UART. `X2_TOOLS` named loaders built with the Zephyr SDK's aarch64-zephyr-elf-gcc (static, freestanding, ENTRY(_start) at 0x400000). X2_KEEP_KEY was not set, so nothing was persisted on the board. No container was running.
- The image was jumped to twice, in two boots. In the first jump an outer `timeout` of the session's own cut board.sh off while it waited for ssh, so that jump printed no verdict line. Its console gave the same picture within a few tenths of a ms: terrain 113.471 against 110.615, shadow 17.464 against 17.450, refract 45.560 against 45.554 (off against on). The rows and the console here come from the second jump, which board.sh saw to its end.
- console.txt was read afterwards from the console bridge from offset 0, read only (no character was sent). It runs from the image's first line, through the reset and U-Boot, to the first Linux line. CR LF became LF, and the byte garbled by the reset is shown as U+FFFD. Later in the same capture the board reached `armadillo login:`.

## Console-green (docs/notes/gc-tiled-wire.md, "Console-green (X2, one-boot A/B images)")

Arm off **console-green**, arm on **console-green**. The run ended `verdict=not_back`, and that verdict stands as board.sh printed it.

- (a) One boot ran both arms of one image.
- (b) The record is whole. Each scene and arm has a `glmark2-frame` and a `glmark2-picture` line. Both arms end `score 28, ran 3, failed 0, unsupported 0`. The run has `GPU resets 0`, `draws refused 0`, `glmark2: PASS` and `yk-record: 594b120e fc3f001c 610c003f 00258320`.
- (c) The console shows the board back in Linux after `reset cause: watchdog`, at `armadillo login:` well inside the runner's limit. The `not_back` happened because the lease's ssh key lived only in the board's tmpfs and was gone after the reset. The board did not hang.
- (d) The verdict line below is quoted as board.sh printed it. Because ssh never came back, board.sh read no SNVS record (`record=absent`), and the record words above come from the console.

## What to know when reading the numbers

- **Terrain:** the knob moves the wait out of the GL calls and into the swap. Off, the frame splits as gl 96820 us (`back frame` 90549) and swap 16499. On, it is gl 6119 (`back frame` 24) and swap 104470. The whole frame barely moves (113.383 against 110.590 ms), and the GPU time `g` is about the same in both arms (106.468 against 106.128 ms). With the chain in the open kick the CPU no longer waits on the kicks inside the frame. It waits for the same GPU work at the swap instead, so terrain is held by GPU time, not by the kick waits themselves.
- Shadow and refract do not change beyond noise. Refract's gl time falls from 1408 to 769 us (`back frame` 648 to 7), and that time goes to the swap.
- **Pictures match.** Terrain's mean is 119 128 44 off and 119 129 45 on, with close probes. Shadow's is 34 34 34 against 33 33 33, with the same corner probes. Refract's is 25 20 33 against 24 20 32. The CRCs differ because each arm's last frame falls at a different point of the animation, as in the earlier A/B slices.

## Verdict lines (tools/board.sh, verbatim)

- `board.sh x2 gm-abchain rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=unread record=absent back_after=?s (kexec-dev: a development run, never a row)`
