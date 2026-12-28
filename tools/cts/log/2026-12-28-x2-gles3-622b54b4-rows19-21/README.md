<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 19-21 (entries 18-20)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-28, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-28-x2-gles3-622b54b4-rows19-21`, rows 19-21 of `tools/cts/imx8mp-gles3-tree.txt` (entries 18-20, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261228-0806-es3-622b54b4-rows19-21-0523145c`.

## What ran

Run 2026-12-28, 08:06-08:14 UTC (the board's clock): rows 19-21 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=18-20`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-622b54b4` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17195984 0523145c5b5df7ebef9cc9ae48a19b9e76ecc582e79c1ab89aa3da1b56b26b7d x2/es3-622b54b4/zephyr/zephyr.bin
53017424 42eca755fe104a79002ac1a8e6e93eabf685da4dc785756e750fc458381e8049 x2/es3-622b54b4/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-622b54b4.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203620 KB       256 MB     77.67%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 622b54b415788fb191783ee8fd29db6485bb0d72 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

Plan #623 (issue #24), item x2s2b: session 2 of the plan's X2 dEQP-GLES3 campaign, at the campaign commit
that session 1 (item x2s1b, slice `2026-12-28-x2-gles3-622b54b4-rows03-10`) picked. Entries 18-20 hold no texture, mipmap or texture_functions case. The image was built on
the task machine from a worktree of that commit with no local change: stage 1 from the dependency cache's
VK-GL-CTS tree at its pin (`93bca01`, with its external sources) given as `CTS`, `IMX8MP_BOARD=x2
DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0), then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-622b54b4 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`). Its `zephyr.bin` has the same
sha256 as session 1's image. The loader and the record tool (`X2_TOOLS`, outside the tree) came from the
commit's `driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu -O2 -ffreestanding
-fno-stack-protector`) and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`.

The run, knob names only (values come from the environment; `$REC` is `records/x2/20261228-0806-es3-622b54b4-rows19-21-0523145c`, gitignored), one call per entry
(`N` = 18 to 20, in order; the next call started only after the previous one ended with wrapper rc 0 and a
verdict other than `not_back`, `refused`, `no_jump` or `done_with_resets`):

```
TREE_ROWS=N TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_TOOLS=<loader dir> \
  X2_PING=ssh X2_KEEP_KEY=1 timeout 7000 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
tools/cts/slices.py cases --mustpass tools/cts/gles3-mustpass.txt <this directory>
```

The session held the board only, not its console (armadillo-x2-console was not leased), so `BOARD_UART` and
`X2_CONSOLE_LOG` were unset and the failing cases were named the console-free way: `NAMES` was left at its
default, so after an entry with fails `board.sh x2 tree` ran the same image again with the `DEQP_FAILS` page
selectors, four names a boot (the `pages` column below). Every jump ended `rc=0 verdict=done
boot_verdict=complete`, well inside WDOG1's 600 s (`back_after` above); none needed the host `timeout`, none hung. `X2_KEEP_KEY=1`
put the persisted `authorized_keys` back after every entry. Nothing was typed into the console; nothing on the
board was written outside the tmpfs `/tmp/yakogl-kexec` apart from that file and board.sh's own lease file.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0818,000000fc,00000030 back_after=43s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0830,00000108,00000030 back_after=43s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08b2,000b015b,00000013 back_after=47s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e18 | 0 | done | unread | 43s | - | 0 | 300 | 252 | 0 | 48 | 0 | - |
| e19 | 0 | done | unread | 43s | - | 0 | 312 | 264 | 0 | 48 | 0 | - |
| e20 | 0 | done | unread | 47s | - | 3 | 377 | 347 | 11 | 19 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e18: none named
- e19: none named
- e20: 11 failing: dEQP-GLES3.functional.fragment_out.random.0; dEQP-GLES3.functional.fragment_out.random.11; dEQP-GLES3.functional.fragment_out.random.17; dEQP-GLES3.functional.fragment_out.random.27; dEQP-GLES3.functional.fragment_out.random.31; dEQP-GLES3.functional.fragment_out.random.33; dEQP-GLES3.functional.fragment_out.random.41; dEQP-GLES3.functional.fragment_out.random.43; dEQP-GLES3.functional.fragment_out.random.64; dEQP-GLES3.functional.fragment_out.random.71; dEQP-GLES3.functional.fragment_out.random.72

## Console

Not captured: the console was not leased to this session, so `board.sh` printed `resets=unread` on every
verdict line and GPU recoveries were not read. The record (LPGPR1..3) is the result; no dEQP detail message is
in `cases.tsv`.

## The slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: `listed=notpass`, the mustpass cases of
rows 19-21 that failed, from the count table `results.tsv` (`slices.py cases` printed one "resets unread (no
console read), not a measured 0" note per entry, the reason it exits 1; `slices.py check` passes). The count
table names failing cases only: the NotSupported cases of these rows (the `n.s.` column above) are counted, not
named.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
