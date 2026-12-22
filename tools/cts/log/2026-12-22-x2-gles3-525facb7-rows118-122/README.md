<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-525facb7, rows 118-122 (entries 117-121)

commit 525facb72b8433c97c66039b9493c2051011835e

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-22, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-22-x2-gles3-525facb7-rows118-122`, rows 118-122 of `tools/cts/imx8mp-gles3-tree.txt` (entries 117-121, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261222-0009-es3-525facb7-tf-bfe86c6c`.

## Why this ran

Pull request #30778 (branch `vivante/unk008a0`) changes the word written to the GC7000UL register
`VS_HALTI5_UNK008A0`: field C was Mesa etnaviv's `0x110 / vs_output_count` for every count; from two outputs on
it becomes `0x44 / vs_output_count` (at least 1), so ten outputs give `0x0061000e` instead of Mesa's `0x01b1000e`
(`src/vivante/shader.rs` `vs_halti5_unk008a0` on that branch). The question was whether that is safe for vertex
shaders with ten or more outputs, the shapes of the gc-vs-outputs-14 family
(`tools/cts/x2-gles3-families/gc-vs-outputs-14.txt`, `tests/gc_vs_outputs_14.rs`), which all sit in entries
117 (`transform_feedback.array.interleaved`), 118 (`array.separate`) and 121 (`random_full_array_capture`);
119 and 120 are the other `transform_feedback` groups, run alongside.

The two arms of the comparison, one image each, the same entries, the same session, back to back on the board:

- the pull request's head `bd2f1a43`, the new word: `2026-12-22-x2-gles3-bd2f1a43-rows118-122`;
- this slice: origin/main's tip `525facb7`, Mesa's word (the control). Its product code is the pull request's base
  `9447dce3`; the commit between them adds a record slice only.
  Both contain `2eea2c2d` (the staged vertex arrays share one stream, the earlier gc-vs-outputs-14 fix).

## What ran

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-525facb7` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17076448 bfe86c6c48d4d5a967c76d28b39eec0818a73f618651735ce7fdb49665601482 x2/es3-525facb7/zephyr/zephyr.bin
51404992 4cb63ff5285bf222de0cc1f01ec5ba0489f4ca1985272332b61a4542866397e6 x2/es3-525facb7/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-525facb7.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203424 KB       256 MB     77.60%
```

The image was built on the task machine in a worktree of the commit above: stage 1 once from the dependency
cache's VK-GL-CTS tree at the pin (`93bca01`) given as `CTS`, then
`IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-<sha8> 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(`rc=0`). `tools/cts/imx8mp-gles3-preflight.sh --board x2` ended `preflight: all ok` before the first entry.
The loader and the record tool came from `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`, outside the tree.

The run, knob names only (values come from the environment; `$REC` is `records/x2/20261222-0009-es3-525facb7-tf-bfe86c6c`, gitignored), one call per
entry (`N` = 117 ... 121, in order; the next call started only after the previous one ended with wrapper rc 0 or 4
and a finish line):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-<sha8>/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_PING=ssh X2_KEEP_KEY=1 \
  timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- `BOARD_UART` was the console bridge's RFC 2217 address, so `board.sh` captured each boot's console itself.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- No entry needed the host `timeout`. ssh came back by itself after every reset; nothing was typed into the
  console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec`, apart from board.sh's own
  lease file and the kept key (`X2_KEEP_KEY=1`: the persisted `authorized_keys` was put back as it was).

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e117 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=18 record=594b083a,000c00b1,00000000 back_after=91s (kexec-dev: a development run, never a row)
board.sh x2 e118 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=18 record=594b083a,000c00b1,00000000 back_after=94s (kexec-dev: a development run, never a row)
board.sh x2 e119 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e120 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08be,000000ff,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e121 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=16 record=594b0838,00090033,00000000 back_after=70s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e117 | 4 | done_with_resets | 18 | 91s | - | 0 | 189 | 177 | 12 | 0 | 0 | - |
| e118 | 4 | done_with_resets | 18 | 94s | - | 0 | 189 | 177 | 12 | 0 | 0 | - |
| e119 | 0 | done | 0 | 51s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e120 | 0 | done | 0 | 55s | - | 0 | 255 | 255 | 0 | 0 | 0 | - |
| e121 | 4 | done_with_resets | 16 | 70s | - | 0 | 60 | 51 | 9 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e117: none named
- e118: none named
- e119: none named
- e120: none named
- e121: none named

`cases.tsv` names every case from its console line: 849 Pass, 33 Fail, none NotSupported, none NoResult.
Every Fail is "Result comparison failed" and every one had GPU recoveries (see Console):

- e117: 12 Fail, `transform_feedback.array.interleaved.triangles.{lowp,mediump,highp}_{mat3,mat3x4,mat4,mat4x3}`;
- e118: 12 Fail, the same 12 types under `transform_feedback.array.separate.triangles.*`;
- e121: 9 Fail: `random_full_array_capture.interleaved.points.1`, `random_full_array_capture.interleaved.points.3`, `random_full_array_capture.interleaved.triangles.5`, `random_full_array_capture.interleaved.triangles.7`, `random_full_array_capture.interleaved.triangles.8`, `random_full_array_capture.interleaved.triangles.9`, `random_full_array_capture.separate.triangles.1`, `random_full_array_capture.separate.triangles.7`, `random_full_array_capture.separate.triangles.9`;
- e119 and e120: every case passed.

## Console

Captured by `board.sh` (`BOARD_UART`), one `console.txt` per run under `$REC`.
`tools/cts/imx8mp-console-scan.py` over the five consoles: `recoveries 18` on rows 117 and 118, `recoveries 16`
on row 121, `recoveries 0` on rows 119 and 120, a finish line on every row and no `NO FINISH` line. Each recovery
reads `E: === GC7000 stall dump: fence timeout ===`, then `E: recover: GPU reset and re-initialised ...`. All 52
recoveries fell in the 33 failing cases; no passing case had one. The image recovered each time, and each entry
ended with the image's own SoC reset (`I: sample done (-1): resetting the SoC` for e117, e118 and e121,
`(0)` for e119 and e120), not by the watchdog expiring; Linux came back to its login prompt after each. `rc=4
verdict=done_with_resets` in the verdict lines counts those GPU recoveries, not a board reset.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
