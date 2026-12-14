<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 dEQP-GLES2 tree entries 1-15, booted by U-Boot from the eMMC (uboot-mmc), at 02d37ba7

Plan #373 item x2-signoff-tree, issue #23138 (support gate, criterion c3):
the first half (`-a`) of the sign-off tree, entries 1-15 (selectors 0-14)
of `tools/cts/imx8mp-full-tree.txt`, **measured on the Armadillo-X2**
(Atmark Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS
3.24, U-Boot 2020.04-at30). The X2 stands in for the Verdin iMX8M Plus (same
SoC and GPU), which is off the farm. **Boot form: `uboot-mmc`**: every entry
is one U-Boot one-shot, Atmark's U-Boot loading the image from a file on the
eMMC (`load mmc 2:5 0x60000000 /tmp/yakogl/once-<token>.bin`, `go
0x60000000`), the next boot Armadillo Base OS again. No kexec-dev run is in
this slice. Entries 16-29 are the `-b` slice (item x2-signoff-tree2), from
the same commit.

One session, 2026-12-14, 22:21 to 22:47 JST on the board's clock (13:21:08
to 13:47:51 UTC on the host: the tree's first entry to its last return).

## What ran, against what

- Commit: `02d37ba7` (`02d37ba7ae21055072534117c9e2a5e0a520c7da`), the tip of
  `origin/main` when the session began; the checkout was clean, no commit on
  top. It has `a7afdca48` (the depth_component24 fix) among its ancestors.
- One table image for all 29 entries: `IMX8MP_BOARD=x2
  tools/cts/imx8mp-deqp-build.sh deqp-02d37ba7 'dEQP-GLES2.info.*' --table
  tools/cts/imx8mp-full-tree.txt` (the build line `tools/cts/board-stage.sh
  x2 deqp` prints; `armadillo_x2/mimx8ml8/a53`), over a stage 1 of
  VK-GL-CTS 93bca01 built the same day by `tools/cts/imx8mp-deqp-stage1.sh`.
  sha256 `cf90f78644b296a763fd0a1efd623fb0aa98d8a232c9dd7f13c2650168ef3ab7`,
  10944104 bytes; build stamp `YAKOGL_SAMPLE_TREE=02d37ba7a
  YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`.
- `python3 -I tools/x2-image-preflight.py` on its `zephyr.elf`: `PASS`
  (lowest paddr 0x60000000, highest end 0x6df06000 under the 0x70000000
  limit, the marker `gc_wdog_arm: armed` in a PT_LOAD segment).
