<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 86-90 (entries 85-89)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-08, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-x2-05769bf2-rows86-90`, rows 86-90 of `tools/cts/imx8mp-gles3-tree.txt` (entries 85-89, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261208-1834-es3-05769bf2-rows86-90-464ea9ed`.

## What ran

Run 2026-12-08, 18:34-18:39 UTC (the board's clock): rows 86-90 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=85-89`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 464ea9ed4fd53ad4714cf2c65e06be11989444d61fb9a311c03d3a0ea8bdb199 x2/es3-05769bf2/zephyr/zephyr.bin
43921624 2e3c05422524e7c8480d51af27f58aadde08c397b223ad1607a27c290161099e x2/es3-05769bf2/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows86-90-<image sha8>`):

```
TREE_ROWS=85-89 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00480000,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00480000,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00480000,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00480000,00000000 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00480000,00000000 back_after=36s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e85 | 0 | done | absent | 37s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e86 | 0 | done | absent | 36s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e87 | 0 | done | absent | 36s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e88 | 0 | done | absent | 32s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e89 | 0 | done | absent | 36s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e85: none named
- e86: none named
- e87: none named
- e88: none named
- e89: none named

### Case names

`cases.tsv` lists every mustpass case of e85-e89 as `Fail`. The names do not come from failure-name
pages (this record is `NAMES=0`, see "Session notes"); they follow from the record:

- each entry's filter selects 72 cases of `tools/cts/gles3-mustpass.txt` (`imx8mp-gles3-merge.py`'s
  `entry_cases`), and VK-GL-CTS `93bca01` has no `texture.shadow` case outside the mustpass (432 in
  `es3fTextureShadowTests.cpp`'s 3 sampler types x 6 filters x 8 compare functions x 3 depth formats,
  432 in the mustpass);
- each record says 72 begun, 0 Pass, 72 Fail, 0 NotSupported, 0 other (`594b0850,00480000,00000000`,
  and the image's own `deqp: done: 0 passed, 72 failed, 0 not supported, 0 warnings, complete=1`);
- the console of the five boots of 18:34-18:39 has no `deqp: <status>` line other than `Fail`.

So every case of these entries failed. The `detail` column is empty, as in the other count-table
slices. Every `deqp: Fail` line read on the console (in the first session, several dozen per entry)
carried `Fail (Failed to compile shader program at glsTextureTestUtil.cpp:411)`, after
`glCompileShader(5): online shaderc: the code generator refused this fragment shader:
Select(Unsupported("an ES 3.00 texture look-up (a shadow sampler, an integer result, a gradient, an
offset or a cube fetch) is not selected yet"))`: the GC7000UL online shader compiler does not select a
shadow-sampler look-up yet, so no shadow case reaches the GPU.

## Console

`BOARD_UART` was unset: the X2's UART2 reached this session only through connected's serial-console
lease of the console resource (target `x2-console`, read through the console MCP), which holds the
bridge's one client connection. It was read, never written, and nothing from it is committed (no
`console.txt`, `e<NN>.console.txt` or `console-scan.txt`).

