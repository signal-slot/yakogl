<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, row 122 (entry 121): transform_feedback.random_full_array_capture, with its console

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-13, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-13-x2-gles3-05769bf2-rows122-122`, row 122 of `tools/cts/imx8mp-gles3-tree.txt` (entry 121, counted from 0 as
the selector does, filter `dEQP-GLES3.functional.transform_feedback.random_full_array_capture.*`), one crash-route
kexec, from the campaign commit above. The Toradex Verdin iMX8M Plus is off the farm; by the owner's decision of
2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never a row") are rows of this campaign. The procedure is
`docs/es3/board-recipe-imx8mp.md`, "Running a GLES3 slice on the Armadillo-X2".

This entry was in the session of `2026-12-12-x2-gles3-05769bf2-rows117-122`, without a saved console, and was left out
of that slice for its GPU recoveries. This slice is its record: one run, time-boxed at 25 min, with the console saved.
The recoveries are recorded below; the entry was not rerun.

Record (gitignored): `records/x2/20261213-2125-es3-05769bf2-rows122-122-851891a6`.

## What ran

Run 2026-12-13, 21:26-21:28 UTC (the host's clock): `TREE_ROWS=121`, one boot.

The image was rebuilt for this session on a lent task machine: stage 1 from VK-GL-CTS `93bca01` into
`$IMX8MP_OUT/deqp-stage1-gles3`, then the table image, both from a clean worktree of 05769bf2 with `IMX8MP_BOARD=x2`.
It came out byte-identical to the `851891a6` build of the other 05769bf2 X2 slices.
`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 851891a6c1eb9666e3c8358a4a1ab1449a0219a6b4ff5146e43fa0fb86aca503 x2/es3-05769bf2/zephyr/zephyr.bin
43921624 c2f71b09afe50e6ac677c8eae2900229495175f515dea186b805eafd1964ee72 x2/es3-05769bf2/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-05769bf2.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     233864 KB       256 MB     89.21%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 05769bf2c24a00a8c69c608c2310c0edab3f807c --out $IMX8MP_OUT`:
13 `ok` lines, `preflight: all ok`. The loader and `snvs_lpgpr` were built from the tip (2dd1d7d5) with the SDK's
`aarch64-zephyr-elf-gcc` and the linker's default script (`-nostartfiles -T <ld --verbose -m aarch64elf>`).
`tools/board.sh` and the wrapper ran from the tip 2dd1d7d5, which has the x2 console reset count (`x2_resets`).

The run, knob names only (values come from the environment):

```
TREE_ROWS=121 NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 1500 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
IMX8MP_BOARD=x2 BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

`BOARD_HOST` is named, never its value. `BOARD_UART` was unset: the console lease's MCP is the bridge's only client,
so `board.sh` cannot open it. `X2_CONSOLE_LOG` named an empty file that the console's bytes were to be appended to,
but the board was back on ssh (85 s after the jump) before the run's bytes could be written to it, so `board.sh` read
0 lines (`console=X2_CONSOLE_LOG: 0 lines read` in `e121.meta.txt`) and printed `resets=unread`. After the run the
console was read through the lease in one piece, `x2-console-split.py` put it into the run directory as
`console.txt`, and `board.sh x2 tally` recomputed the verdict line from the run's files with the recoveries counted.
No name pages ran (`NAMES=0`): the console names every case. `DEQP_CASELIST` was not needed: no page token had to be
resolved.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, a
row here by the owner's decision of 2026-11-27). The run's own line, before its console was in the record:

```
board.sh x2 e121 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0838,000e002e,00000000 back_after=85s (kexec-dev: a development run, never a row)
```

The line `board.sh x2 tally` recomputed with the console in the record. It is the entry's verdict:

```
board.sh x2 e121 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=23 record=594b0838,000e002e,00000000 back_after=85s (kexec-dev: a development run, never a row)
```

`imx8mp-gles3-merge.py --check` reads the last line: e121 is not a clean done (`done_with_resets`, 23 resets).

## Per entry

| entry | rc | verdict | resets | back_after | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|
| e121 | 4 | done_with_resets | 23 | 85s | 0 | 60 | 46 | 14 | 0 | 0 | 0 |

