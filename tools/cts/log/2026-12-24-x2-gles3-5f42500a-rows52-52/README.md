<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5f42500a, rows 52 (entry 51)

commit 5f42500a4250822ca92c36176f501c252147ebbf

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-24, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-24-x2-gles3-5f42500a-rows52-52`, rows 52 of `tools/cts/imx8mp-gles3-tree.txt` (entry 51, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261224-0721-es3-5f42500a-rows52-8d96ffec`.

## What ran

Run 2026-12-24, 07:21-07:24 UTC (the board's clock): row 52 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=51-51`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5f42500a` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17175376 8d96ffec343760dc2c475a1567c4a42f4e7577dd92b979087996d467a43cd07b x2/es3-5f42500a/zephyr/zephyr.bin
52666936 7dff40af976e6b8cb7ec60660d1ce471f5cbaca9f7a9240ae615d9fd08ac0c40 x2/es3-5f42500a/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-5f42500a.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203520 KB       256 MB     77.64%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 5f42500a4250822ca92c36176f501c252147ebbf --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

Plan #432, item x2-gles3-rerun4: the rerun of the one tree row that holds
`dEQP-GLES3.functional.shaders.texture_functions.texturesize.*` after the textureSize base-level fix. That fix
(`fix-gc-texturesize-value`, 3d57e5c8 on the integration branch) is a08710f03 on origin/main ("vivante:
textureSize's size registers hold the base level's size"), an ancestor of the commit above
(`git merge-base --is-ancestor a08710f03 5f42500a4250822ca92c36176f501c252147ebbf`). The image was built on the
task machine from that commit with no local change (stage 1 from the dependency cache's VK-GL-CTS tree at its
pin, then `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-5f42500a 'dEQP-GLES3.info.*' --table
tools/cts/imx8mp-gles3-tree.txt`, rc=0, `check-deqp-images: the dEQP image recipes build what conformance
needs`). The loader and the record tool (`X2_TOOLS`, outside the tree) were compiled with clang
(`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261224-0721-es3-5f42500a-rows52-8d96ffec`, gitignored), one call:

```
TREE_ROWS=51 NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5f42500a/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<an empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <the relay's capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: 8 files clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

Nothing was typed into the console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec` apart
from board.sh's own lease file and the persisted `authorized_keys` (put back by `X2_KEEP_KEY=1`). The entry did
not need the host `timeout`. No entry hung, and none reset the GPU or ended through the watchdog's expiry.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0878,00180344,00000000 back_after=96s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e51 | 0 | done | 0 | 96s | - | 0 | 860 | 836 | 24 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e51: none named

## Console

The console resource's MCP server held the bridge's one connection, so `board.sh` ran with an empty
`X2_CONSOLE_LOG` and printed `resets=unread`; the verdict line above is `board.sh x2 tally`'s, recomputed after
the split with `resets=0`. The console was captured as one continuous file by
`tools/cts/imx8mp-glmark2-console-relay.py` polling the lease's serial tool from offset 0 (from before the jump
to Linux's login prompt after the entry, no gap: the relay read every byte the server held).
`tools/cts/x2-console-split.py` cut it at the jump line and wrote the run's `console.txt` (`selector 51: ok`).
`tools/cts/imx8mp-console-scan.py`: `recoveries 0`, finish line `deqp: summary: 860 cases begun, 860 with a
result, 0 without`; no `GC7000 stall dump` and no `recover:` line. The entry ended by the image's own SoC reset
(`I: sample done (-1): resetting the SoC`; U-Boot then prints `reset cause: watchdog`, which is how that reset
reads on this board). The console is not copied here, because it prints addresses; `cases.tsv` holds every
case's status.

## Result

Every `dEQP-GLES3.functional.shaders.texture_functions.texturesize.*` case of the entry passes (they answered
"Got unexpected texture size" in `2026-12-23-x2-gles3-a6ce30fe-rows06p10p19-21p26-28p46p48p52-53p84-85p106p118-119p122`
and `2026-12-23-x2-gles3-gc-texfn2-c9f41f04`). What still fails, by group (`cases.tsv`):

- `shaders.texture_functions.texture.sampler2darrayshadow_*`
- `shaders.texture_functions.texturelod.sampler2dshadow_*`, `texturelodoffset.sampler2dshadow_*`
- `shaders.texture_functions.texturegrad.{sampler2dshadow,samplercubeshadow,sampler2darrayshadow}_*`,
  `texturegradoffset.{sampler2dshadow,sampler2darrayshadow}_*`
- `shaders.texture_functions.textureprojlod.sampler2dshadow_*`, `textureprojlodoffset.sampler2dshadow_*`,
  `textureprojgrad.sampler2dshadow_*`, `textureprojgradoffset.sampler2dshadow_*`

All are `Fail` shadow look-ups; no case is NotSupported or without a result.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
