<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-24-x2-glmark2-d540dd94-abchain

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

- commit: d540dd94 (d540dd9471b2d2d18ce2d14e7eb423b1b719a068), an origin/main commit; the board images were built from it.
- A one-boot A/B image (CONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB): each scene ran with chain_open_kick (gc_debug_set_chain_open_kick) off, then on. cases.tsv has one row per scene and arm, `glmark2 <scene> chain_open_kick=off|on`; value = ms a frame (the glmark2-frame line, frame us / 1000); slice.txt has `variant=chainkickab`.
- console.txt is the console as given, whole (not split by position), after check-redaction.py found nothing in it.
- Written by `tools/cts/x2-glmark2-scenes.sh --ab-slice`; a development measurement, no score.

- **Screen buffers: 3** (`CONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS=3`; the console says `board: a copied window is shown through 3 1920x1080 screen buffer(s)`), as in `2026-12-23-x2-glmark2-ed0102cf-abw12a`.

## Session

- Plan #304 item x2-glmark2-ab-chain-kick, measured again at the main tip d540dd94 (the run of the same item at f8b7f165 did not land). The knob is `gc_debug_set_chain_open_kick` (gc-kick-continue.md C5: the mipmap chain stays in the open kick). gc_tiled_rt was left at its default (off) in both arms. The host pins it is compared with are in tests/gc_chain_open_kick.rs.
- Image: `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh> -DGLMARK2_SRC=<glmark2 checkout> -DCONFIG_GLMARK2_ARGS="-b terrain -b shadow -b refract" -DCONFIG_GLMARK2_GC_CHAIN_OPEN_KICK_AB=y -DCONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS=3`, from a clean worktree of d540dd94 (the origin/main tip when the session began). The image sha256 is `9af4a6f1…`. The image carries `gc_wdog_arm: armed` (`grep -aF`, one hit) and `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`. NETBOOT_NO_WATCHDOG was not set.
- Run once with `X2_STOP_APPS=1 tools/board.sh x2 run` (kexec-dev), without BOARD_UART and without an outer timeout, after a `--dry-run`. `X2_TOOLS` named loaders built with the Zephyr SDK's aarch64-zephyr-elf-gcc (static, freestanding, ENTRY(_start) at 0x400000). X2_KEEP_KEY was not set, so nothing was persisted on the board. No container was running.
- console.txt was read from the console bridge, read only (no character was sent). It runs from the image's first line, through the reset and U-Boot, to the first Linux line. CR LF became LF, trailing blanks were dropped, and the byte garbled by the reset is shown as U+FFFD. Later in the same capture the board reached `armadillo login:`.

## Console-green (docs/notes/gc-tiled-wire.md, "Console-green (X2, one-boot A/B images)")

Arm off **console-green**, arm on **console-green**. The run ended `verdict=not_back`, and that verdict stands as board.sh printed it.

- (a) One boot ran both arms of one image.
- (b) The record is whole. Each scene and arm has a `glmark2-frame` and a `glmark2-picture` line. Both arms end `score 28, ran 3, failed 0, unsupported 0`. The run has `GPU resets 0`, `draws refused 0`, `glmark2: PASS` and `yk-record: 594b120e fc3f001c 610c003f 00258320`.
- (c) The console shows the board back in Linux after `reset cause: watchdog`, at `armadillo login:` well inside the runner's limit. The `not_back` happened because the lease's ssh key lived only in the board's tmpfs and was gone after the reset (ssh afterwards: the key is refused). The board did not hang.
- (d) The verdict line below is quoted as board.sh printed it. Because ssh never came back, board.sh read no SNVS record (`record=absent`), and the record words above come from the console.

## What to know when reading the numbers

- **Terrain:** the knob moves the wait out of the GL calls and into the swap. Off, the frame splits as gl 96509 us (`back frame` 90127) and swap 16662. On, it is gl 6226 (`back frame` 26) and swap 104059. The whole frame barely moves (113.236 against 110.286 ms), and the GPU time `g` is about the same in both arms (106.271 against 105.580 ms). With the chain in the open kick the CPU no longer waits on the kicks inside the frame; it waits for the same GPU work at the swap, so terrain is held by GPU time, not by the kick waits themselves.
- Shadow and refract do not change beyond noise. Refract's gl time falls from 1384 to 775 us (`back frame` 613 to 8), and that time goes to the swap.
- The numbers at d540dd94 agree with those at f8b7f165 (the run of the same image in pull request #32421, which did not land: terrain 113.379 and 110.692, shadow 17.460 and 17.446, refract 45.474 and 45.623 ms, off and on) within a few tenths of a ms in every scene and arm: the src/gl and src/vivante changes between the two commits do not move these scenes.
- **Pictures match.** Terrain's mean is 119 129 45 off and 120 130 45 on, with close probes. Shadow's is 34 34 34 in both, with the same probes. Refract's is 25 20 33 in both. The CRCs differ because each arm's last frame falls at a different point of the animation, as in the earlier A/B slices.

## Verdict lines (tools/board.sh, verbatim)

- `board.sh x2 gm-abchain rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=unread record=absent back_after=?s (kexec-dev: a development run, never a row)`