Board time (meta `started` to `ended`, the jump to ssh back included): 1 min 32 s. The image itself ended with
`deqp: done: 46 passed, 14 failed, 0 not supported, 0 warnings, complete=1` and `deqp: summary: 60 cases begun, 60 with
a result, 0 without`, then reset the SoC itself (`I: sample done (-1): resetting the SoC`). No watchdog stop. The
record `594b0838,000e002e,00000000` is the one the s10b run of this entry wrote (`2026-12-12-x2-gles3-05769bf2-rows117-122`,
which saw 23 recoveries there too): the same 60 cases, 46 pass, 14 fail.

## Not-pass list

The 14 fails, all `dEQP-GLES3.functional.transform_feedback.random_full_array_capture.<case>`, with the GPU recoveries
the console shows during each and the case's message:

| case | recoveries | message |
|---|---|---|
| `interleaved.lines.9` | 2 | Result comparison failed |
| `interleaved.points.1` | 2 | Result comparison failed |
| `interleaved.points.3` | 0 | Compile failed: '' at es3fTransformFeedbackTests.cpp:1043 |
| `interleaved.triangles.1` | 2 | Result comparison failed |
| `interleaved.triangles.5` | 2 | Result comparison failed |
| `interleaved.triangles.7` | 2 | Result comparison failed |
| `interleaved.triangles.8` | 2 | Result comparison failed |
| `interleaved.triangles.9` | 2 | Result comparison failed |
| `separate.points.7` | 2 | Result comparison failed |
| `separate.points.9` | 2 | Result comparison failed |
| `separate.triangles.5` | 1 | Result comparison failed |
| `separate.triangles.7` | 2 | Result comparison failed |
| `separate.triangles.8` | 0 | Compile failed: '' at es3fTransformFeedbackTests.cpp:1043 |
| `separate.triangles.9` | 2 | Result comparison failed |

The two compile fails are refusals of the online shader compiler: `the code generator refused this vertex shader:
Abi(LoadBalancingTempsUnmeasured { num_out: 14, temps: 17, temps_max: 16 })` (942 bytes) and `{ num_out: 15, temps:
17, temps_max: 16 }` (1218 bytes). No GPU work ran for them.

`cases.tsv` (`tools/cts/slices.py cases`) takes these names from `e121.console.txt`. The count table `results.tsv`
counts them but names none, because no name page ran.

## Console

`e121.console.txt` is UART2 (the X2's CP2102N through the farm's serial bridge, read only: nothing was typed). It runs
from the kernel's jump line (`sysrq: Trigger a crash`) to the image's own reset line. U-Boot and the Linux boot that
followed are left out. It was read after the run in one `serial_read` of the lease (68,311 bytes from offset 0, up to
`resetting the SoC`, not truncated) and turned back into bytes with `tools/console_unescape.py --json` (68,311 bytes
written, no mismatch). `tools/cts/x2-console-split.py` then cut out the run's segment (selector 121, 1153 lines). Its
`HH:MM:SS` stamps are when that tool ran, not the board's times. Control bytes and trailing blanks were dropped.

`tools/cts/imx8mp-console-scan.py`: `row 121 ... results 60 recoveries 23 finish deqp: summary: 60 cases begun, 60
with a result, 0 without`, and no `NO FINISH` row.

- **First case that reset the GPU:**
  `dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.lines.9`.
- **Recoveries:** every one of the 23 is in one of the 12 fails that end `Result comparison failed`; no passing case
  and neither compile fail has one.
- **Each recovery:** `E: fence N did not complete in 2000 ms`, then `GC7000 stall dump: fence timeout`. The dump
  shows `idle: BUSY -> FE PE SH` and `ring: NOTHING PENDING` (23 times), and `mmu: SEC_STATUS 0x00000000 ... fault
  addr 0x00000000` (no MMU fault). Then `recovering the GPU (fence timeout): fences N..N abandoned` and `recover: GPU
  reset and re-initialised (reset k); fences through N report a lost context`, k running 1 to 23. `yakogl: GPU work
  lost: backend finish returned -140` is printed once, at the first loss. The run goes on after each.
- None of `gc_wdog_arm: FAILED`, `the reset did not take`, `re-init failed` or `deqp: fatal`.
