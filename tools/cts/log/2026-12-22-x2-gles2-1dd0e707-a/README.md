<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 dEQP-GLES2 tree entries 1-15, booted by U-Boot from the eMMC (uboot-mmc), at 1dd0e707

Plan #373 item x2-signoff3-tree-a, issue #23138 (support gate, criterion 2):
the first half (`-a`) of the sign-off tree. It covers entries 1-15 (selectors
0-14) of `tools/cts/imx8mp-full-tree.txt`, **measured on the Armadillo-X2**
(Atmark Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS
3.24, U-Boot 2020.04-at30). The X2 stands in for the Verdin iMX8M Plus (same
SoC and GPU), which is off the farm.

**Boot form: `uboot-mmc`.** Every entry is one U-Boot one-shot: Atmark's U-Boot
loads the image from a file on the eMMC (`load mmc 2:5 0x60000000
/tmp/yakogl/once-<token>.bin`) and starts it with `go 0x60000000`. The next
boot is Armadillo Base OS again. This slice has no kexec-dev run. Entries 16-29
are the `-b` slice (item x2-signoff3-tree-b), from the same commit.

One session on 2026-12-22, 03:41:33 to 04:11:26 UTC (host clock): from the
start of the tree's first entry to the return of its last boot.

## What ran, against what

- Commit: `1dd0e707` (`1dd0e707b535da434beaaaa82f7e66d9388dd565`). It is the
  commit of `2026-12-21-x2-gltest-1dd0e707` and `2026-12-21-x2-glmark2-1dd0e707`
  (item x2-signoff3-short), and it has `CONFIG_FPU_SHARING=y` as the X2
  default. The run used a clean checkout of exactly that commit, with no commit
  on top.
- One table image for all 29 entries, built by `tools/cts/board-stage.sh x2
  deqp`. That stage runs `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh
  deqp-1dd0e707 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt`
  for `armadillo_x2/mimx8ml8/a53`. The image was built over a stage 1 of
  VK-GL-CTS 93bca01 made the same day (`tools/cts/deps-env.sh --build --board
  imx8mp DEQP_WORK`).
  - `zephyr.bin` sha256
    `559a3f790e6c59d6ec6d369fabf6cff0d07e0e99552a73a706d3a655c3ffe76c`,
    11143352 bytes.
  - Build stamp `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=1dd0e707b`,
    Zephyr `af17c0c8aa2a`.
- `python3 -I tools/x2-image-preflight.py` on its `zephyr.elf` and
  `zephyr.bin` printed `PASS`:
  - lowest paddr 0x60000000;
  - highest end 0x6c0e5000, under the 0x70000000 limit;
  - the marker `gc_wdog_arm: armed` is in the .bin (one hit).
