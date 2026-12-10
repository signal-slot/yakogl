<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2: the first boot of gl_test from Atmark's U-Boot, by hand and through the runner

commit: 39f9c7ba2f720e8058d5478648835670a7ba6f44

Plan #424 item x2-uboot-first-boot, issue #23138. **Measured on the
Armadillo-X2** (Atmark Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL,
Armadillo Base OS 3.24, U-Boot 2020.04-at30). One session, 2026-12-11 00:44
to 00:53 JST on the board's clock (2026-12-10 15:44 to 15:53 UTC on the host;
the runner's run directories carry the host's UTC stamp).

This is the first U-Boot boot of the X2, not a sign-off: one gl_test case,
the picture not looked at (the image has no display driver, below).

## What ran, against what

- The image: `driver/samples/zephyr/gl_test` for `armadillo_x2/mimx8ml8/a53`
  built from `origin/main` 39f9c7ba (39f9c7ba2f720e8058d5478648835670a7ba6f44)
  with `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh gltest-uboot-39f9c7ba 0
  -DCONFIG_YAKOGL_DRV_DISPLAY_IMX8MP=n`: the build line of
  `tools/cts/board-stage.sh x2 common` for gl_test, with the adopt display
  off (U-Boot leaves LCDIF3 unreadable, `display/console.txt`).
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y` (the marker `gc_wdog_arm: armed` is in the
  image), `CONFIG_GC_GL_TEST_SWEEP_FIRST=0`. sha256
  `6d0ae24398071574ee640b18760eb5df62d816e88c7c186872879909ccef88a7`,
  2935280 bytes, `GC_BUILD_STAMP=2026-12-10T15:44:22Z`, Zephyr af17c0c8aa2a.
- The selector: `SEL` 0, case 0 (triangle) alone, written into LPGPR2 as
  0x53450000 before each boot (LPGPR0 written back as read).
- The runner: `tools/board.sh` of this change on 39f9c7ba (its `build
  39f9c7ba2-dirty`): main's runner with the three fixes this session's board
  showed it needs (the commit that adds this slice has them).
- The console: UART2 through the farm's lease of the serial bridge, which is
  its one client. `BOARD_UART` was therefore not set, the runner captured no
  console (its INDEX.txt says so), and the console files here are the lease's
  replies written out by hand: line ends as LF, the kernel's boot log left
  out, what else was changed said in each file's third line.

## The steps, in order

Host environment names in effect: `BOARD_HOST`, `BOARD_BOOT`, `X2_KEEP_KEY`,
`X2_TOOLS`, `NETBOOT_BACKUP_DIR`, `SEL`.

1. `fw_printenv` saved before anything (`env-before.txt`).
2. By hand, the lease's ssh key persisted for the two hand reboots as
   `driver/docs/x2-ssh-key.md` describes (the persisted `authorized_keys`
   kept, its UNDO line printed, `persist_file`), and put back byte for byte
   (sha256 checked) after step 4.
3. **The hand boot** (`hand/console.txt`). The image staged from Linux as
   `/var/tmp/yakogl/hand-gltest-39f9c7ba.bin` (sha256 read back after
   `drop_caches`), LPGPR1..3 cleared, `reboot`, the autoboot stopped with a
   space after `Loading Environment`. At the prompt: `version`, `printenv
   upgrade_available bootcount bootlimit`, `ls mmc 2:5 /`, `ls mmc 2:5
   /tmp/yakogl`, two GPC reads, `load mmc 2:5 0x60000000
   /tmp/yakogl/hand-gltest-39f9c7ba.bin`, `dcache off; icache off; go
   0x60000000`. Nothing was saved at the prompt.
   - `2935280 bytes read in 66 ms`: the file's size.
   - The image ran: `gl_test: case 0 triangle: PASS`, `I: gc_gl_test: PASS`,
     `I: resetting the SoC`.
   - U-Boot then printed `reset cause: watchdog` and booted Armadillo Base
     OS with no key sent; ssh answered from a new boot.
   - After it (`hand/after.txt`, `hand/env-after.txt`): `fw_printenv` byte
     for byte the dump of step 1 (`cmp`), LPGPR0 `0xdead0002` as before,
     LPGPR1..3 `594b010e 0000ff01 00000005`.
4. **The display reads** (`display/console.txt`), a second stop at the
   prompt, read-only, LCDIF3 last: GPC `PU_PGC_SW_PUP_REQ`, `PU_PWRHSK` and
   the A53 mapping, the HDMI CCM roots and gate, the HDMI TX block control
   (answers, 0), then `md.l 0x32fc6000 1` (LCDIF3): a synchronous abort
   (`esr 0x96000210`), `Resetting CPU ...`, and the board booted Armadillo
   Base OS by itself. `fw_printenv` was again the dump of step 1.
5. **Through the runner** (`runner/`), each command's whole output in the
   `.out` files:
   - `tools/board.sh x2 status`, then `install`
     (`01-status-install.out`): the env saved first
     (`runner/env-before-install.txt`), the UNDO line, one `fw_setenv`;
     `runner/env-installed.txt` is the env after it.
   - `tools/board.sh x2 probe <logdir>` (`02-probe.out`,
     `probe.console.txt`, `logs/20261210-1550-probe-probe/`).
   - `tools/board.sh x2 run <image> <logdir> gltest` (`03-run.out`,
     `run.console.txt`, `logs/20261210-1551-gltest-6d0ae243/`).
   - `tools/board.sh x2 nodefault`, `disarm`, `uninstall`, `status`
     (`04-nodefault-uninstall.out`).
6. `fw_printenv` after everything (`env-after.txt`) and the board's state
   (`after.txt`).

## Verdict lines

Verbatim as `tools/board.sh` printed them:

```
board.sh x2 probe rc=0 verdict=probe_ok boot=uboot-mmc row boot_verdict=probe_ok result=none resets=absent record=00000000,00000000,00000000 back_after=31s uptime=19s
board.sh x2 gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:CASE resets=absent record=594b010e,0000ff01,00000005 back_after=37s uptime=19s
```

`install`, `nodefault`, `disarm` and `uninstall` each ended `rc=0`; the last
`status` prints `install: absent`. The hand boot has no runner verdict: its
result is the console (`gl_test: case 0 triangle: PASS`, `reset cause:
watchdog`) and the record `594b010e 0000ff01 00000005` in LPGPR1..3.

The hook on the console, the probe and then the run:

```
yakogl-netboot: once=probe-none-1796917836
Saving Environment to MMC... Writing to redundant MMC(2)... OK
yakogl-netboot: cleared
yakogl-netboot: mmc load failed, booting Linux
```

```
yakogl-netboot: once=gltest-6d0ae24398071574-1796917890
Saving Environment to MMC... Writing to redundant MMC(2)... OK
yakogl-netboot: cleared
2935280 bytes read in 66 ms (42.4 MiB/s)
yakogl-netboot: go 0x60000000
```

## The environment before and after

`env-before.txt` and `env-after.txt` are `fw_printenv` before step 2 and
after step 5, redacted here (`ethaddr`, `serial#`). On the unredacted dumps:
every line from the second on is equal (`diff` of the two without their first
line is empty); the first line, libubootenv's own `Environment OK, copy N`,
went from copy 0 to copy 1 (the redundant environment's active copy after the
session's writes). No `yako_*` variable, no `bootcount`, `upgrade_available=0`
and `bootcmd` as before. sha256 of the unredacted dumps:
`976ab86c2fbc3feefd4366ef122abdcd58ab87191f844cd7cc6f08f953e868f7` before (and
after steps 3 and 4), `b58536328801cacaa85edcb9601bd413d116b154929a91421caba25bd595685a`
after. The runner's own backups are `runner/env-before-install.txt` and each
run directory's `env-before.txt`; the sha256 lines in the run directories'
INDEX.txt are those of the unredacted files.

## Resets and what was left

Every boot of the session was asked for: a `reboot` for each of the two
hand sessions, the image's own reset, U-Boot's reset after the LCDIF3 abort,
and for the runner one `reboot` per cycle plus the image's reset in the run.
The board came back each time, within the runner's bound where the runner
waited.
Left on the board: nothing (`after.txt`: no staged file, the persisted
`authorized_keys` with its sha256 of before, LPGPR0 `0xdead0002`).

## Files

- `slice.txt`: the slice's keys (`result=none`: a boot record, no per-case
  table).
- `hand/`, `display/`, `runner/`: as the steps above name them. A file
  without the three `#` lines has its licence in `<file>.license`.
