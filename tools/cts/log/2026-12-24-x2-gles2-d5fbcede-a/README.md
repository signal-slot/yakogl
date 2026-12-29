<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 dEQP-GLES2 tree entries 1-15, booted by U-Boot from the eMMC (uboot-mmc), at d5fbcede

Plan #373 item x2-signoff4-tree-a, issue #23138 (support gate, criterion 2):
the first half (`-a`) of the sign-off tree, entries 1-15 (selectors 0-14) of
`tools/cts/imx8mp-full-tree.txt`, **measured on the Armadillo-X2** (Atmark
Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS 3.24,
U-Boot 2020.04-at30). The X2 stands in for the Verdin iMX8M Plus (same SoC and
GPU), which is off the farm.

**Boot form: `uboot-mmc`.** Every entry is one U-Boot one-shot: Atmark's U-Boot
loads the image from a file on the eMMC and starts it with `go 0x60000000`; the
next boot is Armadillo Base OS again. No kexec-dev run. Entries 16-29 are the
`-b` slice (item x2-signoff4-tree-b), from the same commit.

One session on 2026-12-24, 05:30 to 05:59 UTC (host clock).

## What ran, against what

- Commit: `d5fbcede` (`d5fbcede788ee8c6c0a5f73d5866da1abe9416c1`), the commit
  of `2026-12-24-x2-gltest-d5fbcede` and `2026-12-24-x2-glmark2-d5fbcede`
  (item x2-signoff4-short). It has the varying-rows fix (`1c08f3451`) and
  `CONFIG_FPU_SHARING=y` as the X2 default. The image was built from a clean
  worktree of exactly that commit.
- One table image for all 29 entries, built by `tools/cts/board-stage.sh x2
  deqp` (`imx8mp-deqp-build.sh deqp-d5fbcede 'dEQP-GLES2.info.*' --table
  tools/cts/imx8mp-full-tree.txt`, `armadillo_x2/mimx8ml8/a53`), over a stage 1
  of VK-GL-CTS built that day (`tools/cts/deps-env.sh --build --board imx8mp
  DEQP_WORK`).
  - `zephyr.bin` sha256
    `c67870909ddc9a8b1844f32d8dc0d8d255d2c89e6db21e040c21a6dc52d94acf`,
    11229992 bytes.
  - Build stamp `YAKOGL_SAMPLE_TABLE=6c5b8a70`.
- `python3 -I tools/x2-image-preflight.py` on `zephyr.elf` and `zephyr.bin`
  printed `PASS`: lowest paddr 0x60000000, highest end 0x6c0fa000 (under
  0x70000000), the marker `gc_wdog_arm: armed` is in the .bin.
