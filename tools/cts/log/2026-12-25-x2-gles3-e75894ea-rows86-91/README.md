<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-e75894ea, rows 86-91 (entries 85-90)

commit e75894ea03208f11312cb81b5e779f6bd5548111

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-25, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-25-x2-gles3-e75894ea-rows86-91`, rows 86-91 of `tools/cts/imx8mp-gles3-tree.txt` (entries 85-90, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261225-0139-es3-e75894ea-rerun5-67668ce6`.

## What ran

Run 2026-12-25, 01:39-01:48 UTC (the board's clock): rows 86-91 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=85-90`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-e75894ea` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17163216 67668ce699dce034667fbab53fb04ae9c58f1a35397f3331ddf303e2be8a878b x2/es3-e75894ea/zephyr/zephyr.bin
52587776 91cbe9137eae5387cf548900551dcf49d5c54034cad6450d61c04db8c886b9c6 x2/es3-e75894ea/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-e75894ea.table.conf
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

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit e75894ea03208f11312cb81b5e779f6bd5548111 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

Plan #432 (issue #24), item x2-gles3-rerun5: the rerun of the six texture.shadow entries (85-90) after the
GC7000UL depth-format shadow fix. That fix (`fix-gc-shadow-depth-format`, 28ac3153b on the integration
branch) is 8c5eb9054 on origin/main ("vivante: a compared depth texture is sampled as D24X8 so the texture
engine's compare takes effect"), an ancestor of the commit above, which was origin/main's tip when the
session started. The image was built on the task machine from that commit with no local change (stage 1
from VK-GL-CTS at its pin 93bca01 with its external sources, then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-e75894ea 'dEQP-GLES3.info.*' --table
tools/cts/imx8mp-gles3-tree.txt`, rc=0, `check-deqp-images: the dEQP image recipes build what conformance
needs`). The loader and the record tool (`X2_TOOLS`, outside the tree) were compiled with clang
(`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`. `variant=rerun-e75894ea` in `slice.txt` follows the other
post-campaign X2 reruns (`rerun-<sha8>`).

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261225-0139-es3-e75894ea-rerun5-67668ce6`, gitignored), one call per entry (`N` = 85, 86,
87, 88, 89, 90, in order; the next call started only after the previous one ended with wrapper rc 0):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-e75894ea/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<an empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <the capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: 33 files clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

Nothing was typed into the console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec` apart
from board.sh's own lease file and the persisted `authorized_keys` (`X2_KEEP_KEY=1` persisted the session's key
line and put the persisted file back after every entry, sha256 checked). No entry needed the host `timeout`; none
hung, reset the GPU or ended through the watchdog's expiry. Every entry ended by the image's own SoC reset
(`I: sample done (-1): resetting the SoC`; U-Boot then prints `reset cause: watchdog`, which is how that reset
reads on this board).

An earlier attempt of this item jumped once into the same entry 85 (an image of the same commit built on another
task machine) at about 00:47 UTC; the task machine was replaced while that call ran, so its run directory and
console were lost. The board came back to ssh by itself (no key backup was left to undo). That run is not part
of this slice and was not counted.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,000e002c,000e0000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,000a002c,00120000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,000e002c,000e0000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,000a002c,00120000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,0012002a,000c0000 back_after=43s (kexec-dev: a development run, never a row)
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,0010002a,000e0000 back_after=43s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e85 | 0 | done | 0 | 41s | - | 0 | 72 | 44 | 14 | 0 | 14 | - |
| e86 | 0 | done | 0 | 41s | - | 0 | 72 | 44 | 10 | 0 | 18 | - |
| e87 | 0 | done | 0 | 40s | - | 0 | 72 | 44 | 14 | 0 | 14 | - |
| e88 | 0 | done | 0 | 40s | - | 0 | 72 | 44 | 10 | 0 | 18 | - |
| e89 | 0 | done | 0 | 43s | - | 0 | 72 | 42 | 18 | 0 | 12 | - |
| e90 | 0 | done | 0 | 43s | - | 0 | 72 | 42 | 16 | 0 | 14 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e85: none named
- e86: none named
- e87: none named
- e88: none named
- e89: none named
- e90: none named

## Console

The console resource's MCP server held the bridge's one connection, so `board.sh` ran with an empty
`X2_CONSOLE_LOG` and printed `resets=unread`; the verdict lines above are `board.sh x2 tally`'s, recomputed
after the split with `resets=0`. The console was read through the lease's serial tool (`serial_read` by byte
offset) after the entries ran, from the server's buffer (offset 0 was before the first jump; the buffer had
dropped nothing). For each entry the kept part runs from the kernel's jump line (`sysrq: Trigger a crash`)
through the image's reset line and the first U-Boot SPL lines after it, in replies that each began at the
offset the previous one ended (no gap inside an entry). The U-Boot and Linux boot text between one entry's
reset and the next entry's jump was not kept: it holds no line of the image. The server shows one raw byte
after the reset line as U+FFFD; it is kept as that character. `tools/cts/x2-console-split.py` cut the capture
at the jump lines and wrote each run's `console.txt` (`selector N: ok` for entries 85-90).
`tools/cts/imx8mp-console-scan.py` on each: `recoveries 0`, finish line `deqp: summary: 72 cases begun, 72
with a result, 0 without`; no `GC7000 stall dump` and no `recover:` line. The console is not copied here,
because it prints addresses; `cases.tsv` holds every case's status.

## Result

The compare now takes effect: every `always_*` and `never_*` case passes, for all three formats and all
three targets (2d, 2d_array, cube). Every `depth24_stencil8` and `depth_component16` case passes or ends
`QualityWarning` ("Low-quality result", the `*_mipmap_linear` filters); none fails. Every `Fail`
("Image verification failed") is a `depth_component32f` case:

- `texture.shadow.{2d,2d_array}.*.{equal,greater,greater_or_equal,less,less_or_equal,not_equal}_depth_component32f`
  (not every filter of each; some of them are `Pass` or `QualityWarning`)
- `texture.shadow.cube.*.{equal,greater,greater_or_equal,less,less_or_equal,not_equal}_depth_component32f`
  (more of the cube's `*_mipmap_linear` ones fail than in 2d)

No case is NotSupported or without a result.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