Every boot of both sessions (see "Session notes") was searched before it left the MCP's 1 MiB buffer,
each search starting where the previous one ended (the oldest buffered offset was checked to be below
the search start), with `recovering the GPU|gc_wdog_arm: (FAILED|feeding bound|proof)|ZEPHYR
FATAL|FATAL ERROR|without a result, [1-9]`; the rerun's search also matched any `deqp: <status> dEQP`
line other than `Fail`. **No GPU recovery, no watchdog end, no fatal error and no case without a result
was printed.** Every image boot printed `deqp: summary: 72 cases begun, 72 with a result, 0 without` where
it was read, and ended with `I: sample done (-1): resetting the SoC` (U-Boot then says `reset cause:
watchdog`, the image's own reset, not a WDOG1 expiry). WDOG1 expiring on a hung image is still not
observed on the X2. One line of note, seen in three page boots of the first session (an e86, an e88
and an e89 page): `osal(gc): a free refused, memory kept (the first; the rest are counted): pending
frees: high-water 128/128, ...` with `I: osal: a free of <n> bytes was refused (-16); the memory is
kept`; the case continued and the run completed.

## Session notes

- **Two sessions, one record.** Session 1 (2026-12-08 16:20:57 to 17:43 UTC) ran pass 1 (`TREE_ROWS=85-89
  NAMES=0`, 16:20:57 to 16:26:48) and pass 2 (the name pages, one row at a time, 16:34:13 to the last page
  boot at 17:42:48): five rows and 18 pages a row (90 page boots), every line `rc=0 verdict=done ...
  resets=absent`, the same records as above. Its pass-1 verdict lines were the five above, with
  `back_after` 36, 32, 37, 35 and 37 s. The host that ran it was lost with its `records/` directory
  when the task moved to another machine, before the slice was written, so its names could not be
  committed. Session 2 rebuilt stage 1 and the image from `05769bf2` (the same sha256 as above and as
  `rows17-34` and `rows52-57`: `464ea9ed`) and reran pass 1 only, 18:34:40 to 18:39:04; this directory is
  session 2's record. A second pass 2 (about 70 min) did not fit the item's 120-minute board cap.
- **Board time** (the item's cap is 120 min): session 1 held the board 16:20:57 to 17:58:32 (its jumps
  ended 17:43; the board's log has a `persist_file` at 17:58, taken to be its key restore), at most
  98 min; session 2 4 min 24 s.
  At most 103 min in all. No `not_back`, no refused jump; the chain never stopped.
- **Per entry** (session 2, wall time from `=== eNN` to its `rc=` line, staging and the record read
  included; `back_after` is from the jump to ssh): e85 81 s (18:34:40 to 18:36:01, 37 s back; the first
  row also stages the loader), e86 44 s (36 s), e87 44 s (36 s), e88 40 s (32 s), e89 44 s (36 s).
  Session 1's name pages took 13-15 min a row (18 boots, about 45 s each). Every row is far inside the
  600 s WDOG1 window; no row needs re-splitting.
- **Runner knobs** (`tools/cts/imx8mp-gles3-board.sh`): `X2_PING=ssh`, `X2_KEEP_KEY=1`, `BOARD_UART` unset,
  `NAMES=0`. The image's `gc_wdog_arm: armed` marker was checked by the preflight. The loader
  `kexec_zephyr` and `snvs_lpgpr` were built from the tip checkout (`clang -c`, linked with
  `aarch64-zephyr-elf-ld.bfd`). Session 2's wrapper ended `X2_KEEP_KEY: the persisted
  /root/.ssh/authorized_keys is back as it was (sha256 008e2a2cd20c2f12)`.
- **The persisted key file between the sessions.** At the start of session 2 the persisted
  `/root/.ssh/authorized_keys` held one line more than the 1872-byte copy (sha256 `008e2a2c...`) that
  session 1's wrapper had kept, most likely the lease key of another client that drove the board
  18:00-18:16 UTC (the board's log shows its jumps and its key logging in after the 18:16 boot; the
  line was not kept, so this is inferred, not read).
  Its first 14 lines were that copy byte for byte; they were persisted again (the wrapper's own undo),
  the live file kept the session's key, and ssh was checked before the run.
- **What the counts say.** 360 cases begun, 0 Pass, 360 Fail: the whole of `texture.shadow` except
  `cube.nearest*` (e90, the next slice) fails at shader compile on the GC7000UL.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Console names, 2026-12-13

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP: one crash-route kexec per entry with tools/board.sh x2 (through tools/cts/imx8mp-gles3-board.sh, `NAMES=0`, `X2_PING=ssh X2_KEEP_KEY=1`), the 05769bf2 table image (sha256 `851891a6`, rebuilt byte-identical from 05769bf2 with stage 1 from VK-GL-CTS `93bca01`), the console of each run read through the console lease and cut with `tools/cts/x2-console-split.py`. The count records are unchanged; the page loop is not used, so the page selector's overlapping bit fields (pages 32 and up) do not matter. `eNN.console.txt` runs from the kernel's jump line to the image's own reset line (`I: sample done (-1): resetting the SoC`); the HH:MM:SS stamps are when the split tool ran, not the board's times. `results.tsv` names every failing case of the entry from its console, and `cases.tsv` is regenerated by `tools/cts/slices.py cases` (it lists only the cases of `tools/cts/gles3-mustpass.txt`; a failing case outside that list is named in `results.tsv` and the console only). `board.sh x2` printed `resets=unread` (no `BOARD_UART`); the recoveries were read from the console instead.

Verdict lines (verbatim from tools/board.sh x2; `back_after` is the jump to ssh):

```
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0850,00480000,00000000 back_after=36s
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0850,00480000,00000000 back_after=36s
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0850,00480000,00000000 back_after=39s
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0850,00480000,00000000 back_after=33s
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0850,00480000,00000000 back_after=37s
```

| entry | console result | board time (jump to ssh back included) | GPU recoveries in the console | watchdog stop |
|---|---|---|---|---|
| e85 (row 86) | 72 begun, 0 pass, 72 fail | 43 s | 0 | none |
| e86 (row 87) | 72 begun, 0 pass, 72 fail | 43 s | 0 | none |
| e87 (row 88) | 72 begun, 0 pass, 72 fail | 46 s | 0 | none |
| e88 (row 89) | 72 begun, 0 pass, 72 fail | 39 s | 0 | none |
| e89 (row 90) | 72 begun, 0 pass, 72 fail | 43 s | 0 | none |

No `recovering the GPU` or `stall dump` line, no `gc_wdog_arm: FAILED`, `re-init failed` or `deqp: fatal`; each run ended with `deqp: summary: ... 0 without` and the image's own reset.

All five entries fail the same way: every case is refused by the online shader compiler (`glCompileShader: online shaderc: the code generator refused this fragment shader: Select(Unsupported("an ES 3.00 texture look-up (a shadow sampler, an integer result, a gradient, an offs...`), 72 times per entry; the failing cases are `dEQP-GLES3.functional.texture.shadow.*`.
