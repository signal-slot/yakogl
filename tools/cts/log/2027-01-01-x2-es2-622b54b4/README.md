<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES2 regression rows, measured on the Armadillo-X2

commit 622b54b415788fb191783ee8fd29db6485bb0d72

These ES 2.0 regression rows were measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with `tools/board.sh x2`, not on the Verdin i.MX8MP, which is off the farm. The rows are entries of `tools/cts/imx8mp-full-tree.txt`; the baseline they are compared with is `tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv` (`python3 -I tools/cts/imx8mp-es2-regress.py <this directory>`).

Entries in this directory: 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28.

Records (gitignored): `20270101-1515-es2-622b54b4-00-28-9ff5f232`, `20270101-1555-es2-622b54b4-02-console-9ff5f232`

## Verdict lines

Verbatim from `tools/board.sh x2`, one per entry:

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0909,00015555,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0913,55555555,00000015 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0890,000005e8,00000000 back_after=90s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0884,000003e2,00000000 back_after=80s (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e8,00000494,00000000 back_after=78s (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0858,0000044c,00000000 back_after=86s (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a2,00000271,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0898,0000076c,00000000 back_after=115s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b080c,00000526,00000000 back_after=105s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087e,0000065f,00000000 back_after=117s (kexec-dev: a development run, never a row)
board.sh x2 e10 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e11 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d0,00000088,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e12 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000070,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e13 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000024,00000000 back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000062,000e0000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e15 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0860,00000050,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e16 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0840,000000c0,00000000 back_after=48s (kexec-dev: a development run, never a row)
board.sh x2 e17 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0874,0000005a,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0834,0000003a,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000424,00000000 back_after=71s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087e,0000035f,00000000 back_after=131s (kexec-dev: a development run, never a row)
board.sh x2 e21 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084e,000002c7,00000000 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e22 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,000000ed,00000009 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d8,0000018c,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a6,000004f3,00000000 back_after=75s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0874,0000025a,00000000 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0836,0000023b,00000000 back_after=103s (kexec-dev: a development run, never a row)
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c6,000000fe,00050000 back_after=53s (kexec-dev: a development run, never a row)
board.sh x2 e28 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c8,000000eb,00000019 back_after=211s (kexec-dev: a development run, never a row)
```

These are `board.sh x2 tally`'s lines, computed again after the console was split per entry: the live lines read
`resets=unread`, because the lease's console tool held the bridge's one connection, and are otherwise the same.

## What ran

2027-01-01, 15:15-15:57 UTC, one crash-route kexec per entry, in order, the next one only after the previous ended
`rc=0 verdict=done`. Image `es2-622b54b4` (`zephyr.bin` sha256
`9ff5f2321a24125e3753ab598b9ab0276a3a32a1ebdd0a6d9e53eb06458de975`; every console prints
`sample: build tree=622b54b41`), built in a clean detached worktree of the commit above with the gles2 stage 1 of the
dependency cache (VK-GL-CTS `93bca018`), `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh es2-622b54b4
'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt`. Its config has `CONFIG_GC_BOARD_WDOG_SELF_ARM=y` and
`CONFIG_GC_BOARD_WDOG_SECONDS=600`: the watchdog is fed for a bounded time only. The runner, loader source and slice
tools are those of main at `59165bbd0`.

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=<image> X2_TOOLS=<loader dir> X2_KEEP_KEY=1 X2_CONSOLE_LOG=<empty file> \
  PATH=$PWD/tools/cts/x2-ping:$PATH timeout 1800 tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt $REC
```

Entry 2 was booted twice. Its first boot ended `rc=0 verdict=done` with the same record words
(`594b0890,000005e8,00000000`, `back_after=90s`), but the start of its console was lost: the console tool's buffer
overflowed before it was read. It was booted again after entry 28 for a whole console; the row here is that second boot.
No other entry was run twice.

## Console

`eNN.console.txt` is each entry's UART2 text from the crash jump (`sysrq: Trigger a crash`) to the image's own reset
line and U-Boot's `reset cause:`, redacted, without the `yk-record:` counter lines, blank lines and Linux's boot. The
capture was read through the lease's console tool, joined by `tools/console_unescape.py` and cut per entry by
`tools/cts/x2-console-split.py`. Nothing was typed into the console.

- `tools/cts/imx8mp-console-scan.py` on the whole consoles: `recoveries 0` and a finish line for every entry.
- No watchdog stop: every image ended itself (`I: sample done (0): resetting the SoC`). U-Boot then prints
  `reset cause: watchdog`, which is how that reset reads on this board.

## Files

`cases.tsv` is read from the consoles by `tools/cts/slices.py cases` (`listed=all`), so each case has the status and
message the image printed. `tally-results.tsv` is the count table of `board.sh x2 tally`, renamed because a
`listed=all` slice holds no `results.tsv`; its `other` column counts the QualityWarning cases.
