<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK dEQP-GLES2 whole tree, booted standalone from the eMMC, at 6a32cc26

Plan #598 item deqp-session2 (ROADMAP stage 5, issue #7): all 29 entries
(selectors 0-28) of `tools/cts/imx8mp-full-tree.txt`, **measured on the NXP
i.MX 8M Nano EVK** (8MNANOD4-EVK, i.MX 8M Nano, Vivante GC7000UL rev 0x6203,
NXP's demo Linux and U-Boot lf_v2026.04 on the eMMC). Each entry is one boot of
one image, started standalone from the eMMC's FAT partition (mmc 2:1) by
`/boot.scr` in the counted table form (docs/standalone-boot.md, NXP i.MX 8M
Nano EVK): boot k gets selector k through SNVS LPGPR1..2. No image was sent
over the console per boot, and nothing was typed between the boots.

One session on 2026-12-27: the 29-boot console ran 14:16:20 to 14:41:12 UTC
(host clock), from `reboot` at NXP's root shell to NXP's login after the last
entry.

## What ran, against what

- Commit: `6a32cc26` (`6a32cc2656a2487604bd798bbacc9ed678d281f8`), the tip
  of `origin/main` when the session started. Every entry's console says
  `sample: build tree=6a32cc265 table=6c5b8a70`.
- One table image for all 29 entries, built by `tools/cts/board-stage.sh
  imx8mn deqp` (`IMX8MP_BOARD=imx8mn tools/cts/imx8mp-deqp-build.sh
  deqp-6a32cc26 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt`,
  Zephyr board `imx8m_nano_evk/mimx8mn6/a53`), over a stage 1 of VK-GL-CTS
  built that day (`tools/cts/deps-env.sh --build --board imx8mp DEQP_STAGE1`).
  - `zephyr.bin` sha256
    `68aa1de809154c46b79bb919bb4e4c07e7951fa2b56fdbaac69fca4d9f4dde40`,
    11262888 bytes; build stamp `YAKOGL_SAMPLE_TABLE=6c5b8a70
    YAKOGL_SAMPLE_TREE=6a32cc265`, Zephyr `af17c0c8aa2a`.
  - `tools/imx8mn-image-preflight.py` on `zephyr.elf` and `zephyr.bin`:
    `PASS` (lowest paddr 0x60000000, highest end 0x6c116000 under
    0x70000000, the marker `gc_wdog_arm: armed` in the .bin).
- Kconfig: `CONFIG_YAKOGL_VIVANTE_IMX8MN=y`, `CONFIG_DEQP_REPORT_ES2=y`,
  `CONFIG_YAKOGL_REPORT_ES2=y`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`,
  `CONFIG_GC_BOARD_WDOG_SECONDS=600`, `CONFIG_FPU_SHARING=y`,
  `CONFIG_SMP=y`; `CONFIG_YAKOGL_MSAA_FBO` is not set.

## The commands

Environment names in effect: `BOARD_UART` (the leased raw console bridge of
serial-imx8m-nano), `TREE_IMAGE`, `PATH` with U-Boot v2023.10's
`tools/mkimage` (it compiles `tools/board/imx8mn-boot.cmd`). The defaults of
`RUN_BOUND` (dEQP 720 s), `RESET_GRACE`, `RETURN_BOUND`, `IMX8MN_WAIT` and
`IMX8MN_BOOT_S` were used.

    tools/cts/board-stage.sh imx8mn deqp
    TREE_IMAGE=<zephyr.bin> tools/board.sh imx8mn tree tools/cts/imx8mp-full-tree.txt records/imx8mn/<outdir>

The verb staged the image once (sent as 4525957 gzip bytes through NXP's
root shell to `/yakogl/zephyr.bin`, `/yakogl/left` = 29/29), armed
`/boot.scr`, captured one console of the 29 boots, disarmed (`imx8mn-files:
disarm done`: `/boot.scr`, `/yakogl/left`, `/yakogl/zephyr.bin` and
`/yakogl` removed), split the console into `eNN.console.txt`
(`tools/cts/imx8mn-console-split.py`) and ran the agreed-set gate. Nothing
outside `/yakogl` and `/boot.scr` was written; no `saveenv`, no `fw_setenv`.
The two NUL bytes the SoC's reset left before each entry's final newline were removed from every `eNN.console.txt` after the split, so the files are text.

## The verdict lines

    board.sh imx8mn: tree: 29 entries of tools/cts/imx8mp-full-tree.txt, image sha256 68aa1de809154c46 footprint 202465280, build 6a32cc265
    board.sh imx8mn: tree: the console is done (rc 0): disarming
    imx8mn-files: disarm done
    == stage 1 (tools/cts/es2-tree-gate.py; NotSupported against tools/cts/es2-accepted.txt)
    record: 29 rows (console form)
    Fail 0
    NoResult 0
    crashes 0
    NotSupported 34
    NotSupported names: all in es2-accepted.txt
    stage1: PASS
    TREE-EXIT

The capture's `meta.txt`: `session_rc=0`, `entries_reset=29`,
`disarmed=yes`. After entry 28 the console shows `yakogl: no boots left,
removing boot.scr, booting Linux` and then `imx8mnevk login: `.

Every entry ends with `complete=1` and `0 failed`. Not Pass: 34
NotSupported (clip_control 8, multisample 16,
multisampled_render_to_texture 1, negative_api.texture 9; all in
`tools/cts/es2-accepted.txt`) and 19 QualityWarning (14 in e14,
texture.mipmap.cube.generate.*, "Low-quality method used"; 5 in e27,
rasterization.interpolation line cases, "Interpolation was calculated using
projected coordinateds"); `cases.tsv` names each.

## Resets and span

Every boot ended with the image's own reset (`sample done (0): resetting
the SoC`, then U-Boot SPL): 29 entry resets, no watchdog reset and no
power cycle. Seconds from each entry's `yakogl: go` to the next U-Boot SPL:
e00 6, e01 8, e02 63, e03 57, e04 51, e05 60, e06 41, e07 92, e08 79,
e09 96, e10 6, e11 11, e12 13, e13 6, e14 13, e15 23, e16 20, e17 44,
e18 10, e19 48, e20 103, e21 42, e22 12, e23 16, e24 52, e25 32, e26 80,
e27 26, e28 183.

## Earlier attempts on the same day (not in this slice)

- A whole-tree run at the same commit and the same image bytes (09:51 to
  10:48 UTC) lost about 93 cases of entry 8's console text in the host
  capture (a splice inside `binary_operator.add`, with no time gap; dEQP's
  own totals on the board said 1318 of 1318 passed). A re-run of the
  9-row prefix of the table lost a larger stretch (the end of entry 7, the
  boot of entry 8 and its first cases), so the runner read it as a fall
  through before entry 8. Both disarmed. Those records were lost with the
  machine of that turn; this slice is a new whole run.
- One more whole run (staged 13:21 to 13:46 UTC) did not start its capture: the console
  bridge answered `busy` 0.4 s after the arm step's own connection closed
  (`console_failed busy`, rc 4); the verb disarmed and nothing had booted.
