<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 1-13 (entries 0-12)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-01, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-x2-05769bf2-rows01-13`, rows 1-13 of `tools/cts/imx8mp-gles3-tree.txt` (entries 0-12, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261201-0924-es3-05769bf2-rows01-13-851891a6`.

## What ran

Run 2026-12-01, 09:25-09:40 UTC (the board's clock): rows 1-13 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=0-12`), one boot per entry.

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

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 05769bf2c24a00a8c69c608c2310c0edab3f807c --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows01-13-<image sha8>`):

```
TREE_ROWS=0-12 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0814,0000012a,00000000 back_after=40s containers_stopped=<container> (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b082e,000002b7,00000000 back_after=54s containers_stopped=<container> (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b087a,001802c5,00000000 back_after=87s containers_stopped=<container> (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,0007013d,0000004c back_after=54s containers_stopped=<container> (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08cc,00220100,00000064 back_after=55s containers_stopped=<container> (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08de,003c00a5,0000002e back_after=51s containers_stopped=<container> (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ce,00600106,00000021 back_after=61s containers_stopped=<container> (kexec-dev: a development run, never a row)
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b089a,000100ec,00000000 back_after=35s containers_stopped=<container> (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08dc,00310152,0000000b back_after=49s containers_stopped=<container> (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,006a00e5,00000041 back_after=65s containers_stopped=<container> (kexec-dev: a development run, never a row)
board.sh x2 e10 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0848,000001c4,00000000 back_after=51s containers_stopped=<container> (kexec-dev: a development run, never a row)
board.sh x2 e11 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08b4,000000fa,00000000 back_after=39s containers_stopped=<container> (kexec-dev: a development run, never a row)
board.sh x2 e12 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0848,000201c2,00000000 back_after=55s containers_stopped=<container> (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e0 | 0 | done | absent | 40s | - | 0 | 298 | 298 | 0 | 0 | 0 | - |
| e1 | 0 | done | absent | 54s | - | 0 | 695 | 695 | 0 | 0 | 0 | - |
| e2 | 0 | done | absent | 87s | - | 0 | 733 | 709 | 24 | 0 | 0 | - |
| e3 | 0 | done | absent | 54s | - | 0 | 400 | 317 | 7 | 76 | 0 | - |
| e4 | 0 | done | absent | 55s | - | 0 | 390 | 256 | 34 | 100 | 0 | - |
| e5 | 0 | done | absent | 51s | - | 0 | 271 | 165 | 60 | 46 | 0 | - |
| e6 | 0 | done | absent | 61s | - | 0 | 391 | 262 | 96 | 33 | 0 | - |
| e7 | 0 | done | absent | 35s | - | 0 | 237 | 236 | 1 | 0 | 0 | - |
| e8 | 0 | done | absent | 49s | - | 0 | 398 | 338 | 49 | 11 | 0 | - |
| e9 | 0 | done | absent | 65s | - | 0 | 400 | 229 | 106 | 65 | 0 | - |
| e10 | 0 | done | absent | 51s | - | 0 | 452 | 452 | 0 | 0 | 0 | - |
| e11 | 0 | done | absent | 39s | - | 0 | 250 | 250 | 0 | 0 | 0 | - |
| e12 | 0 | done | absent | 55s | - | 0 | 452 | 450 | 2 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e0: none named
- e1: none named
- e2: none named
- e3: none named
- e4: none named
- e5: none named
- e6: none named
- e7: none named
- e8: none named
- e9: none named
- e10: none named
- e11: none named
- e12: none named

## Console

Not captured by `tools/board.sh` (`BOARD_UART` unset): the X2's UART2 reached this session only through
connected's serial-console lease of the console resource (target `x2-console`, read through the console
MCP), which holds the bridge's one client connection. That console was read, never written, and nothing
from it is committed (no `console.txt`, `e<NN>.console.txt` or `console-scan.txt`).

How it was read: each entry's span was searched with the regular expression `recovering the GPU \(|gc_wdog_arm:
(FAILED|feeding bound|proof)|deqp: summary...`, one search per entry, each starting where the previous entry's
summary ended. The two recovery strings are those `tools/cts/imx8mp-console-scan.py` counts (`gc_render.c`'s
"recovering the GPU (...)" and the watchdog end lines of `gc_wdog_arm.c`). Each search matched the entry's
own summary line first.

- e00, e01 and e07-e12: searched in the slice's own boots (above). The console MCP keeps the last 1 MiB, and
  e02-e05 and the start of e06 had dropped out of it before they were searched (searched from the end of
  e01's summary, the first match was e06's summary at the oldest byte still held).
- e02-e06: so these five entries were booted once more right after the slice (09:41-09:47 UTC, the same image
  and runner, `TREE_ROWS=2-6`, a separate gitignored record that is **not** merged into this slice), with
  each span searched before it dropped out. Their five records came back word for word as in the slice
  (`594b087a,001802c5,00000000`, `594b08e0,0007013d,0000004c`, `594b08cc,00220100,00000064`,
  `594b08de,003c00a5,0000002e`, `594b08ce,00600106,00000021`; `back_after` 84, 56, 49, 50, 60 s).

**No GPU recovery and no watchdog end was printed in any of the 13 entries** (in the slice's boots for
e00, e01, e07-e12 and the end of e06; in the second boots for e02-e06). Each entry printed the dEQP totals
and its summary line; the 13 summary lines agree with the record words and `results.tsv`:

```
e00 deqp: summary: 298 cases begun, 298 with a result, 0 without   (done: 298 passed, 0 failed, 0 not supported)
e01 deqp: summary: 695 cases begun, 695 with a result, 0 without   (done: 695 passed, 0 failed, 0 not supported)
e02 deqp: summary: 733 cases begun, 733 with a result, 0 without   (done: 709 passed, 24 failed, 0 not supported)
e03 deqp: summary: 400 cases begun, 400 with a result, 0 without   (done: 317 passed, 7 failed, 76 not supported)
e04 deqp: summary: 390 cases begun, 390 with a result, 0 without   (done: 256 passed, 34 failed, 100 not supported)
e05 deqp: summary: 271 cases begun, 271 with a result, 0 without   (done: 165 passed, 60 failed, 46 not supported)
e06 deqp: summary: 391 cases begun, 391 with a result, 0 without   (done: 262 passed, 96 failed, 33 not supported)
e07 deqp: summary: 237 cases begun, 237 with a result, 0 without   (done: 236 passed, 1 failed, 0 not supported)
e08 deqp: summary: 398 cases begun, 398 with a result, 0 without   (done: 338 passed, 49 failed, 11 not supported)
e09 deqp: summary: 400 cases begun, 400 with a result, 0 without   (done: 229 passed, 106 failed, 65 not supported)
e10 deqp: summary: 452 cases begun, 452 with a result, 0 without   (done: 452 passed, 0 failed, 0 not supported)
e11 deqp: summary: 250 cases begun, 250 with a result, 0 without   (done: 250 passed, 0 failed, 0 not supported)
e12 deqp: summary: 452 cases begun, 452 with a result, 0 without   (done: 450 passed, 2 failed, 0 not supported)
```

(Every entry also printed `complete=1` and `0 warnings`.) `resets=absent` is `board.sh`'s; the recovery
count above is from the MCP read, not from a `console-scan.txt`. Every run ended with the image's own reset,
so WDOG1 expiring on a hung image is still not observed on the X2.

## Session notes

- **Board.** The Armadillo-X2 stands in for the Verdin iMX8M Plus, off the farm since 2026-11-16 (owner's rule
  of 2026-11-27). The image is the campaign commit's (`05769bf2`, "Running a GLES3 slice on the Armadillo-X2"
  in the recipe), built for `armadillo_x2/mimx8ml8/a53` (`IMX8MP_BOARD=x2`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`,
  `gc_wdog_arm: armed` in the image) from a clean worktree of `05769bf2`, with a gles3 stage 1 built in the
  same session from VK-GL-CTS `93bca01`. Its sha256 `851891a6` is the same as the image of the first run of
  this slice (2026-11-30, not merged), and so are the stage 1 library and table lines above. The runner and
  the loader `kexec_zephyr` and `snvs_lpgpr` come from the integration tip `77e6b329` with this commit's self-test change (the loader compiled with
  `aarch64-zephyr-elf-gcc -c` and linked with `aarch64-zephyr-elf-ld`, no lld on the host). `board.sh` read
  the image's build as `YAKOGL_SAMPLE_TREE=05769bf2c`, `YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`,
  footprint 239,476,736 bytes (inside the 256 MiB crash window).
- **The board's container.** The X2 now autostarts one podman container, which the readiness read refuses.
  The run set `X2_STOP_APPS=1` (`tools/board.sh` header): before each jump `podman stop -t 5` of that one
  container, its undo `podman start` recorded first; after each return it was not running and the recorded
  undo started it again (`app_back=... undo run once ..., rc 0, running now` in all 13 `meta.txt`). Its name is
  written `<container>` here (the redactor's form). Nothing else on the board was changed.
- **Runner knobs** (`tools/cts/imx8mp-gles3-board.sh`): `X2_PING=ssh`, `X2_KEEP_KEY=1` and `X2_STOP_APPS=1`,
  besides `TREE_ROWS=0-12 NAMES=0`, and `RUN_BOUND=800` (set as the plan asked; `board.sh x2` does not read
  it). The wrapper ran under `timeout 11700` with a host-side guard that would have stopped it after 900 s
  without a new `=== e` line; neither fired. The wrapper printed `X2_KEEP_KEY: the persisted
  /root/.ssh/authorized_keys is back as it was`.
- **Per entry** (`meta.txt` timeline; wall time from the `=== eNN` line to its `rc=` line, staging and the
  record read included; Linux uptime when the record was read after the return):

  | entry | start (UTC) | ping lost | ssh back | Linux uptime at the read | wall |
  |---|---|---|---|---|---|
  | e00 | 09:25:00 | 8 s | 38 s | 21 s | 51 s |
  | e01 | 09:25:53 | 8 s | 53 s | 16 s | 64 s |
  | e02 | 09:27:00 | 9 s | 85 s | 21 s | 96 s |
  | e03 | 09:28:39 | 8 s | 53 s | 19 s | 64 s |
  | e04 | 09:29:47 | 9 s | 54 s | 21 s | 64 s |
  | e05 | 09:30:55 | 9 s | 39 s | 20 s | 60 s |
  | e06 | 09:31:59 | 9 s | 54 s | 21 s | 70 s |
  | e07 | 09:33:14 | 9 s | 24 s | 17 s | 44 s |
  | e08 | 09:34:03 | 9 s | 39 s | 22 s | 58 s |
  | e09 | 09:35:08 | 9 s | 55 s | 18 s | 74 s |
  | e10 | 09:36:28 | 8 s | 39 s | 22 s | 62 s |
  | e11 | 09:37:39 | 8 s | 38 s | 18 s | 50 s |
  | e12 | 09:38:39 | 8 s | 54 s | 22 s | 66 s |

  The 13 rows took 14 min 45 s (`=== e00` at 09:25:00, `=== e12 rc=0` at 09:39:45 UTC). No row came near
  the 600 s WDOG1 window or `board.sh`'s 1500 s bound: no entry of this slice needs re-splitting.
- **No pass 2 (failure names).** Every row with fails is at or below 160 (e02 24, e03 7, e04 34, e05 60,
  e06 96, e07 1, e08 49, e09 106, e12 2), so pages could name them all, but at four names a page that is
  about 98 more boots (about 1 h 40 min). The rows keep their counts and the names are left to a later
  session (pass 2 with `NAMES` unset, `TREE_ROWS=0-12`, the same `$REC`), or to a captured console.
- **What the counts say.** 5,367 cases begun, 4,657 Pass, 379 Fail, 331 NotSupported, 0 other, 0 without a
  result. The Verdin's `9bc82915` slice of the same rows (`2026-11-imx8mp-gles3-9bc82915-rows01-13`) is a
  different commit and is not compared here.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
