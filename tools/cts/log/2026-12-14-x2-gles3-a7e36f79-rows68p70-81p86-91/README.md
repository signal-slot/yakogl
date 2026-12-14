<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-a7e36f79, rows 68, 70-81, 86-91 (entries 67, 69-80, 85-90)

commit a7e36f79ccabb90450d47326662857ab79f763c2

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-14, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-14-x2-gles3-a7e36f79-rows68p70-81p86-91`, rows 68, 70-81, 86-91 of `tools/cts/imx8mp-gles3-tree.txt` (entries 67, 69-80, 85-90, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261214-0904-es3-a7e36f79-rows68p70-81p86-91-4dc67d32`.

## What ran

Run 2026-12-14, 09:04-09:27 UTC (the host's clock): rows 68, 70-81, 86-91 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=67`, `69`, ... `80`, `85`, ... `90`, one call each), one boot per entry.

The commit is origin/main's tip of 2026-12-14. It holds the GC7000UL shadow look-up selection (8b2fa331d,
755555c65), the cube seamless-filter fixes (b7f131b85, 00968d2e1) and the comma `--rows` of
`imx8mp-gles3-slice.py` (e86495838), each checked with `git merge-base --is-ancestor`. This slice reruns only
the texture entries those fixes change: texture.filtering.cube (entry 67), texture.format.sized (entries 69-80)
and texture.shadow (entries 85-90; entry 90 has no earlier X2 record).

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-a7e36f79` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16885392 4dc67d3296b99103b3ba5b49350f9307a4af0de468c2f73da3fc67fb3c4378a9 x2/es3-a7e36f79/zephyr/zephyr.bin
48691384 35fdfc37765611665426d6e3a40064059ed064f6f9bd4caec7127bae3ccd9432 x2/es3-a7e36f79/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-a7e36f79.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     234288 KB       256 MB     89.37%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit a7e36f79ccabb90450d47326662857ab79f763c2 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-a7e36f79-rows68p70-81p86-91-<image sha8>`), one call per entry (`N` = 67,
69 ... 80, 85 ... 90, in order; the next call started only after the previous one ended with wrapper rc 0):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-a7e36f79/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

`BOARD_HOST` is named, never its value.

- Each call ran under a host `timeout 3600`. None needed it.
- `NAMES=0`: no name-page boots. Every case's status comes from its console line, checked against the record.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/`.
- `X2_KEEP_KEY=1`: the wrapper persisted the lease's ssh key for the session and, after each entry, put the
  persisted `authorized_keys` back with its sha256 checked ("is back as it was", 19 times). ssh came back by
  itself after every reset. Nothing else on the board was written outside `/tmp/yakogl-kexec`, apart from
  board.sh's own lease file.
- Stage 1 and the image were built on the task machine from this commit (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3
  tools/cts/imx8mp-deqp-stage1.sh gles3`, then `IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh
  es3-a7e36f79 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`), with VK-GL-CTS at the pinned
  93bca018.
- The loader and the record tool came from this commit's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b088c,000000da,0000000c back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e69 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=29s (kexec-dev: a development run, never a row)
board.sh x2 e70 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e71 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e72 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e73 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e74 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e75 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e76 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e77 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e78 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e79 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e80 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b091e,55555555,05555ff5 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=43s (kexec-dev: a development run, never a row)
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=52s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e67 | 0 | done | 0 | 51s | - | 0 | 230 | 218 | 0 | 12 | 0 | - |
| e69 | 0 | done | 0 | 29s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e70 | 0 | done | 0 | 33s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e71 | 0 | done | 0 | 30s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e72 | 0 | done | 0 | 34s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e73 | 0 | done | 0 | 37s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e74 | 0 | done | 0 | 40s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e75 | 0 | done | 0 | 34s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e76 | 0 | done | 0 | 35s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e77 | 0 | done | 0 | 30s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e78 | 0 | done | 0 | 35s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e79 | 0 | done | 0 | 34s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e80 | 0 | done | 0 | 34s | - | 0 | 30 | 26 | 0 | 4 | 0 | 0 |
| e85 | 0 | done | 0 | 43s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e86 | 0 | done | 0 | 44s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e87 | 0 | done | 0 | 49s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e88 | 0 | done | 0 | 47s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e89 | 0 | done | 0 | 59s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e90 | 0 | done | 0 | 52s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e67: none named
- e69: none named
- e70: none named
- e71: none named
- e72: none named
- e73: none named
- e74: none named
- e75: none named
- e76: none named
- e77: none named
- e78: none named
- e79: none named
- e80: none named
- e85: none named
- e86: none named
- e87: none named
- e88: none named
- e89: none named
- e90: none named

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` read
`X2_CONSOLE_LOG`. That tool's replies were kept as one continuous capture of UART2 (1,027,834 bytes from
offset 0, the session's whole console, no gap: each reply began at or before the offset the previous one
ended, and its length matched its offset span). The tool shows a control byte as `\xNN` and a byte it
cannot decode as U+FFFD: each `\xNN` was turned back into its byte, and the one byte after each
`resetting the SoC` (shown as U+FFFD) is a `?` in the capture. After the last entry,
`tools/cts/x2-console-split.py` cut it at the 19 jump lines (`sysrq: Trigger a crash`) and rewrote
each run's `console.txt`; each segment's `deqp: selector N` matched its run. The tally and the counts
above are from that complete console. The capture holds 19 jumps, so nothing else ran on the board
during the session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` and `deqp: done: ...,
  complete=1`;
- no GPU recovery, fence timeout or hang line appears; the only `W:` line is the AHB_CONTROL note every
  boot prints, and no `E:` line appears;
- every texture.shadow case ends `Fail (Image verification failed)`: the shader compiles and draws
  (no `glCompileShader` refusal), and the picture is wrong;
- the NotSupported cases are the sRGB R8 / RG8 formats (`GL_EXT_texture_sRGB_R8` / `_RG8 is not supported`).

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
