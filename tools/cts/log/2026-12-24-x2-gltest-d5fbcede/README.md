<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 gl_test, booted by U-Boot from the eMMC (uboot-mmc), at d5fbcede

Plan #373 item x2-signoff4-short, issue #23138 (support gate, criterion 3, the
gl_test part). **Measured on the Armadillo-X2** (Atmark Techno AX2210, NXP
i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS 3.24, U-Boot 2020.04-at30),
which stands in for the Verdin iMX8M Plus (same SoC and GPU), off the farm.
**Boot form: `uboot-mmc`**: one U-Boot one-shot. Atmark's U-Boot loaded the
image from a file on the eMMC (`load mmc 2:5 0x60000000 ...`, 3303088 bytes in
74 ms) and started it with `go 0x60000000`. The next boot was Armadillo Base
OS again. No kexec-dev run. Run: 2026-12-24, about 02:03 UTC.

## What ran, against what

- Commit `d5fbcede` (`d5fbcede788ee8c6c0a5f73d5866da1abe9416c1`), origin/main's tip at the session's start. It
  contains `1c08f3451` (the varying-rows fix, x2-viv-rows-subset) and
  `ed5f4bcf7` (`CONFIG_FPU_SHARING=y` as the X2 default). The image was
  built from a clean worktree of exactly that commit.
- Image: gl_test with its default case list,
  `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/gl_test
  -- -DZEPHYR_MODULES=<that commit's zephyr-modules.sh> -DYAKOGL_DIR=<worktree>
  -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`, Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1.
  Its `.config` has `CONFIG_FPU_SHARING=y` and `CONFIG_SMP=y`.
  - `zephyr.bin` sha256
    `7b0983071927055675d025e4cca675c9c4e675855f8367b2b840b4d618c7046c`,
    3303088 bytes.
  - Watchdog marker `gc_wdog_arm: armed`: one hit.
  - `python3 -I tools/x2-image-preflight.py` on its `zephyr.elf` and
    `zephyr.bin` printed `PASS`: highest end 0x62161000 (under 0x70000000).
- Commands, all with `BOARD_BOOT=uboot-mmc X2_KEEP_KEY=1`: `tools/board.sh x2
  status` (hook absent), `install` (environment saved first, UNDO printed),
  `run <image> <logdir>`, the glmark2 run of
  `2026-12-24-x2-glmark2-d5fbcede`, `uninstall` (bootcmd restored),
  `status` (hook absent). The environment after `uninstall` matches the one
  saved before `install`. `X2_TOOLS` held `snvs_lpgpr` and a `kexec_zephyr`
  built with the Zephyr SDK's `aarch64-zephyr-elf` toolchain (the run does not
  jump with kexec; the runner only requires the files). No container was
  running.

## The runner's verdict line

```
board.sh x2 zephyr rc=4 verdict=bad_record boot=uboot-mmc row boot_verdict=cycled result=record:CASE resets=unread record=594b010e,ffff0107,ffff0031 back_after=47s uptime=19s
```

`boot=uboot-mmc`, `boot_verdict=cycled`: the board ran the image once and came
back to Linux 47 s after the run began, by the image's own SoC reset (U-Boot
printed `reset cause: watchdog`). `bad_record` (rc 4) is the runner's reading
of the CASE record's status field, not a failed case; the record is the same
`594b010e,ffff0107,ffff0031` as in `2026-12-21-x2-gltest-1dd0e707`.

## Result

```
gl_test: all: 0 of 49 cases failed (49 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 216
I: gc_gl_test: 49 of 49 cases passed; failures: first case -1, second case -1; 1 skipped, the first case 16
I: gc_gl_test: PASS
```

**All 49 cases pass.** Case 16 (`msaa`) passes with its 4x half skipped (no 4x
EGL config offered), as before. `cases.tsv` has 49 Pass. The image did not
bring up HDMI (`I: hdmi: on = -22 (stage 0, cold)`); gl_test does not need the
display.

## The console

The serial lease held the bridge's one connection, so `BOARD_UART` was not set
(`resets=unread`). The lease's buffer was read out with `serial_read`.
`console.txt` runs from the hook line `yakogl-netboot: once=...` to `I:
resetting the SoC`. Carriage returns and NULs were removed, the byte the reset
garbled was dropped, the countdown backspaces and the `yk-record:` progress
lines were left out, and the Linux boots before and after were left out.

## Files

- `slice.txt`.
- `cases.tsv`, written by `python3 -I tools/cts/slices.py cases`; `check` exits 0.
- `console.txt`.
- The runner's own record stays out of the tree. What it says is quoted above.
