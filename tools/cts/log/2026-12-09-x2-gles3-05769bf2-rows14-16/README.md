<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 14-16 (entries 13-15)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-09, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-09-x2-gles3-05769bf2-rows14-16`, rows 14-16 of `tools/cts/imx8mp-gles3-tree.txt` (entries 13-15, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/imx8mp/20261209-2230-es3-05769bf2-rows14-16-464ea9ed`.

## What ran

Run 2026-12-09, 22:30-22:34 UTC (the board's clock): rows 14-16 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=13-15`), one boot per entry.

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
`records/imx8mp/<YYYYMMDD-HHMM>-es3-05769bf2-rows14-16-<image sha8>`):

```
TREE_ROWS=13-15 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

One pass, `TREE_ROWS=13-15 NAMES=0` with `X2_PING=ssh X2_KEEP_KEY=1` (a lent machine reaching the board
through a forward), 22:30-22:34 UTC (the host's clock). This is plan #350 item s02. Before the jump
the lease's own key was in the live `/root/.ssh/authorized_keys` but not in the persisted copy
(`/live/rootfs/root/.ssh/authorized_keys`); `X2_KEEP_KEY` persisted it (`1 live key line(s) persisted`)
and ended with `the persisted /root/.ssh/authorized_keys is back as it was` (sha256 checked again on the
board after the run). No name pages were run: every row has more than 160 fails (430, 224, 450), more than
40 pages of four names can cover, so the rows stay at counts, as the recipe says for this slice.

The image was built for this session from a worktree of the campaign commit (stage 1 from VK-GL-CTS
`93bca01` in this host's own path); `zephyr.bin` has the same sha256 (`464ea9ed...`) as the `rows17-34`,
`rows52-57` and `rows67-72` builds, and carries `gc_wdog_arm: armed`. The loader and `snvs_lpgpr` are
from the integration tip `b2744ea10` (linked with `aarch64-zephyr-elf-ld`).

Events: none. No hang, abort, refusal or WDOG1 reset; every row `verdict=done`, `boot_verdict=complete`,
`resets=absent`, the board back on ssh 41-64 s after each jump. This matches the expectation of item
cause-srgb (no reset; about 1,183 cases begun, most of them Fail): 1,183 begun, 79 pass, 1,104 fail, 0
not supported. The task's console lease (read only) showed one `deqp: Fail ... fbo_srgb...` line per case
followed by `Fail (Image compare failed)`; that console was not `board.sh`'s `BOARD_UART`, so no transcript
is kept with the records.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e13 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0844,01ae0014,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08b4,00e0001a,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e15 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0886,01c20021,00000000 back_after=64s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e13 | 0 | done | absent | 59s | - | 0 | 450 | 20 | 430 | 0 | 0 | - |
| e14 | 0 | done | absent | 41s | - | 0 | 250 | 26 | 224 | 0 | 0 | - |
| e15 | 0 | done | absent | 64s | - | 0 | 483 | 33 | 450 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e13: none named
- e14: none named
- e15: none named

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
