<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 68-72 (entries 67-71), Armadillo-X2

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Entry 66 ran in the same session (12 begun, 12 pass, 0 fail) but is not part of this slice: the current record of entry 66 is `../2026-11-16-imx8mp-gles3-05769bf2-rows58-67`, so each entry has one record. This slice is current: entries 67-71 have no other record.

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP, with `tools/board.sh x2`
(crash-route kexec; `board.sh` labels it `DEV`, rows here by the owner's decision of 2026-11-27). The slice is
rows 68-72 of `tools/cts/imx8mp-gles3-tree.txt` (`TREE_ROWS=67-71`, entries counted from 0); row 72 (entry 71)
is the last of the range. Run 2026-12-08, 20:43-22:22 UTC (the host's clock), about 99 min of board time
(cap 150 min). Procedure: `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3 slice on the Armadillo-X2";
`X2_PING=ssh X2_KEEP_KEY=1`, `BOARD_UART` unset, two passes (rows with `NAMES=0`, then the name pages).

Image: rebuilt in this session from a clean worktree of `05769bf2` (the shared deps had no stage 1):
gles3 stage 1 from VK-GL-CTS `93bca01`, then `IMX8MP_BOARD=x2 imx8mp-deqp-build.sh --gles3 es3-05769bf2
'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`. `zephyr.bin` is 16,593,552 bytes, sha256
`464ea9ed...`, the same as the `rows17-34` and `rows52-57` builds; it carries `gc_wdog_arm: armed`
(`CONFIG_GC_BOARD_WDOG_SELF_ARM=y`). The runner and the loaders (`kexec_zephyr` linked with
`aarch64-zephyr-elf-ld`, `snvs_lpgpr`) are from the integration tip `5b42b1af6`. Preflight: `preflight: all ok`.
`DEQP_CASELIST` was not set, so CRC names resolve against the mustpass list only.

## Verdict lines

All five entries (`verdicts.txt` has these and every name page's line):

```
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b088c,00ab002f,0000000c back_after=149s (kexec-dev: a development run, never a row)
board.sh x2 e68 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0914,55555555,00000055 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e69 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e70 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00020026,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e71 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000c001c,00000000 back_after=33s (kexec-dev: a development run, never a row)
```

Every row is `verdict=done`, `boot_verdict=complete`, `resets=absent` (0 resets). Of the name pages
(37: 33 of e67, 1 of e70, 3 of e71) 36 are `done` with 0 resets; the exception is one page:

```
board.sh x2 e67-p32 rc=4 verdict=died_after=render_step_ring boot=kexec-dev DEV boot_verdict=complete result=record:PROGRESS resets=absent record=594b050b,00000108,000000cf back_after=145s (kexec-dev: a development run, never a row)
```

`e67-p32` is a name page (a full rerun of e67 under a selector that names four fails), not a row; it ended
`died_after=render_step_ring` (rc=4) with the board back after 145 s and `resets=absent`. The page was not
retried; its four names are missing, which is why e67 names 129 of its 171 fails. The entry's own row is
`done`.

## Per entry

Wall time is from the `=== eNN` line to its `rc=` line (staging and the record read included);
`back_after` is the jump to ssh.

| entry | row | wall | back_after | begun | pass | fail | n.s. | pages |
|---|---|---|---|---|---|---|---|---|
| e67 | 68 | 158 s | 149 s | 230 | 47 | 171 | 12 | 33 (p0-p32, 144-150 s each, 20:51-22:17) |
| e68 | 69 | 44 s | 34 s | 20 | 20 | 0 | 0 | - |
| e69 | 70 | 45 s | 35 s | 40 | 40 | 0 | - | - |
| e70 | 71 | 41 s | 33 s | 40 | 38 | 2 | 0 | 1 |
| e71 | 72 | 41 s | 33 s | 40 | 28 | 12 | 0 | 3 |

e67 (cube filtering) is the long entry: about 120 s in the image, far inside the 600 s WDOG1 window, so no
entry needs re-splitting. e67's 171 fails exceed the 160 names that 40 pages of four can hold; 129 are named
(the page cap was not reached: 33 pages ran, the last one died). 
`cases.tsv` lists the named fails that are mustpass cases (60 `Fail`); NotSupported cases (e67: 12) are
counted, not named.

## Console

`BOARD_UART` was unset, and the console resource (`x2-console`, read through the console MCP) held 0 bytes
for the whole session (`serial_status`: `bytes_buffered` 0, `current_offset` 0): the X2's UART2 was dark to
the lease, as in the earlier X2 slices' note that the image's console is not a proof. So **no GPU recovery
line and no watchdog line was observed, because no console line was observed at all**; the records have
`resets=absent` and the board returned after every jump. Every run ended with the image's own reset; WDOG1
expiring on a hung image was not seen.

## Not-pass names

`results.tsv` holds the failing names per entry (`imx8mp-gles3-merge.py --notpass` reads them): e67 129
(filtering.cube combinations and formats), e70 2 (`texture.format.sized.2d.rg32f_npot`, `rg32f_pot`), e71 12
(`texture.format.sized.2d.rgb32f_*`, `rgb32i_*` and the like).

## Console names, 2026-12-13

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP: one crash-route kexec per entry with tools/board.sh x2 (through tools/cts/imx8mp-gles3-board.sh, `NAMES=0`, `X2_PING=ssh X2_KEEP_KEY=1`), the 05769bf2 table image (sha256 `851891a6`, rebuilt byte-identical from 05769bf2 with stage 1 from VK-GL-CTS `93bca01`), the console of each run read through the console lease and cut with `tools/cts/x2-console-split.py`. The count records are unchanged; the page loop is not used, so the page selector's overlapping bit fields (pages 32 and up) do not matter. `eNN.console.txt` runs from the kernel's jump line to the image's own reset line (`I: sample done (-1): resetting the SoC`); the HH:MM:SS stamps are when the split tool ran, not the board's times. `results.tsv` names every failing case of the entry from its console, and `cases.tsv` is regenerated by `tools/cts/slices.py cases` (it lists only the cases of `tools/cts/gles3-mustpass.txt`; a failing case outside that list is named in `results.tsv` and the console only). `board.sh x2` printed `resets=unread` (no `BOARD_UART`); the recoveries were read from the console instead.

Verdict lines (verbatim from tools/board.sh x2; `back_after` is the jump to ssh):

```
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b088c,00ab002f,0000000c back_after=149s
```

| entry | console result | board time (jump to ssh back included) | GPU recoveries in the console | watchdog stop |
|---|---|---|---|---|
| e67 (row 68) | 230 begun, 47 pass, 171 fail, 12 not supported | 2 min 36 s | 0 | none |

No `recovering the GPU` or `stall dump` line, no `gc_wdog_arm: FAILED`, `re-init failed` or `deqp: fatal`; each run ended with `deqp: summary: ... 0 without` and the image's own reset.
