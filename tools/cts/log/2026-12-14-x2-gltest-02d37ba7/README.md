<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 gl_test, booted by U-Boot from the eMMC (uboot-mmc), at 02d37ba7

Plan #373 item x2-signoff-gltest, issue #23138 (support gate, criterion 3,
the gl_test part), **measured on the Armadillo-X2** (Atmark Techno AX2210,
NXP i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS 3.24, U-Boot
2020.04-at30), which stands in for the Verdin iMX8M Plus (same SoC and GPU),
off the farm. **Boot form: `uboot-mmc`**: one U-Boot one-shot, Atmark's U-Boot
loading the image from a file on the eMMC and starting it with `go
0x60000000`, the next boot Armadillo Base OS again. No kexec-dev run is in
this slice. Run: 2026-12-14, about 21:30 UTC.

## What ran, against what

- Commit `02d37ba7` (`02d37ba7ae21055072534117c9e2a5e0a520c7da`), the commit
  of the `x2-gles2` slices (`2026-12-14-x2-gles2-02d37ba7-a`), built in a
  worktree of exactly that commit.
- Image: gl_test with its default case list (the common set's GT row),
  `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/gl_test
  -- -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`. `zephyr.bin` sha256
  `114afa84c942f5ccee3bc732321f72ca36a73c1f49f0672dce1328d9b27d1a74`, 2992616
  bytes. `python3 -I tools/x2-image-preflight.py` on its `zephyr.elf`: `PASS`
  (lowest paddr 0x60000000, window end under 0x70000000, marker
  `gc_wdog_arm: armed` in a PT_LOAD segment).
- Commands (`BOARD_BOOT=uboot-mmc X2_KEEP_KEY=1`): `tools/board.sh x2 status`
  (hook absent), `install` (environment saved first, UNDO printed),
  `run <image> <logdir>`, `uninstall` (bootcmd restored), `status` (hook
  absent). `X2_TOOLS` held `kexec_zephyr` and `snvs_lpgpr` built with the
  Zephyr SDK's `aarch64-zephyr-elf` toolchain (the run does not jump with
  kexec; the runner only requires the files).

## The runner's verdict line

```
board.sh x2 zephyr rc=4 verdict=bad_record boot=uboot-mmc row boot_verdict=cycled result=record:CASE resets=unread record=594b010e,00020107,0011002f back_after=47s uptime=19s
```

`boot=uboot-mmc`, `boot_verdict=cycled`: the board ran the image once and
came back to Linux 47 s after the run began, by the image's own SoC reset.
`bad_record` (rc 4) is the runner reading the record as a failed run: the
tally says `CASE (1) seq 14: ... passed 47 of - run; skipped 1, first
failing case 2, second case 17`.

## Result

The console's end line: `gl_test: all: 2 of 49 cases failed (47 passed; 0
timed out; first failure case 2 at index 1; second failure case 17; 1
skipped, ...)`. **Two cases fail: `gl_test: case 2 texture: FAIL` and
`gl_test: case 17 ctx2: FAIL`; case 16 (`msaa`) is skipped** (its 4x half: no
4x EGL config offered). The other 47 pass. `cases.tsv` has 47 Pass and 2 Fail.
The same two cases and the same record `594b010e,...,0011002f` were the
kexec-dev result at 07d901c6 (`2026-12-09-imx8mp-gltest-07d901c6`), so the X2
gl_test result is the same in both boot forms. This slice is a result, not a
pass of the gate's criterion: gl_test does not run clean.

## The console

The serial lease held the bridge's one connection, so `BOARD_UART` was not
set (`resets=unread`). The lease's buffer was read out with `serial_read`:
`console.txt` runs from the hook line `yakogl-netboot: once=...` to `I:
resetting the SoC`; carriage returns and NULs removed, the `yk-record:`
progress lines left out, the Linux boot after the reset left out; run through
`tools/cts/console-redact.py` (0 rewritten).

## Files

- `slice.txt`, `cases.tsv` (`tools/cts/slices.py cases`; `check` exits 0),
  `console.txt`.
