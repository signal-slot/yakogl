<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 entries 51 and 85-90 (shaders.texture_functions, texture.shadow) at 2ede3eda

commit 2ede3eda107ac6357bf72e61a4bdc7824d00f4e2

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the Verdin i.MX8MP (off the farm since
2026-11-16; owner's decision of 2026-11-27), with tools/board.sh x2 (crash-route kexec).

Plan #380, item x2-board-texfn: the board verdict on the GC7000UL ES 3.00 texture look-ups after the plan's
compiler and sampler fixes (gc-shadow-sampler, gc-shadow-compiler, gc-texfn-grad, gc-texfn-proj-lod,
gc-texfn-offset, gc-texfn-residual), all on origin/main at the commit above (origin/main's tip when the session
started). Only the entries of `tools/cts/imx8mp-gles3-tree.txt` that hold `functional.shaders.texture_functions`
and `functional.texture.shadow` are in this slice: entry 51 (row 52: shaders.texture_functions,
shaders.uniform_block, state_query.boolean, state_query.buffer_object, state_query.fbo) and entries 85-90 (rows
86-91: texture.shadow 2d, 2d_array and cube, linear and nearest filter groups). `set=gles3-gc` keeps this targeted
run apart from the whole-tree `gles3` slices.

## What ran

Run 2026-12-20, 04:34-04:44 UTC (the host's clock), one crash-route kexec per entry, from one image built on the
task machine in a worktree of the commit above:

```
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-2ede3eda 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt
```

Stage 1 from a VK-GL-CTS clone at the pin (`93bca01`, with `external/fetch_sources.py`) in the machine's
dependency cache; image `rc=0`, `imx8mp: 133 table rows`, `check-deqp-images: the dEQP image recipes build what
conformance needs`. `tools/cts/imx8mp-gles3-artefacts.sh x2/es3-2ede3eda` (bytes, sha256, file below
`$IMX8MP_OUT`):

```
17012624 546d7c861f206cca032327cf1ce5ba43620327f9818ee8e80eae8d95bd470d3e x2/es3-2ede3eda/zephyr/zephyr.bin
50474680 d7848f38994750d4e0628c92335ab46eca24f52ac282e34d4f4050d58e9ea887 x2/es3-2ede3eda/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-2ede3eda.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
             RAM:     203360 KB       256 MB     77.58%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 2ede3eda107ac6357bf72e61a4bdc7824d00f4e2 --out $IMX8MP_OUT`
ended `preflight: all ok` (image es3-2ede3eda is commit 2ede3eda, carries `gc_wdog_arm: armed`, the board is the
Armadillo-X2, `/tmp` is a tmpfs).

The run, knob names only (`BOARD_HOST` from the lease's environment; `$REC` is
`records/x2/20261220-0434-es3-2ede3eda-gc-texfn-546d7c86`, gitignored), one call per entry, `N` = 51, then 85 ... 90,
each started only after the previous one ended `rc=0 verdict=done`:

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-2ede3eda/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<the relay's capture file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
tools/cts/slices.py cases --mustpass tools/cts/gles3-mustpass.txt <the seven runs' console.txt>
```

The loader and the record tool came from the commit's `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`. `X2_KEEP_KEY=1` put the persisted `authorized_keys` back after each
entry. Nothing was typed into the console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec`
apart from that key file and board.sh's own lease file.

Wall time per entry on the host (staging, jump, run, return, record read):

| entry | start | end | wall |
|---|---|---|---|
| e51 | 04:34:31 | 04:36:16 | 1 min 45 s |
| e85 | 04:36:19 | 04:37:25 | 1 min 6 s |
| e86 | 04:37:26 | 04:38:23 | 57 s |
| e87 | 04:38:23 | 04:39:29 | 1 min 6 s |
| e88 | 04:39:29 | 04:40:26 | 57 s |
| e89 | 04:40:26 | 04:41:41 | 1 min 15 s |
| e90 | 04:41:41 | 04:42:44 | 1 min 3 s |

No entry hung, and none reset the GPU or ended through the watchdog's expiry.

One more jump of the same image ran before these, at 04:32-04:34: entry 56 (row 57, `texture.filtering.2d`),
selected by mistake (the table's line number was taken for the selector; the selector counts the entries without
the five header lines). It ended `rc=0 verdict=done`, record `594b0894,000000de,0000000c` (222 pass, 12 not
supported), and is not part of this slice; its run directory was moved out of `$REC` and its console bytes lie
before the start of the capture this slice was split from.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words,
rows here by the owner's decision of 2026-11-27). The run itself printed these lines (with the console relay's
file as `X2_CONSOLE_LOG`, so `resets=0` was read live); `board.sh x2 tally` recomputed the same lines after the
split:

```
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0878,003e031e,00000000 back_after=89s (kexec-dev: a development run, never a row)
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=48s (kexec-dev: a development run, never a row)
```

## Per entry

From the record (LPGPR1..3, `result=record:DEQP`: fail << 16 | pass) and the console's
`deqp: summary` line, which agree for every entry. These count every case the entry's filter began,
inside the mustpass or not:

| entry | rc | verdict | resets | back_after | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|
| e51 | 0 | done | 0 | 89s | 860 | 798 | 62 | 0 | 0 | 0 |
| e85 | 0 | done | 0 | 49s | 72 | 0 | 72 | 0 | 0 | 0 |
| e86 | 0 | done | 0 | 40s | 72 | 0 | 72 | 0 | 0 | 0 |
| e87 | 0 | done | 0 | 50s | 72 | 0 | 72 | 0 | 0 | 0 |
| e88 | 0 | done | 0 | 42s | 72 | 0 | 72 | 0 | 0 | 0 |
| e89 | 0 | done | 0 | 59s | 72 | 0 | 72 | 0 | 0 | 0 |
| e90 | 0 | done | 0 | 48s | 72 | 0 | 72 | 0 | 0 | 0 |

`cases.tsv` keeps the mustpass cases only (69 cases of entry 51's filter are outside
`tools/cts/gles3-mustpass.txt`, among them 3 of the fails: `texture.sampler2darrayshadow_vertex` and
`texturegrad.samplercubeshadow_{fragment,vertex}`). Per group, mustpass cases:

| group | pass | fail |
|---|---|---|
| shaders.texture_functions | 501 | 59 |
| shaders.uniform_block | 118 | 0 |
| state_query.boolean | 87 | 0 |
| state_query.buffer_object | 11 | 0 |
| state_query.fbo | 15 | 0 |
| texture.shadow.2d | 0 | 144 |
| texture.shadow.2d_array | 0 | 144 |
| texture.shadow.cube | 0 | 144 |

## Not-pass list

From each entry's console (`deqp: <status> <case>` and the reason line after it); the record names no case
(`NAMES=0`, no name-page boots).

- `shaders.texture_functions.texturesize.*`, 38 mustpass cases (every sampler type and stage but
  `isampler2d_fragment`): "Shader failed"; the console's refusal is `Select(Unsupported("textureSize at a level
  other than a literal 0 is not selected yet"))` (`Sel::tex_size`, a compile refusal, not a sampling result).
- `shaders.texture_functions` shadow look-ups other than plain `texture()` / `textureOffset()` /
  `textureProj*()` on `sampler2DShadow` and `samplerCubeShadow`, 21 mustpass cases (plus the 3 outside the
  mustpass above), each "Fail" (a wrong value, the program compiled):
  `texture.sampler2darrayshadow_fragment`, `texturegrad.{sampler2dshadow,sampler2darrayshadow}_{fragment,vertex}`,
  `texturegradoffset.{sampler2dshadow,sampler2darrayshadow}_{fragment,vertex}`,
  `texturelod.sampler2dshadow_{fragment,vertex}`, `texturelodoffset.sampler2dshadow_{fragment,vertex}`,
  `textureprojgrad.sampler2dshadow_{fragment,vertex}`, `textureprojgradoffset.sampler2dshadow_{fragment,vertex}`,
  `textureprojlod.sampler2dshadow_{fragment,vertex}`, `textureprojlodoffset.sampler2dshadow_{fragment,vertex}`.
  These are the explicit-level and gradient shadow forms (texldlpcf / texldgpcf) and the 2D-array shadow
  look-up; the plain shadow `texture()`, `textureOffset()` and `textureProj()` forms, with and without a bias,
  pass on 2D and cube.
- `texture.shadow.*`, all 432 cases (2d, 2d_array, cube; every filter, compare function and depth format, `always`
  and `never` included): "Image verification failed". The programs compile and draw; no refusal and no
  GPU recovery on the console.

Every other mustpass case of these entries passed: the non-shadow `texturegrad`, `textureproj*`, `texturelod*`,
offset and `texelfetchoffset` programs among them.

## Console

Captured through the lease's console (the farm's serial tool held the bridge's one connection) by
`tools/cts/imx8mp-glmark2-console-relay.py`, which polled the tool's `serial_read` and appended every byte to one
file (`relay: 816658 bytes, lost 0`), handed to `board.sh` as `X2_CONSOLE_LOG`. The part from the end of the
stray entry-56 run (above) to Linux's login prompt after entry 90 is one continuous capture with no gap.
`tools/cts/x2-console-split.py` cut it at the seven jump lines (`sysrq: Trigger a crash`) and wrote each run's
`console.txt` (`selector N: ok` for all seven). On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` after `complete=1`, with the
  record's counts;
- `tools/cts/imx8mp-console-scan.py` over the seven consoles: `recoveries 0` on every row and a finish line on
  every row; no `GC7000 stall dump` and no `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (-1): resetting the SoC`; every entry
  reported fails), U-Boot then printing `reset cause: watchdog`, not by the watchdog expiring, and Linux came
  back to its login prompt after each.

The console files are not copied here because they print addresses.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every mustpass case of the seven
entries with the status of its `deqp:` line (cases of the entries' filters outside
`tools/cts/gles3-mustpass.txt` are left out, as `slices.py cases --mustpass` does).
