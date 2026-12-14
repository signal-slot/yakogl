<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, row 68 (entry 67), rerun with its console

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-14, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-14-x2-gles3-05769bf2-rows68-68`, row 68 of `tools/cts/imx8mp-gles3-tree.txt` (entry 67, counted from 0 as the selector does), one
crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M Plus is off the farm; by the
owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never a row") are rows of this campaign. The
procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3 slice on the Armadillo-X2".

Why this slice: the earlier 05769bf2 record of this entry (`2026-12-08-x2-gles3-05769bf2-rows68-72`) was run without a console, so its
verdict line says `resets=unread` and `imx8mp-gles3-merge.py --check` refuses it. This session ran the same
entry again from the same image with the console captured by `board.sh x2` itself, so the GPU recovery count is
read (`resets=` in the verdict line). It is a measurement that was not taken before, not a rerun for a better
result: the record words and counts are the same as the earlier run's (below).

Record (gitignored): `records/imx8mp/20261214-1439-x2-gles3-rr-a-05769bf2`.

## What ran

Run 2026-12-14, 14:55-14:58 UTC (the host's clock): `TREE_ROWS=67`, one boot each, one `imx8mp-gles3-board.sh` call per entry.
The five entries of the session (e25, e26, e29, e51, e67) ran back to back in that order, 14:40-14:58 UTC; this slice
holds e67.

The image was built for this session on a lent task machine: stage 1 from VK-GL-CTS `93bca01` into
`$IMX8MP_OUT/deqp-stage1-gles3`, then the table image in a clean worktree of 05769bf2 with `IMX8MP_BOARD=x2`. It came
out byte-identical to the `851891a6` build of the other 05769bf2 X2 slices.
`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
board x2: the Armadillo-X2 (i.MX 8M Plus, GC7000UL), image under $IMX8MP_OUT/x2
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

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 05769bf2c24a00a8c69c608c2310c0edab3f807c --out $IMX8MP_OUT`
ended `preflight: all ok` (with `ok   BOARD_UART is set` and `ok   the board is the Armadillo-X2 (model
'Atmark-Techno Armadillo-X2 Board', fsl,imx8mp)`). The loader and `snvs_lpgpr` were built from the tip with the SDK's
`aarch64-zephyr-elf-gcc` and the linker's default script (`-nostartfiles -T <ld --verbose -m aarch64elf>`).

The run, knob names only (values come from the environment):

```
TREE_ROWS=<entry> NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_PING=ssh X2_KEEP_KEY=1 \
  timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values. `BOARD_UART` was the console lease's RFC 2217
address (an RFC 2217 URL): the lease's console tool was not connected in this session, so the bridge had no other
client, and `board.sh x2` probed it (`console-probe ok`) and captured UART2 itself (meta `console=serial bridge`).
Nothing was typed into the console. No name pages ran (`NAMES=0`): the console names every case.
`X2_KEEP_KEY=1` restored the persisted `authorized_keys` after each entry (`the persisted /root/.ssh/authorized_keys
is back as it was`).

## Verdict line

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, a
row here by the owner's decision of 2026-11-27):

```
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b088c,00ab002f,0000000c back_after=149s (kexec-dev: a development run, never a row)
```

`resets=0` is the console's count (`x2_resets`: the `recovering the GPU (` lines after the GPU's `bring-up
milestone 1 complete` line, which each console has). It is a read 0, not `unread`.

## Per entry

| entry | rc | verdict | resets | back_after | board time | begun | pass | fail | n.s. | other | mustpass not-pass in cases.tsv |
|---|---|---|---|---|---|---|---|---|---|---|---|
| e67 | 0 | done | 0 | 149s | 2 min 41 s | 230 | 47 | 171 | 12 | 0 | 97 |

Board time is meta `started` to `ended` (the staging, the jump and the wait for ssh included). Each image ended
with `deqp: done: ... complete=1` and `deqp: summary: N cases begun, N with a result, 0 without`, then reset the SoC
itself (`I: sample done (-1): resetting the SoC`). No watchdog stop.

Against the earlier record: the record words and the begun/pass/fail/not-supported counts are the same as in
`2026-12-08-x2-gles3-05769bf2-rows68-72`, entry for entry.

## Not-pass list

`cases.tsv` (`tools/cts/slices.py cases`) lists the not-pass cases of the mustpass: the count table
`results.tsv` names none (no name page ran), so the reader takes each case's status from the console's `deqp:
<Status> <case>` lines and keeps the mustpass cases of the entry, as `imx8mp-gles3-merge.py --notpass` does. The
consoles also name the failing cases outside the mustpass; `results.tsv` counts all of them.

## Console

`e67.console.txt` is UART2 (the X2's CP2102N through the farm's serial bridge, read only: nothing was
typed), as `board.sh x2` captured it into the run directory (`console.txt`). It runs from the kernel's jump line
(`sysrq: Trigger a crash`) to the image's own reset line; the lines before the jump, U-Boot and the Linux boot that
followed are left out. Its `HH:MM:SS` stamps are when `board.sh` read each line. Control bytes and trailing blanks
were dropped.

`tools/cts/imx8mp-console-scan.py`, one row each, no `NO FINISH` row:

```
row 67 14:56:08 117s results 230 recoveries 0 finish deqp: summary: 230 cases begun, 230 with a result, 0 without
```

- **Recoveries:** none. No `did not complete`, `stall dump`, `recovering the GPU`, `re-init failed`, `deqp: fatal`
  or `ZEPHYR FATAL ERROR` line, and no watchdog reset: there is no hang, abort or WDOG1 line to map to a cause id
  (`tools/cts/imx8mp-gles3-causes.py` on this README attributes nothing).
- **Refusals:** the 12 NotSupported cases of e67 are counted in `results.tsv` and listed in `cases.tsv`.

## The earlier slice

`2026-12-08-x2-gles3-05769bf2-rows68-72` (entries 67-71) stays: this slice replaces only part of it (e67), so it is not set aside. Until its
own row for e67 is removed, `imx8mp-gles3-merge.py --check` sees it in both slices.
