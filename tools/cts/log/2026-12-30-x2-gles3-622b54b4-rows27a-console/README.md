<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 row 27 part a (entry 26, builtin precision dot to mul) at 622b54b4, console read

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-30-x2-gles3-622b54b4-rows27a-console`, part a of row 27 of `tools/cts/imx8mp-gles3-tree.txt` as it is at the
commit above (entry 26, counted from 0 as the selector does), one crash-route kexec. The Toradex Verdin iMX8M Plus is
off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never a row") are rows of
this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3 slice on the Armadillo-X2". Its
other half is the slice `2026-12-30-x2-gles3-622b54b4-rows27b-console`; the two together hold every case of row 27 once.

Records (gitignored): `records/x2/20261230-1653-es3-622b54b4-rows27a-console-162bb16d`.

## Why this part ran again

Plan #265 (issue #24), item x2e27. Row 27 does not fit the image's 600 s watchdog window in one boot, so it runs in two
parts; the README of `2026-12-28-x2-gles3-622b54b4-rows27a` says how the entry is split. That run had no console:
its resets are unread, and its `cases.tsv` leaves out the cases the filter selects outside
`tools/cts/gles3-mustpass.txt`. This run is the same image with the console read, so every case has its own status line
and the GPU recoveries are counted. The split is the one of 2026-12-28, not the later split of main's table.

## What ran

Run 2026-12-30, 16:53-17:02 UTC (the host's clock): part a of row 27 (`TREE_ROWS=26`), one boot.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-622b54b4-r27a` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17195984 162bb16dd4762edb2ffe0b0264e404c87619c30bf0ee0ff98c376c923a2ad161 x2/es3-622b54b4-r27a/zephyr/zephyr.bin
53017664 e995fe061d3fa304debeaf3b3e0259685055f285881251a5f38392f466c2fd70 x2/es3-622b54b4-r27a/zephyr/zephyr.elf
37488 c311858ea68a789eb4566dd33c93a48aff13d532a856f26a036aecaeef81ecd6 x2/es3-622b54b4-r27a.table.conf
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

The `zephyr.bin` and the table fragment have the sha256 of the 2026-12-28 image of this part: they were built again
from a clean detached worktree of the commit, from the commit's own 133-entry table with entry 26 cut at
`precision.normalize.*`. Stage 1 came from the dependency cache's VK-GL-CTS tree at its pin (`93bca01`, with its external
sources) given as `CTS`: `IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0); then
`IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-622b54b4-r27a 'dEQP-GLES3.info.*' --table <split table>`
(rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`). The loader and the record tool
(`X2_TOOLS`, outside the tree) came from the commit's `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu -O2 -ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`. The scripts that ran the session are those of main's `bc96cf3bd`.

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 622b54b415788fb191783ee8fd29db6485bb0d72`, with this part's
image under the name the preflight looks for and the board read over ssh: 14 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is the records directory above):

```
TREE_ROWS=26 NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4-r27a/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_TOOLS=<loader dir> \
  X2_PING=ssh X2_KEEP_KEY=1 timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
# $REC/tree.txt: the filters of this part's table
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
IMX8MP_BOARD=x2 python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 27 --table <split table> ...
```

The slice writer knows whole rows only, so it wrote `2026-12-30-x2-gles3-622b54b4-rows27-27` outside the tree; the name, the scope and
this README were then set to the part's. The watchdog bound is the image's own 600 s, unchanged. The host `timeout` was
not needed. `X2_KEEP_KEY=1` put the persisted `authorized_keys` back after the run. Nothing was typed into the console,
and nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec` apart from that file and board.sh's own lease
file.

Times: 515 s from the jump to ssh (513 s on 2026-12-28 without the console), 481 s of board time for the entry by the time stamps
of the console (`imx8mp-console-scan.py`), 530 s of wall time on the host with staging and tally.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0814,000001aa,00000000 back_after=515s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e26 (part a) | 0 | done | 0 | 515s | - | 0 | 426 | 426 | 0 | 0 | 0 | - |

## Not-pass list

- e26 part a: none. The console has a Pass line for every case begun, and the record counts no other status.

The entry did not hang, did not reset the GPU and did not end through the watchdog's expiry. The record is the same words as
`2026-12-28-x2-gles3-622b54b4-rows27a`, and every mustpass case has the status it has there.

## Console

Captured by `board.sh x2` itself from `BOARD_UART` (`tools/uart_rfc2217.py capture`), from before the jump to Linux's
start after the image's reset. So no outside console tool held the bridge, no reply had to be joined and no split was
needed: the run's `console.txt` holds this boot only, and `board.sh` read `resets=0` from it. The console is not copied
into the slice (it prints addresses).

- It ends `deqp: summary: 426 cases begun, 426 with a result, 0 without`, the record's counts
  (`imx8mp-gles3-slice.py` checked them against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py`: a finish line and `recoveries 0`; no `GC7000 stall dump` or `recover:` line.
- The entry ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then printed `reset cause:
  watchdog`, which is how that reset reads on this board).

## The slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads. The slice is `listed=all`: `cases.tsv` lists every case
the console shows, each with the status of its `deqp:` line, those outside `tools/cts/gles3-mustpass.txt` included (cases
of `dot`, `faceforward`, `inverse`, `log`, `max`, `min`). `tally-results.tsv` is
`board.sh x2 tally`'s `results.tsv` (renamed: a `listed=all` slice holds no `results.tsv`), beside `rows.md` and
`e26.meta.txt` (the run's timeline). The scope is written as "part a of row 27" and not as `rows 27`, so that the views
do not read this half as the whole row.