- Kconfig in the image: `CONFIG_DEQP_REPORT_ES2=y`, `CONFIG_YAKOGL_REPORT_ES2=y`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_GC_BOARD_WDOG_SECONDS=600`,
  `CONFIG_YAKOGL_MSAA_FBO` not set. No switch besides the table.

## The commands

From a lent task machine: the board by ssh, the console through the farm's
serial lease. Host environment names in effect: `BOARD_HOST`, `BOARD_BOOT`
(`uboot-mmc`), `X2_KEEP_KEY` (1), `X2_TOOLS`, `NETBOOT_BACKUP_DIR`,
`TREE_ROWS` (0-14), `TREE_IMAGE`. `NAMES` left at its default (name pages
read for an entry with non-Pass cases).

```sh
tools/board.sh x2 status
tools/board.sh x2 install       # env saved first, UNDO printed, one fw_setenv
tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt records/x2/20261214-1321-deqp-gles2-02d37ba7-a
tools/board.sh x2 uninstall     # UNDO printed; bootcmd restored
tools/board.sh x2 status        # install: absent
tools/board.sh x2 tally records/x2/20261214-1321-deqp-gles2-02d37ba7-a
```

The hook was absent when the session began and was installed by the runner;
after `uninstall`, `fw_printenv` equals the runner's backup taken before
`install` (every variable line; only libubootenv's `Environment OK, copy N`
header differs). Nothing staged was left on the board (`/var/tmp/yakogl`
gone).

`X2_TOOLS`: `kexec_zephyr` and `snvs_lpgpr` built with the Zephyr SDK's
`aarch64-zephyr-elf-gcc -O2 -static -nostdlib -nostartfiles -ffreestanding
-fno-stack-protector` and a linker script placing the text at 0x400000 (the
task machine has no aarch64 Linux gcc or lld).

## Verdict lines

Verbatim as `tools/board.sh` printed them during the tree (`tally`, run with
`BOARD_BOOT=uboot-mmc`, recomputes the same lines):

```
board.sh x2 e00 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_CASES resets=unread record=594b0909,00015555,00000000 back_after=45s uptime=22s
board.sh x2 e01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_CASES resets=unread record=594b0913,55555555,00000015 back_after=44s uptime=20s
board.sh x2 e02 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0890,000005e8,00000000 back_after=96s uptime=19s
board.sh x2 e03 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0884,000003e2,00000000 back_after=89s uptime=18s
board.sh x2 e04 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08e8,00000494,00000000 back_after=85s uptime=19s
board.sh x2 e05 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0858,0000044c,00000000 back_after=96s uptime=23s
board.sh x2 e06 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08a2,00000271,00000000 back_after=72s uptime=18s
board.sh x2 e07 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0898,0000076c,00000000 back_after=126s uptime=18s
board.sh x2 e08 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b080c,00000526,00000000 back_after=110s uptime=18s
board.sh x2 e09 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b087e,0000065f,00000000 back_after=123s uptime=17s
board.sh x2 e10 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0810,00000028,00000000 back_after=45s uptime=20s
board.sh x2 e11 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08d0,00000088,00000000 back_after=44s uptime=16s
board.sh x2 e12 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08a0,00000070,00000000 back_after=48s uptime=18s
board.sh x2 e13 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0808,00000024,00000000 back_after=38s uptime=15s
board.sh x2 e14 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08a0,00000062,000e0000 back_after=48s uptime=19s
board.sh x2 e14-p0 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a0e,72fd0234,06028a0f back_after=48s uptime=19s
board.sh x2 e14-p1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a0e,3247f0f0,9f6fbcb7 back_after=48s uptime=18s
board.sh x2 e14-p2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a0e,e44d514b,f0dc92fe back_after=44s uptime=15s
board.sh x2 e14-p3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a0e,545de690,ffffffff back_after=48s uptime=19s
```

Every entry `verdict=done boot=uboot-mmc row boot_verdict=cycled`. The four
`e14-p0..p3` boots are the name pages of entry 15 (selector 0x8000 | page
<< 8 | 14), run by the tree because that entry had non-Pass cases.

On the console, every boot of the session shows the hook, e.g. entry 1:

```
yakogl-netboot: once=e00-cf90f78644b296a7-1797254468
Saving Environment to MMC... Writing to redundant MMC(2)... OK
yakogl-netboot: cleared
10944104 bytes read in 316 ms (33 MiB/s)
yakogl-netboot: go 0x60000000
```

## Result

From the LPGPR records (`results.tsv`, `tools/board.sh x2 tally`): entries
1-15, **Fail 0**, NotSupported 0, no case without a result. Entry 15
(`dEQP-GLES2.functional.texture.mipmap.*`) has 14 QualityWarning, the
`texture.mipmap.cube.generate.*` cases named in `cases.tsv`, each `Low-quality
method used`, the same 14 the kexec-dev tree of 2026-12-09 has
(`2026-12-09-x2-gles2-6b7e19ee`); every other case of entries 1-15 passed.
The record has them as "other" (not Pass, not Fail); their status is read
from `e14.console.txt`.

`tools/board.sh x2 tally` ends `stage1: FAIL` for this record: it reads the
whole 29-entry tree, and entries 16-29 are not in this half; it also counts
the 14 "other" of a row without a console as crashes. Neither is a failure
of entries 1-15.

## The console, and what was done to it by hand

The serial lease held the bridge's one connection, so `BOARD_UART` was not
set and the runner captured no console (`resets=unread` in every verdict
line: the X2's records carry no reset field). The lease's buffer (1 MiB)
still held entry 15 after the tree; its bytes from the hook line
`yakogl-netboot: once=e14-...` to `I: sample done (0): resetting the SoC`
were read out with the lease's `serial_read` into `e14.console.txt`: CR
removed, the `yk-record:` progress lines (two a case) left out, one stray
byte after the last line dropped; nothing else changed. It ends `deqp:
summary: 112 cases begun, 112 with a result, 0 without` and `Failed: 0/112`.
The consoles of entries 1-14 had left the buffer and are not in this slice;
their records are all-Pass counts.

## Resets and span

GPU recoveries: unread (no console for entries 1-14; entry 15's console has
none). Board reboots: each entry is two boots by design (`reboot` into the
one-shot, the image's own SoC reset back into Linux); the board came back
within the runner's bound every time (`back_after` 38-126 s). No other reboot.

## Files

- `slice.txt`, `cases.tsv` (`listed=notpass`: the 14 QualityWarning; an
  absent case of entries 1-15 passed).
- `results.tsv`: the runner's count table (rows 15-28 `-`: not run here).
- `e14.console.txt`: entry 15's console, as above.
