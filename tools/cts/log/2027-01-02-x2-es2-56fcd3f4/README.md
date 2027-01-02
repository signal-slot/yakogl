<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES2 regression rows, measured on the Armadillo-X2

commit 56fcd3f4aa871ac4b25e4108a6670109f036dca1

These ES 2.0 regression rows were measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with `tools/board.sh x2`, not on the Verdin i.MX8MP, which is off the farm. The rows are entries of `tools/cts/imx8mp-full-tree.txt`; the baseline they are compared with is `tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv` (`python3 -I tools/cts/imx8mp-es2-regress.py <this directory>`).

Entries in this directory: 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28.

Records (gitignored): `20270102-1308-es2-56fcd3f4-00-28-cba79aa9`

## Verdict lines

Verbatim from `tools/board.sh x2`, one per entry:

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0909,00015555,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0913,55555555,00000015 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0890,000005e8,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0884,000003e2,00000000 back_after=80s (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e8,00000494,00000000 back_after=73s (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0858,0000044c,00000000 back_after=83s (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a2,00000271,00000000 back_after=65s (kexec-dev: a development run, never a row)
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0898,0000076c,00000000 back_after=119s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b080c,00000526,00000000 back_after=101s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087e,0000065f,00000000 back_after=116s (kexec-dev: a development run, never a row)
board.sh x2 e10 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e11 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d0,00000088,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e12 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000070,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e13 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000024,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000062,000e0000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e15 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0860,00000050,00000000 back_after=53s (kexec-dev: a development run, never a row)
board.sh x2 e16 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0840,000000c0,00000000 back_after=43s (kexec-dev: a development run, never a row)
board.sh x2 e17 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0874,0000005a,00000000 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0834,0000003a,00000000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000424,00000000 back_after=76s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087e,0000035f,00000000 back_after=123s (kexec-dev: a development run, never a row)
board.sh x2 e21 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084e,0000026c,0000005b back_after=64s (kexec-dev: a development run, never a row)
board.sh x2 e22 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,000000ed,00000009 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d8,0000018c,00000000 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a6,000004f3,00000000 back_after=79s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0874,0000025a,00000000 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0836,0000023b,00000000 back_after=102s (kexec-dev: a development run, never a row)
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c6,000000fe,00050000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e28 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c8,000000eb,00000019 back_after=207s (kexec-dev: a development run, never a row)
```

`board.sh x2 tally` computed the same 29 lines again after the console was split per entry.

## What ran

2027-01-02, 13:09-13:59 UTC, one crash-route kexec per entry, in order, the next one only after the previous ended
`rc=0 verdict=done`; each entry ran once. Image `es2-56fcd3f4` (`zephyr.bin` sha256
`cba79aa9fc678c004aec56302442c915329a83d4740321c631b499cdc94adc90`, 11304576 bytes; every console prints
`sample: build tree=56fcd3f4a table=6c5b8a70`), built in a clean detached worktree of the commit above with
`IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh es2-56fcd3f4 'dEQP-GLES2.info.*' --table
tools/cts/imx8mp-full-tree.txt`. The gles2 stage 1 is the dependency cache's (VK-GL-CTS `93bca018`, `DEQP_STAGE1` of
`tools/cts/deps-env.sh --present imx8mp`); its patched sources were compared with the pin plus this commit's two
patches and are identical. The image's config has `CONFIG_DEQP_REPORT_ES2=y`, `CONFIG_YAKOGL_REPORT_ES2=y`,
`CONFIG_GC_BOARD_WDOG_SELF_ARM=y` and `CONFIG_GC_BOARD_WDOG_SECONDS=600`, and `CONFIG_YAKOGL_MSAA_FBO` is not set.
`tools/x2-image-preflight.py` on its `zephyr.elf`: `preflight: PASS`. The runner, the loader source and the slice tools
are those of main at `9061aad27` (the loader source is the same at both commits).

`tools/cts/imx8mp-gles3-preflight.sh --board x2` passed its environment, loader, table and board checks. Its three
FAIL lines are for the GLES3 stage 1 and the GLES3 image, which this session does not use (the recipe says so).

```
python3 -I tools/am62p_netboot_uart.py capture <the console bridge> <capture> <stamped copy>   # before the first jump, to the end
TREE_ROWS=N NAMES=0 TREE_IMAGE=<image> X2_TOOLS=<loader dir> X2_KEEP_KEY=1 X2_CONSOLE_LOG=<capture> \
  BOARD_BUILD_ID=<git describe, once> PATH=$PWD/tools/cts/x2-ping:$PATH \
  timeout 1800 tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt $REC                      # N = 0 to 28
python3 -I tools/cts/x2-console-split.py <capture> $REC
tools/board.sh x2 tally $REC
```

After every entry the runner put the board's persisted `authorized_keys` back.

## What it shows

- Against the baseline: `es2 regress: 29/29 entries, 0 worse, 0 missing`. No case failed and none is without a result.
- Against `2027-01-01-x2-es2-622b54b4` the same cases ran, and the only changes are the
  `dEQP-GLES2.functional.fbo.render.*_depth_component16_stencil_index8` cases of entry 21, Pass there and NotSupported
  here. That is the intended answer since `52bd0815b`, which is in this commit and not in `622b54b4`: separate depth and
  stencil images are `GL_FRAMEBUFFER_UNSUPPORTED` in ES 2.0 on the GC7000. Every one is named in
  `tools/cts/es2-accepted-vivante.txt`, so the comparison does not count them as worse.
- The other NotSupported cases and the QualityWarning cases are the ones of that slice, with the same messages.

## Console

`eNN.console.txt` is each entry's UART2 text from the crash jump (`sysrq: Trigger a crash`) to the image's own reset
line and U-Boot's `reset cause:`, redacted, without the `yk-record:` counter lines, blank lines and Linux's boot. The
capture is one file from one connection that stayed open from before the first jump until Linux was back after the last
entry, so there is no gap. It only read: nothing was typed into the console.

- `tools/cts/imx8mp-console-scan.py` on the whole consoles: `recoveries 0` and a finish line for every entry.
- No watchdog stop: every image ended itself (`I: sample done (0): resetting the SoC`). U-Boot then prints
  `reset cause: watchdog`, which is how that reset reads on this board.

## Files

`cases.tsv` is read from the consoles by `tools/cts/slices.py cases` (`listed=all`), so each case has the status and
message the image printed. `tally-results.tsv` is the count table of `board.sh x2 tally`, renamed because a
`listed=all` slice holds no `results.tsv`; its `other` column counts the QualityWarning cases.
