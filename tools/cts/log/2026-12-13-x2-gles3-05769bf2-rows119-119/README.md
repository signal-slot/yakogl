<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, row 119 (entry 118): transform_feedback.array.separate, with its console

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-13, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-13-x2-gles3-05769bf2-rows119-119`, row 119 of `tools/cts/imx8mp-gles3-tree.txt` (entry 118, counted from 0 as
the selector does, filter `dEQP-GLES3.functional.transform_feedback.array.separate.*`), one crash-route kexec, from
the campaign commit above. The Toradex Verdin iMX8M Plus is off the farm; by the owner's decision of 2026-11-27 these
kexec-dev runs (board.sh's `DEV`, "never a row") are rows of this campaign. The procedure is
`docs/es3/board-recipe-imx8mp.md`, "Running a GLES3 slice on the Armadillo-X2".

This entry was in the session of `2026-12-12-x2-gles3-05769bf2-rows117-122`, without a saved console, and was left out
of that slice for its GPU recoveries. This slice is its record: one run, time-boxed at 25 min, with the console saved.
The recoveries are recorded below; the entry was not rerun.

Record (gitignored): `records/x2/20261213-1712-es3-05769bf2-rows119-119-851891a6`.

## What ran

Run 2026-12-13, 17:12-17:15 UTC (the host's clock): `TREE_ROWS=118`, one boot.

The image was rebuilt for this session on a lent task machine: stage 1 from VK-GL-CTS `93bca01` into
`$IMX8MP_OUT/deqp-stage1-gles3`, then the table image in a clean worktree of 05769bf2 with `IMX8MP_BOARD=x2`. It came
out byte-identical to the `851891a6` build of the other 05769bf2 X2 slices.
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
13 `ok` lines, `preflight: all ok`. The loader and `snvs_lpgpr` were built from the tip with the SDK's
`aarch64-zephyr-elf-gcc` and the linker's default script (`-nostartfiles -T <ld --verbose -m aarch64elf>`).

The run, knob names only (values come from the environment):

```
TREE_ROWS=118 NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  timeout 1500 tools/cts/imx8mp-gles3-board.sh tree $REC
```

The wrapper ran `tools/board.sh x2 tally` at the end of the tree. `BOARD_HOST` is named, never its value. `BOARD_UART`
was unset: the console lease's MCP is the bridge's only client, so `board.sh` cannot open it. The console was read
through the lease instead ("Console" below). No name pages ran (`NAMES=0`): the console names every case.
`DEQP_CASELIST` was not needed: no page token had to be resolved.

## Verdict line

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, a
row here by the owner's decision of 2026-11-27):

```
board.sh x2 e118 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b083a,001200ab,00000000 back_after=109s (kexec-dev: a development run, never a row)
```

`resets=absent` does not mean "no recoveries". `board.sh x2` takes the reset count from the record, and the X2's
three-word DEQP record has no reset field. It has no console pattern for the X2 either (`RESET_RE` is empty for
`x2`), so it cannot print `done_with_resets` on this board even with a console. The console shows 27 recoveries.

## Per entry

| entry | rc | verdict | resets (board.sh) | console recoveries | back_after | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e118 | 0 | done | absent | 27 | 109s | 0 | 189 | 171 | 18 | 0 | 0 | 0 |

Board time (meta `started` to `ended`, the jump to ssh back included): 1 min 55 s. The image itself ended with
`deqp: done: 171 passed, 18 failed, 0 not supported, 0 warnings, complete=1` and `deqp: summary: 189 cases begun, 189
with a result, 0 without`, then reset the SoC itself (`I: sample done (-1): resetting the SoC`). No watchdog stop. The
record `594b083a,001200ab,00000000` is the same as e117's (`2026-12-13-x2-gles3-05769bf2-rows118-118`): the two
entries run the same 189 types, and the same 18 fail.

## Not-pass list

The 18 fails, all `dEQP-GLES3.functional.transform_feedback.array.separate.triangles.<type>`, each `Fail (Result
comparison failed)`. They are the 3- and 4-column matrix types at every precision. The `mat2*` types, every
non-matrix type, and every `points` and `lines` case pass:

- `highp_mat3` - `highp_mat3x2` - `highp_mat3x4` - `highp_mat4` - `highp_mat4x2` - `highp_mat4x3` - `lowp_mat3` -
  `lowp_mat3x2` - `lowp_mat3x4` - `lowp_mat4` - `lowp_mat4x2` - `lowp_mat4x3` - `mediump_mat3` - `mediump_mat3x2` -
  `mediump_mat3x4` - `mediump_mat4` - `mediump_mat4x2` - `mediump_mat4x3`

`cases.tsv` (`tools/cts/slices.py cases`) takes these names from `e118.console.txt`. The count table `results.tsv`
counts them but names none, because no name page ran.

## Console

`e118.console.txt` is UART2 (the X2's CP2102N through the farm's serial bridge, read only: nothing was typed). It runs
from the kernel's jump line (`sysrq: Trigger a crash`) to the image's own reset line. U-Boot and the Linux boot that
followed are left out. It was read after the run in one `serial_read` of the lease (143,738 bytes from offset 0, not
truncated) and turned back into bytes with `tools/console_unescape.py --json` (it wrote 143,740 bytes and warned
that the reply said 143,738; the kept segment holds no literal `\x` text). `tools/cts/x2-console-split.py` then cut out the run's
segment (selector 118, 2522 lines). Its `HH:MM:SS` stamps are when that tool ran, not the board's times. Control bytes
and trailing blanks were dropped.

`tools/cts/imx8mp-console-scan.py`: `row 118 results 189 recoveries 27 finish deqp: summary: 189 cases begun, 189 with
a result, 0 without`, and no `NO FINISH` row.

- **First case that reset the GPU:**
  `dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat3`.
- **Recoveries:** every one of the 27 is in one of the 18 failing cases, and no passing case has one. The 3-column
  types (`mat3`, `mat3x2`, `mat3x4`) have one recovery each, and the 4-column types (`mat4`, `mat4x2`,
  `mat4x3`) have two each: 9 recoveries per precision. The same pattern as e117 (interleaved).
- **Each recovery:** `E: fence N did not complete in 2000 ms`, then `GC7000 stall dump: fence timeout`. The dump
  shows `idle: BUSY -> FE PE SH` and `ring: NOTHING PENDING` (27 times), and `mmu: SEC_STATUS 0x00000000 ... fault
  addr 0x00000000` (no MMU fault). Then `recovering the GPU (fence timeout): fences N..N abandoned` and `recover: GPU
  reset and re-initialised (reset k); fences through N report a lost context`. `yakogl: GPU work lost: backend
  finish returned -140` is printed once, at the first loss. Each case ends `Fail (Result comparison failed)`, and the
  run goes on.
- None of `gc_wdog_arm: FAILED`, `the reset did not take`, `re-init failed` or `deqp: fatal`.
