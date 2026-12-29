<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9ec4c734, rows 30 (entry 29)

commit 9ec4c7345e47f6474e12f551674b47f95259ef34

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-25, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-25-x2-gles3-9ec4c734-derivate`, rows 30 of `tools/cts/imx8mp-gles3-tree.txt` (entry 29, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261225-1937-es3-9ec4c734-derivate-bfbae4a4`.

## What ran

Run 2026-12-25, 19:37-19:40 UTC (the board's clock): row 30 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=29-29`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-9ec4c734` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17163216 bfbae4a4b89d9c4521d37f32ad65643b7ccfba29a36a292a490057375681ef82 x2/es3-9ec4c734/zephyr/zephyr.bin
52637912 b16715e4857831ff9e8a68f5d86d6360aefbcd82c7f0a666d82deabc46188a90 x2/es3-9ec4c734/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-9ec4c734.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203508 KB       256 MB     77.63%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 9ec4c7345e47f6474e12f551674b47f95259ef34 --out $IMX8MP_OUT`: 14 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261225-1937-es3-9ec4c734-derivate-bfbae4a4`, gitignored), one call for the one entry:

```
TREE_ROWS=29 NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9ec4c734/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_PING=ssh X2_KEEP_KEY=1 \
  timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- Why this slice: the rerun of the `shaders.derivate` entry (item x2-rerun-4 of plan #511, issue #24, family
  gc-derivate-float-surface) from the origin/main tip above, which contains `510e973de` ("shaderc vivante: a
  shader that needs both wide128 planes and the wide128 RT planes compiles with both"). It redoes x2-rerun-3,
  whose slice `2026-12-24-x2-gles3-5e3e4360-derivate` never reached origin/main. The
  `shaders.derivate.*.texture.float_{fastest,nicest}.*_highp` cases failed in
  `2026-12-23-x2-gles3-69b037b9-x2rerun` (entry 29).
- `BOARD_UART` was the console bridge's RFC 2217 address, so `board.sh` captured the boot's console itself. The
  lease's console tool was not used, so the bridge stayed free for `board.sh`.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- The entry did not need the host `timeout`. ssh came back by itself after the reset; nothing was typed into the
  console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec`, apart from board.sh's own
  lease file and the kept key (`X2_KEEP_KEY=1`: after the entry the persisted `authorized_keys` was put back as
  it was).
- The image was built on the task machine at the commit above (stage 1 from the dependency cache's VK-GL-CTS tree
  at its pin, then `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-9ec4c734 'dEQP-GLES3.info.*'
  --table tools/cts/imx8mp-gles3-tree.txt`, rc=0). The loader and the record tool were compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`, outside the tree.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e29 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00780450,00000000 back_after=86s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e29 | 0 | done | 0 | 86s | - | 0 | 1224 | 1104 | 120 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e29: none named

## Resets and hangs

The entry did not hang, and did not reset the GPU or end through the watchdog's expiry.

## Console

Captured by `board.sh` (`BOARD_UART`), one `console.txt` under `$REC`.
`tools/cts/imx8mp-console-scan.py` over it: `recoveries 0` and the finish line
(`deqp: summary: N cases begun, N with a result, 0 without`). No `GC7000 stall dump` and no
`recover:` line. The entry ended by the image's own SoC reset, and Linux came back to ssh after it.

The console file is not copied here, because it prints addresses. `cases.tsv` holds every case's status.

Not-pass cases (case prefix, the console's reason text):

- `shaders.derivate.*.{fbo_msaa2,fbo_msaa4,fastest.fbo_msaa4,nicest.fbo_msaa4,texture.msaa4}.*`: "Runtime check
  failed: 'gl.checkFramebufferStatus(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE'" (multisample renderbuffers,
  plan #288's; family gc-derivate-msaa4, recorded only).

`shaders.derivate.*.texture.float_{fastest,nicest}.*_highp` pass; they failed in
`2026-12-23-x2-gles3-69b037b9-x2rerun`.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
