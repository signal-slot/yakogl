<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-a6ce30fe, rows 6, 10, 19-21, 26-28, 46, 48, 52-53, 84-85, 106, 118-119, 122 (entries 5, 9, 18-20, 25-27, 45, 47, 51-52, 83-84, 105, 117-118, 121)

commit a6ce30feb0cba4ef56ebbcc0b9fc1d1e60285fa0

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-23, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-23-x2-gles3-a6ce30fe-rows06p10p19-21p26-28p46p48p52-53p84-85p106p118-119p122`, rows 6, 10, 19-21, 26-28, 46, 48, 52-53, 84-85, 106, 118-119, 122 of `tools/cts/imx8mp-gles3-tree.txt` (entries 5, 9, 18-20, 25-27, 45, 47, 51-52, 83-84, 105, 117-118, 121, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261223-1204-es3-a6ce30fe-rerun2-2dc0c54f`.

## What ran

Run 2026-12-23, 12:04-12:50 UTC (the board's clock): rows 6, 10, 19-21, 26-28, 46, 48, 52-53, 84-85, 106, 118-119, 122 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=5,9,18-20,25-27,45,47,51-52,83-84,105,117-118,121`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-a6ce30fe` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17130312 2dc0c54f48c4bcafee00471a48e82bfe9df755d2d3934d02bc74c10c15144cc2 x2/es3-a6ce30fe/zephyr/zephyr.bin
52243256 a032447d573fb0d850c805b24ce88b920da79c093995b576dde56699547656d8 x2/es3-a6ce30fe/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-a6ce30fe.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203476 KB       256 MB     77.62%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit a6ce30feb0cba4ef56ebbcc0b9fc1d1e60285fa0 --out $IMX8MP_OUT`: 14 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261223-1204-es3-a6ce30fe-rerun2-2dc0c54f`, gitignored), one call per entry (`N` = 5, 9, 18, 19, 20,
25, 26, 27, 45, 47, 51, 52, 83, 84, 105, 117, 118, 121, in order; the next call started only after the previous one
ended with wrapper rc 0 or 4):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-a6ce30fe/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_PING=ssh X2_KEEP_KEY=1 \
  timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- `BOARD_UART` was the console bridge's RFC 2217 address, so `board.sh` captured each boot's console itself.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- No entry needed the host `timeout`. ssh came back by itself after every reset; nothing was typed into the
  console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec`, apart from board.sh's own
  lease file and the kept key (`X2_KEEP_KEY=1`: after every entry the persisted `authorized_keys` was put back as
  it was).
- The image was built on the task machine at the commit above (stage 1 from the dependency cache's VK-GL-CTS tree
  at its pin, then `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-a6ce30fe 'dEQP-GLES3.info.*'
  --table tools/cts/imx8mp-gles3-tree.txt`, rc=0). The loader and the record tool were compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`, outside the tree.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08de,001800c9,0000002e back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00260129,00000041 back_after=65s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0818,000000fc,00000030 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,00000108,00000030 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b2,000b015b,00000013 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,00000438,00000000 back_after=423s (kexec-dev: a development run, never a row)
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0815,0000022a,00000000 back_after=686s (kexec-dev: a development run, never a row)
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0882,00000561,00000000 back_after=370s (kexec-dev: a development run, never a row)
board.sh x2 e45 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0870,00000258,00000000 back_after=65s (kexec-dev: a development run, never a row)
board.sh x2 e47 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0870,00000258,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0878,003e031e,00000000 back_after=100s (kexec-dev: a development run, never a row)
board.sh x2 e52 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0842,000202b6,00000009 back_after=48s (kexec-dev: a development run, never a row)
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,00000080,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000062,000e0000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e105 rc=4 verdict=done_stopped boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08dc,0000008d,00010000 back_after=127s (kexec-dev: a development run, never a row)
board.sh x2 e117 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e118 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e121 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0838,0000003c,00000000 back_after=40s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e5 | 0 | done | 0 | 51s | - | 0 | 271 | 201 | 24 | 46 | 0 | - |
| e9 | 0 | done | 0 | 65s | - | 0 | 400 | 297 | 38 | 65 | 0 | - |
| e18 | 0 | done | 0 | 44s | - | 0 | 300 | 252 | 0 | 48 | 0 | - |
| e19 | 0 | done | 0 | 40s | - | 0 | 312 | 264 | 0 | 48 | 0 | - |
| e20 | 0 | done | 0 | 47s | - | 0 | 377 | 347 | 11 | 19 | 0 | - |
| e25 | 0 | done | 0 | 423s | - | 0 | 1080 | 1080 | 0 | 0 | 0 | - |
| e26 | 0 | done | 0 | 686s | - | 0 | 554 | 554 | 0 | 0 | 0 | - |
| e27 | 0 | done | 0 | 370s | - | 0 | 1377 | 1377 | 0 | 0 | 0 | - |
| e45 | 0 | done | 0 | 65s | - | 0 | 600 | 600 | 0 | 0 | 0 | - |
| e47 | 0 | done | 0 | 55s | - | 0 | 600 | 600 | 0 | 0 | 0 | - |
| e51 | 0 | done | 0 | 100s | - | 0 | 860 | 798 | 62 | 0 | 0 | - |
| e52 | 0 | done | 0 | 48s | - | 0 | 705 | 694 | 2 | 9 | 0 | - |
| e83 | 0 | done | 0 | 41s | - | 0 | 128 | 128 | 0 | 0 | 0 | - |
| e84 | 0 | done | 0 | 35s | - | 0 | 112 | 98 | 0 | 0 | 14 | - |
| e105 | 4 | done_stopped | 0 | 127s | - | 0 | 142 | 141 | 0 | 0 | 1 | - |
| e117 | 0 | done | 0 | 55s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e118 | 0 | done | 0 | 52s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e121 | 0 | done | 0 | 40s | - | 0 | 60 | 60 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e5: none named
- e9: none named
- e18: none named
- e19: none named
- e20: none named
- e25: none named
- e26: none named
- e27: none named
- e45: none named
- e47: none named
- e51: none named
- e52: none named
- e83: none named
- e84: none named
- e105: none named
- e117: none named
- e118: none named
- e121: none named

## Resets and hangs

- e105 (`verdict=done_stopped`): dEQP ended the session itself after
  `dEQP-GLES3.functional.texture.units.all_units.only_cube.1` returned ResourceError (`deqp: done: ... complete=0`);
  the cases of entry 105 after it never began and are NoResult in `cases.tsv`. The image's own SoC reset ended the boot.
- WDOG1 e26: the entry ended on a WDOG1 reset (rc=0 verdict=done resets=0 back_after=686s); last case dEQP-GLES3.functional.shaders.builtin_functions.precision.reflect.highp_fragment.vec2

## Console

Captured by `board.sh` (`BOARD_UART`), one `console.txt` per run under `$REC`.
`tools/cts/imx8mp-console-scan.py` over the eighteen consoles: `recoveries 0` on every row; a finish line
(`deqp: summary: N cases begun, N with a result, 0 without`) on every row but entry 26, whose console ends with the
image's watchdog bound (`!! NO FINISH row 26 (watchdog end)`, last result
`dEQP-GLES3.functional.shaders.builtin_functions.precision.reflect.highp_fragment.vec2`): its cases after that one
are NoResult in `cases.tsv`. No `GC7000 stall dump` and no `recover:` line. Linux came back to its login prompt
after each entry.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
