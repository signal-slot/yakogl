<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: the gl_test cases that clear, with the resolve engine told the real layout

Plan #629 item clear-display-run, issues #7 and #1281. Measured on the
STM32MP257F-DK, GPU core 800 MHz. It checks that `416ccb401` (`rs_clear_of` in
`src/vivante/backend.rs`: owned targets are cleared as tiled colour and
super-tiled depth) still clears every pixel. The glmark2 half of the session
is `2027-01-02-mp2-glmark2-f75fe425-clear-display`.

**No case fails.** In both boots 24 cases pass and 7 are skipped, and no draw is
refused. Case 260 `midclear` reads back every pixel: 0 of 4096 wrong.

The skipped cases are all multisample: 16 `msaa` (its single-sample half ran),
207, 208, 223, 275, 276 and 279. This build offers no 4x EGL config and no 4x
FBO, so clears of multisampled targets are not checked here.

## What ran

- Commit: origin/main `f75fe425e`
  (`f75fe425e281c1a1e4aaffdbb65e4c964cb237ca`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, no hal_stm32 among the modules.
- Image: `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35
  driver/samples/zephyr/gl_test -- -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh>
  -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON
  '-DCONFIG_GL_TEST_MP2_CASES="3,6,13,16,44,53,54,58,59,66,67,102,103,107,162,165,167,169,172,173,177,179,207,208,215,223,260,275,276,277,279"'
  -DCONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`; `zephyr.bin` sha256
  `43753cb452b02151ade97bed50991bf67486e6af8c2c3579aaf5b12cd456d900`.
- Run, one session of two boots from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 2 --image-line 'mp2:
  board: run over: PSCI SYSTEM_RESET at [0-9]+ ms' <build>/zephyr/zephyr.bin`
  (`BOARD_HOST` from the lease, `MP2_SUDO` empty).

```
boot 1: boots left 1, image yes, end yes, linux no
boot 2: boots left 0, image yes, end yes, linux no
boot 3: boots left -, image no, end no, linux yes
verdict: ok (3 cycle(s))
VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
mp2s-session: PASS
```

The image's own last word is `gl_test: PASS` in both boots. Afterwards the
board was in OpenSTLinux, its U-Boot environment and `/boot` as before. The
date is the host's (UTC).

## Consoles

`console-boot1.txt`, `console-boot2.txt`; `cases.tsv` has each case and boot.