- Kconfig: `CONFIG_DEQP_REPORT_ES2=y`, `CONFIG_YAKOGL_REPORT_ES2=y`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_GC_BOARD_WDOG_SECONDS=600`,
  `CONFIG_FPU_SHARING=y`, `CONFIG_SMP=y`; `CONFIG_YAKOGL_MSAA_FBO` is not set.

## The commands

Environment names in effect: `BOARD_HOST`, `BOARD_BOOT` (`uboot-mmc`),
`X2_KEEP_KEY` (1), `X2_TOOLS`, `NETBOOT_BACKUP_DIR`, `TREE_ROWS` (0-14),
`TREE_IMAGE`. `BOARD_UART` was left unset (the console bridge was held by the
lease). `X2_TOOLS` held `kexec_zephyr` and `snvs_lpgpr`, built with the Zephyr
SDK's `aarch64-zephyr-elf-gcc` (static, freestanding) and a trivial linker
script at 0x400000.

```sh
tools/board.sh x2 status        # install: absent
tools/board.sh x2 install       # environment saved first, UNDO printed
tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt records/x2/20261224-0530-deqp-gles2-d5fbcede-a
tools/board.sh x2 uninstall     # UNDO printed; bootcmd restored
tools/board.sh x2 status        # install: absent
```

After `uninstall`, `fw_printenv` shows no `yako_*` variable and `bootcmd` is the
original; `/var/tmp/yakogl` and `/var/log/yakogl-authorized_keys.persisted` are
gone. LPGPR0 was not touched.

## Verdict lines

Verbatim as `tools/board.sh` printed them during the tree.

```
board.sh x2 e00 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_CASES resets=unread record=594b0909,00015555,00000000 back_after=44s uptime=22s
board.sh x2 e01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_CASES resets=unread record=594b0913,55555555,00000015 back_after=45s uptime=19s
board.sh x2 e02 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0890,000005e8,00000000 back_after=98s uptime=20s
board.sh x2 e03 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0884,000003e2,00000000 back_after=96s uptime=24s
board.sh x2 e04 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08e8,00000494,00000000 back_after=83s uptime=17s
board.sh x2 e05 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0858,0000044c,00000000 back_after=91s uptime=15s
board.sh x2 e06 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08a2,00000271,00000000 back_after=74s uptime=17s
board.sh x2 e07 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0898,0000076c,00000000 back_after=123s uptime=15s
board.sh x2 e08 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b080c,00000526,00000000 back_after=111s uptime=18s
board.sh x2 e09 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b087e,0000065f,00000000 back_after=130s uptime=19s
board.sh x2 e10 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0810,00000028,00000000 back_after=45s uptime=22s
board.sh x2 e11 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08d0,00000088,00000000 back_after=47s uptime=20s
board.sh x2 e12 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08a0,00000070,00000000 back_after=49s uptime=20s
board.sh x2 e13 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b0808,00000024,00000000 back_after=44s uptime=21s
board.sh x2 e14 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=unread record=594b08a0,00000062,000e0000 back_after=48s uptime=18s
board.sh x2 e14-p0 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a0e,72fd0234,06028a0f back_after=44s uptime=15s
board.sh x2 e14-p1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a0e,3247f0f0,9f6fbcb7 back_after=47s uptime=17s
board.sh x2 e14-p2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a0e,e44d514b,f0dc92fe back_after=47s uptime=17s
board.sh x2 e14-p3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP_FAILS resets=unread record=594b0a0e,545de690,ffffffff back_after=47s uptime=18s
```

Every entry ended `verdict=done boot=uboot-mmc row boot_verdict=cycled`.
`e14-p0..p3` are the name pages of entry 15 (selector 0x8000 | page << 8 |
entry). Entry 8 (`e07`) needed no name page: its record has no failure flag.

## Result

From the LPGPR records (`results.tsv`).

| Entries 1-15 | Count |
| --- | --- |
| Begun | 10716 |
| Pass | 10702 |
| **Fail** | **0** |
| NotSupported | 0 |
| QualityWarning | 14 |
| No result | 0 |

- **No Fail.** Entry 8 (`dEQP-GLES2.functional.shaders.random.*`) passed all
  1900 cases (record `594b0898,0000076c,00000000`), including
  `shaders.random.exponential.fragment.66`, the Fail of
  `2026-12-22-x2-gles2-1dd0e707-a`: the varying-rows fix reached the board.
- **Every non-Pass case** is one of the 14 QualityWarnings, the
  `texture.mipmap.cube.generate.*` cases of entry 15 listed in `cases.tsv`
  (`Low-quality method used`). They are the same 14 as in
  `2026-12-22-x2-gles2-1dd0e707-a`; `e14.console.txt` shows each as
  `deqp: QualityWarning <case>`. Every other case of entries 1-15 passed.
- Reproducers and issues: none, there is no Fail.

The runner's own `tally` ends `stage1: FAIL` for this half-tree record because
it reads the whole 29-entry table (entries 16-29 are the `-b` slice) and counts
the 14 "other" cases of a row without a console as crashes; it is not a failure
of entries 1-15.

## The console

The serial lease held the bridge's one connection, so the runner captured no
console (`resets=unread`). The lease's buffer (1 MiB) was read with
`serial_read` after the tree; it still held entry 15's console, the only entry
with non-Pass cases. `e14.console.txt` runs from the hook line to `I: sample
done (0): resetting the SoC`; CR and NUL removed, the `yk-record:` progress
lines left out, then `tools/cts/console-redact.py`. The other entries' consoles
had left the buffer; their records are all-Pass counts.

## Resets and span

GPU recoveries: none on the console kept. Each entry is two boots by design;
the board came back within the runner's bound every time (`back_after` 44-130
s). No other reboot.

## Files

- `slice.txt`.
- `cases.tsv`: `listed=notpass`, the 14 QualityWarnings; every case of entries
  1-15 it does not name passed. Written by `python3 -I tools/cts/slices.py cases`.
- `results.tsv` (+ `.license`): the runner's count table; rows 15-28 are `-`
  (not run here).
- `e14.console.txt`.
- The runner's own record stays out of the tree.
