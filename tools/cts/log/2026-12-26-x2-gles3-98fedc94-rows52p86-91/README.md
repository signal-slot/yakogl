<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-98fedc94, rows 52, 86-91 (entries 51, 85-90)

commit 98fedc9443fdb9de838f68399553c0260e20f0f1

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-26, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-26-x2-gles3-98fedc94-rows52p86-91`, rows 52, 86-91 of `tools/cts/imx8mp-gles3-tree.txt` (entries 51, 85-90, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261226-0011-es3-98fedc94-rerun6-ffa7d54c`.

## What ran

Run 2026-12-26, 00:11-00:21 UTC (the board's clock): rows 52, 86-91 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=51,85-90`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-98fedc94` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17175504 ffa7d54c22f52b49ef467216e25e76142a47b0686746ff37c93149983540b30e x2/es3-98fedc94/zephyr/zephyr.bin
52763376 8cc2d19db0cdcf9a0527fdc6201543b50ceb6ba1ae8338e19439a53762c30dc7 x2/es3-98fedc94/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-98fedc94.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203600 KB       256 MB     77.67%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 98fedc9443fdb9de838f68399553c0260e20f0f1 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

Plan #432 (issue #24), item x2-gles3-rerun6: the rerun of the six texture.shadow entries (85-90) and of
entry 51 (`shaders.texture_functions`, which holds the shadow look-ups) after the GC7000UL float-depth shadow
fix. That fix (`fix-gc-shadow-32f`) is 10850951c on origin/main ("vivante: float depth shadow look-ups compare
in the shader, unclamped"), an ancestor of the commit above (`git merge-base --is-ancestor 10850951c
98fedc9443fd`), which is on origin/main (fetched over HTTPS when the session started; origin/main's tip then
was two docs-only commits further). The image was built on the task machine from a worktree of that commit
with no local change (stage 1 from VK-GL-CTS at its pin 93bca01 with its external sources, then
`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh es3-98fedc94 'dEQP-GLES3.info.*' --table
tools/cts/imx8mp-gles3-tree.txt`, rc=0, `check-deqp-images: the dEQP image recipes build what conformance
needs`). The loader and the record tool (`X2_TOOLS`, outside the tree) were compiled with clang
(`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261226-0011-es3-98fedc94-rerun6-ffa7d54c`, gitignored), one call per entry (`N` = 51, 85, 86,
87, 88, 89, 90, in order; the next call started only after the previous one ended with wrapper rc 0):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-98fedc94/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<an empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <the relay's capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: 38 files clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

Nothing was typed into the console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec` apart
from board.sh's own lease file and the persisted `authorized_keys` (`X2_KEEP_KEY=1` put the persisted file back
after every entry). No entry needed the host `timeout`; none hung, reset the GPU or ended through the watchdog's
expiry. Every entry ended by the image's own SoC reset.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0878,0000035c,00000000 back_after=105s (kexec-dev: a development run, never a row)
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,0000002a,001e0000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000030,00180000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,0000002a,001e0000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000030,00180000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,0000002a,001e0000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000030,00180000 back_after=41s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e51 | 0 | done | 0 | 105s | - | 0 | 860 | 860 | 0 | 0 | 0 | - |
| e85 | 0 | done | 0 | 35s | - | 0 | 72 | 42 | 0 | 0 | 30 | - |
| e86 | 0 | done | 0 | 37s | - | 0 | 72 | 48 | 0 | 0 | 24 | - |
| e87 | 0 | done | 0 | 41s | - | 0 | 72 | 42 | 0 | 0 | 30 | - |
| e88 | 0 | done | 0 | 40s | - | 0 | 72 | 48 | 0 | 0 | 24 | - |
| e89 | 0 | done | 0 | 40s | - | 0 | 72 | 42 | 0 | 0 | 30 | - |
| e90 | 0 | done | 0 | 41s | - | 0 | 72 | 48 | 0 | 0 | 24 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e51: none named
- e85: none named
- e86: none named
- e87: none named
- e88: none named
- e89: none named
- e90: none named

## Console

The console resource's MCP server held the bridge's one connection, so `board.sh` ran with an empty
`X2_CONSOLE_LOG` and printed `resets=unread`; the verdict lines above are `board.sh x2 tally`'s, recomputed
after the split with `resets=0`. The console was captured as one continuous file by
`tools/cts/imx8mp-glmark2-console-relay.py` polling the lease's serial tool (started before the first jump,
stopped after Linux was back from the last entry; `relay: lost 0`). `tools/cts/x2-console-split.py` cut it at
the seven jump lines and wrote each run's `console.txt` (`selector N: ok` for entries 51 and 85-90).
`tools/cts/imx8mp-console-scan.py` on each: `recoveries 0`, finish line `deqp: summary: <n> cases begun,
<n> with a result, 0 without`; no `GC7000 stall dump`, no `recover:` line, and no draw refused with
"no 128-bit plane variant". The console is not copied here, because it prints addresses; `cases.tsv` holds
every case's status.

## Result

No case of these entries fails, is NotSupported or is without a result.

- Entry 51 (`shaders.texture_functions`): every case passes, among them every shadow look-up that failed in
  `2026-12-24-x2-gles3-05352bac-rows52-52` (`texture.sampler2darrayshadow_*`, `texturelod[offset].sampler2dshadow_*`,
  `texturegrad[offset].*shadow_*`, `textureprojlod[offset].sampler2dshadow_*`, `textureprojgrad[offset].sampler2dshadow_*`).
  That slice predates both the depth-format fix (8c5eb9054) and the float-depth fix, so this entry shows them together.
- Entries 85-90 (`texture.shadow`): every `depth24_stencil8` and `depth_component16` case has the status it had in
  `2026-12-25-x2-gles3-e75894ea-rows86-91` (Pass, or `QualityWarning` "Low-quality result" for the
  `*_mipmap_linear` filters). Every `depth_component32f` case that failed there ("Image verification failed") now
  passes or ends `QualityWarning` ("Low-quality result"): the `nearest` filter passes; `linear` and the four
  `*_mipmap_*` filters end `QualityWarning` for the six comparing functions (`always_*` and `never_*` pass), in
  2d, 2d_array and cube. A few 32F cases that passed there now end `QualityWarning`.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