- Kconfig in the image: `CONFIG_DEQP_REPORT_ES2=y`, `CONFIG_YAKOGL_REPORT_ES2=y`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_GC_BOARD_WDOG_SECONDS=600`,
  `CONFIG_FPU_SHARING=y`, `CONFIG_SMP=y`; `CONFIG_YAKOGL_MSAA_FBO` is not set.
  No switch besides the table.

## The commands

The run was made from a lent task machine. The board was reached by ssh and
the console through the farm's serial lease. Host environment names in effect:

- `BOARD_HOST`, `BOARD_BOOT` (`uboot-mmc`), `X2_KEEP_KEY` (1);
- `X2_TOOLS`, `NETBOOT_BACKUP_DIR`;
- `TREE_ROWS` (0-14), `TREE_IMAGE`.

`NAMES` was left at its default, so name pages were read for every entry with
non-Pass cases. No container was running.

```sh
tools/board.sh x2 status        # install: absent
tools/board.sh x2 install       # env saved first (47 lines), UNDO printed
tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt records/x2/20261222-0342-deqp-gles2-1dd0e707-a
tools/board.sh x2 uninstall     # UNDO printed; bootcmd restored
tools/board.sh x2 status        # install: absent
tools/board.sh x2 tally records/x2/20261222-0342-deqp-gles2-1dd0e707-a
```

After `uninstall`, `fw_printenv` equals the runner's backup taken before
`install` in every variable line. Only libubootenv's `Environment OK, copy N`
header differs. Nothing staged was left on the board: `/var/tmp/yakogl` and
`/var/log/yakogl-authorized_keys.persisted` are both gone. LPGPR0 read
`dead0002` before and after.

`X2_TOOLS` held `kexec_zephyr` and `snvs_lpgpr`, built with the Zephyr SDK's
`aarch64-zephyr-elf-gcc -O2 -static -nostdlib -nostartfiles -ffreestanding
-fno-stack-protector` and a linker script placing the text at 0x400000. The
task machine has no aarch64 Linux gcc.

An earlier attempt of this item on the same day (02:50-03:18 UTC, the same
image) was cut off after entry 10, when the task machine's temporary directory
was lost with its records. Afterwards the runner's own UNDO line put the
persisted `authorized_keys` back, `uninstall` removed the hook, and the board
was clean before this session's `install`. Nothing from that attempt is in
this slice. The verdict records it printed for entries 1-8 and the name page
of entry 8 were the same as above, including the one Fail.

## Verdict lines

These are verbatim as `tools/board.sh` printed them during the tree. `tally`,
run with `BOARD_BOOT=uboot-mmc`, recomputes the same lines.

```
board.sh x2 e00 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_CASES resets=unread record=594b0909,00015555,00000000 back_after=36s uptime=15s
board.sh x2 e01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_CASES resets=unread record=594b0913,55555555,00000015 back_after=45s uptime=19s
board.sh x2 e02 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0890,000005e8,00000000 back_after=97s uptime=18s
board.sh x2 e03 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0884,000003e2,00000000 back_after=97s uptime=24s
board.sh x2 e04 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08e8,00000494,00000000 back_after=85s uptime=19s
board.sh x2 e05 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0858,0000044c,00000000 back_after=96s uptime=21s
board.sh x2 e06 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08a2,00000271,00000000 back_after=76s uptime=19s
board.sh x2 e07 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0898,0001076b,00000000 back_after=127s uptime=20s
board.sh x2 e07-p0 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a01,ffff7407,ffffffff back_after=123s uptime=15s
board.sh x2 e08 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b080c,00000526,00000000 back_after=113s uptime=19s
board.sh x2 e09 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b087e,0000065f,00000000 back_after=125s uptime=14s
board.sh x2 e10 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0810,00000028,00000000 back_after=45s uptime=21s
board.sh x2 e11 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08d0,00000088,00000000 back_after=45s uptime=16s
board.sh x2 e12 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08a0,00000070,00000000 back_after=50s uptime=20s
board.sh x2 e13 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0808,00000024,00000000 back_after=44s uptime=16s
board.sh x2 e14 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08a0,00000062,000e0000 back_after=48s uptime=19s
board.sh x2 e14-p0 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a0e,72fd0234,06028a0f back_after=44s uptime=15s
board.sh x2 e14-p1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a0e,3247f0f0,9f6fbcb7 back_after=44s uptime=15s
board.sh x2 e14-p2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a0e,e44d514b,f0dc92fe back_after=44s uptime=15s
board.sh x2 e14-p3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a0e,545de690,ffffffff back_after=48s uptime=18s
```

Every entry ended `verdict=done boot=uboot-mmc row boot_verdict=cycled`.
`e07-p0` is the name page of entry 8 and `e14-p0..p3` are the name pages of
entry 15 (selector 0x8000 | page << 8 | entry). The tree runs a name page for
each entry that had non-Pass cases.

## Result

The counts come from the LPGPR records (`results.tsv`, `tools/board.sh x2
tally`).

| Entries 1-15 | Count |
| --- | --- |
| Begun | 10716 |
| Pass | 10701 |
| **Fail** | **1** |
| NotSupported | 0 |
| QualityWarning | 14 |
| No result | 0 |

- **The Fail** is in entry 8 (`dEQP-GLES2.functional.shaders.random.*`):
  `dEQP-GLES2.functional.shaders.random.exponential.fragment.66`.
  - The case failed with `Fail (Failed to compile shader)`. The program did not
    link, and the console line is: `glLinkProgram(2): online shaderc: fragment
    varying 'q' is in lane 1 of its input row, but the vertex shader writes it
    in lane 0 of register 2 (the varying rows of the two stages differ)`.
  - The same entry passed all 1900 cases at 02d37ba7
    (`2026-12-14-x2-gles2-02d37ba7-a`), so this is new since then.
  - It is a compiler result, not a board one. The vertex shader writes five
    float varyings (d, i, k, l, q), and the fragment shader reads only d and q.
    With the vertex shader's varying packing (issue #30241) the two stages pack
    different rows.
  - `e07.console.txt` is that entry's console.
- **The QualityWarnings** are in entry 15 (`dEQP-GLES2.functional.texture.mipmap.*`):
  the `texture.mipmap.cube.generate.*` cases named in `cases.tsv`, each `Low-quality
  method used`. They are the same 14 as in `2026-12-14-x2-gles2-02d37ba7-a`.
  The record has them as "other" (not Pass, not Fail), and their status is read
  from `e14.console.txt`.
- Every other case of entries 1-15 passed.

`tools/board.sh x2 tally` ends `stage1: FAIL` for this record, for three
reasons:

- It reads the whole 29-entry tree, and entries 16-29 are not in this half.
- It counts the 14 "other" of a row without a console as crashes.
- It counts the one Fail above.

Only the Fail is a failure of entries 1-15.

## The console

The serial lease held the bridge's one connection, so `BOARD_UART` was not set
and the runner captured no console. That is why every verdict line has
`resets=unread`: the X2's records carry no reset field. The lease's buffer
(1 MiB) was read out with the lease's `serial_read` right after entries 8 and
15. `e07.console.txt` and `e14.console.txt` run from the hook line
`yakogl-netboot: once=...` to `I: sample done (...): resetting the SoC`.
Changes made to them:

- CR and NUL removed;
- the `yk-record:` progress lines (two per case) left out;
- the byte the reset garbled after the last line dropped;
- then `tools/cts/console-redact.py`, which rewrote the dEQP version token.

Nothing else was changed. The consoles of the other entries had left the
buffer and are not in this slice; their records are all-Pass counts.

## Resets and span

- GPU recoveries: none on the two consoles kept; the other entries are
  unread.
- Board reboots: each entry is two boots by design (`reboot` into the
  one-shot, then the image's own SoC reset back into Linux). The board came
  back within the runner's bound every time (`back_after` 36-127 s). There was
  no other reboot.

## Files

- `slice.txt`.
- `cases.tsv`: `listed=notpass`, so it lists the 1 Fail and the 14
  QualityWarnings; every case of entries 1-15 it does not name passed. Written
  by `python3 -I tools/cts/slices.py cases`.
- `results.tsv`: the runner's count table. Rows 15-28 are `-` (not run here).
- `e07.console.txt`, `e14.console.txt`: the consoles described above.
- The runner's own record (`meta.txt`, `INDEX.txt`, `snvs.txt`,
  `env-before.txt` per run, and the install backup) stays out of the tree.
  What it says is quoted above.
