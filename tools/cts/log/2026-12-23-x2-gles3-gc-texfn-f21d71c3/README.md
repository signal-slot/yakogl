<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 entries 51 and 85-90 (shaders.texture_functions, texture.shadow) at f21d71c3

commit f21d71c35cc1cd1702d66518c6c3d77139109d16

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the Verdin i.MX8MP (off the farm since
2026-11-16; owner's decision of 2026-11-27), with tools/board.sh x2 (crash-route kexec).

Plan #380, item x2-board-texfn-4 (acceptance c6, step 4 of the plan): the board verdict on the GC7000UL ES 3.00
texture look-ups with every fix of the plan on origin/main (shadow compare in SAMP_CTRL0, shadow look-up selection,
the texture-function families, textureSize at any level). The commit above was origin/main's tip when the session
started, and main was green (a gate run on main containing b673db4c8 concluded success). Only the entries of
`tools/cts/imx8mp-gles3-tree.txt` that hold `functional.shaders.texture_functions` and `functional.texture.shadow`
ran: entry 51 (file line 57: shaders.texture_functions, shaders.uniform_block, state_query.boolean,
state_query.buffer_object, state_query.fbo) and entries 85-90 (file lines 91-96: texture.shadow 2d, 2d_array and
cube, linear and nearest filter groups); entries count from 0 after the five header lines, as the selector does.
`set=gles3-gc` keeps this targeted run apart from the whole-tree `gles3` slices. The earlier run of the same
entries is `2026-12-20-x2-gles3-gc-texfn-2ede3eda`.

## What ran

Run 2026-12-23, 09:00-09:11 UTC (the host's clock), one crash-route kexec per entry, from one image built on the
task machine from the commit above (the workspace was that commit, no local change):

```
CTS=<VK-GL-CTS at 93bca01 in the dependency cache> IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh --gles3 es3-f21d71c3 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt
```

Image `rc=0`, `imx8mp: 133 table rows`, `check-deqp-images: the dEQP image recipes build what conformance
needs`. `tools/cts/imx8mp-gles3-artefacts.sh x2/es3-f21d71c3` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17125600 69547adf9591c2a9c8e8a9bab7ac3a6255b967a89ae1a9e7d39b8ea7f3a8b926 x2/es3-f21d71c3/zephyr/zephyr.bin
52196528 62264f0d19e0f5c83df7073c496676003814f53e7463d73030a7541a47986bb3 x2/es3-f21d71c3/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-f21d71c3.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203472 KB       256 MB     77.62%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit f21d71c35cc1cd1702d66518c6c3d77139109d16 --out $IMX8MP_OUT` ended `preflight: all ok`
(image es3-f21d71c3 is commit f21d71c3, carries `gc_wdog_arm: armed`, the board is the Armadillo-X2, `/tmp` is a
tmpfs).

The run, knob names only (`BOARD_HOST` from the lease's environment; `$REC` is
`records/x2/20261223-0900-es3-f21d71c3-gc-texfn-69547adf`, gitignored), one call per entry, `N` = 51, then
85 ... 90, each started only after the previous one ended:

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-f21d71c3/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<the relay's capture file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: 38 files clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
tools/cts/slices.py cases <this directory> --mustpass tools/cts/gles3-mustpass.txt
```

The loader and the record tool (`X2_TOOLS`, outside the tree) came from the commit's `driver/tools/kexec-zephyr`,
compiled with clang (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`. `X2_KEEP_KEY=1` put the persisted `authorized_keys` back after each
entry. Nothing was typed into the console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec`
apart from that key file and board.sh's own lease file. No entry needed the host `timeout`.

Wall time per entry on the host (staging, jump, run, return, record read):

| entry | start | end | wall |
|---|---|---|---|
| e51 | 09:00:16 | 09:03:38 | 3 min 22 s |
| e85 | 09:03:38 | 09:05:09 | 1 min 31 s |
| e86 | 09:05:09 | 09:06:22 | 1 min 13 s |
| e87 | 09:06:22 | 09:07:37 | 1 min 15 s |
| e88 | 09:07:38 | 09:08:44 | 1 min 6 s |
| e89 | 09:08:44 | 09:10:01 | 1 min 17 s |
| e90 | 09:10:01 | 09:11:14 | 1 min 13 s |

No entry hung, and none reset the GPU or ended through the watchdog's expiry.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words,
rows here by the owner's decision of 2026-11-27). The run printed these lines (with the relay's file as
`X2_CONSOLE_LOG`, so `resets=0` was read live); `board.sh x2 tally` recomputed the same lines:

```
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0878,003e031e,00000000 back_after=96s (kexec-dev: a development run, never a row)
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=43s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=58s (kexec-dev: a development run, never a row)
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=55s (kexec-dev: a development run, never a row)
```

## Per entry

From the record (LPGPR1..3, `result=record:DEQP`: fail << 16 | pass) and the console's `deqp: summary` line, which
agree for every entry. These count every case the entry's filter began, inside the mustpass or not:

| entry | rc | verdict | resets | back_after | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|
| e51 | 0 | done | 0 | 96s | 860 | 798 | 62 | 0 | 0 | 0 |
| e85 | 0 | done | 0 | 50s | 72 | 0 | 72 | 0 | 0 | 0 |
| e86 | 0 | done | 0 | 42s | 72 | 0 | 72 | 0 | 0 | 0 |
| e87 | 0 | done | 0 | 55s | 72 | 0 | 72 | 0 | 0 | 0 |
| e88 | 0 | done | 0 | 43s | 72 | 0 | 72 | 0 | 0 | 0 |
| e89 | 0 | done | 0 | 58s | 72 | 0 | 72 | 0 | 0 | 0 |
| e90 | 0 | done | 0 | 55s | 72 | 0 | 72 | 0 | 0 | 0 |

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

No case reported NotSupported, and no console has a `Failed to compile shader program` (or `Shader failed`) line.

## Not-pass list

From each entry's console (`deqp: <status> <case>` and the reason line after it); the record names no case
(`NAMES=0`).

- `shaders.texture_functions.texturesize.*`, 38 mustpass cases: "Got unexpected texture size". At 2ede3eda these
  were "Shader failed" (the compile refusal `textureSize at a level other than a literal 0 is not selected yet`);
  at this commit the programs compile and run, and the size they return is wrong: a wrong value, no refusal.
- `shaders.texture_functions` shadow look-ups other than plain `texture()` / `textureOffset()` / `textureProj*()`
  on `sampler2DShadow` and `samplerCubeShadow`, 21 mustpass cases (plus the 3 outside the mustpass above), each
  "Fail" (a wrong value, the program compiled): `texture.sampler2darrayshadow_fragment`,
  `texturegrad.{sampler2dshadow,sampler2darrayshadow}_{fragment,vertex}`,
  `texturegradoffset.{sampler2dshadow,sampler2darrayshadow}_{fragment,vertex}`,
  `texturelod.sampler2dshadow_{fragment,vertex}`, `texturelodoffset.sampler2dshadow_{fragment,vertex}`,
  `textureprojgrad.sampler2dshadow_{fragment,vertex}`, `textureprojgradoffset.sampler2dshadow_{fragment,vertex}`,
  `textureprojlod.sampler2dshadow_{fragment,vertex}`, `textureprojlodoffset.sampler2dshadow_{fragment,vertex}`.
  The same cases as at 2ede3eda.
- `texture.shadow.*`, all 432 cases (2d, 2d_array, cube; every filter, compare function and depth format):
  "Image verification failed". The programs compile and draw; no refusal and no GPU recovery on the console.
  The same as at 2ede3eda.

Every other mustpass case of these entries passed. The status of every mustpass case is the same as in
`2026-12-20-x2-gles3-gc-texfn-2ede3eda`; only the texturesize message changed (compile refusal to wrong value).

## Console

Captured through the lease's console (the farm's serial tool held the bridge's one connection) by
`tools/cts/imx8mp-glmark2-console-relay.py`, which polled the tool's `serial_read` and appended every byte to one
file (`relay: 699908 bytes, lost 0`), handed to `board.sh` as `X2_CONSOLE_LOG`; board.sh cut each run's
`console.txt` from it. `eNN.console.txt` here is each entry's console from the crash jump (`sysrq: Trigger a crash`)
to the image's own reset line (`I: sample done (-1): resetting the SoC`), after `imx8mp-gles3-redact.py --fix`,
with the non-printing bytes removed; Linux's boot before and after is left out. The time stamps are the relay's
(it delivers in bursts), not the board's. On these consoles:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts;
- `tools/cts/imx8mp-console-scan.py` over the seven consoles: `recoveries 0` and a finish line on every row; no
  `GC7000 stall dump` and no `recover:` line;
- each entry was ended by the image's own SoC reset (every entry reported fails), U-Boot then printing
  `reset cause: watchdog`, not by the watchdog expiring, and Linux came back to ssh after each.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every mustpass case of the seven
entries with the status of its `deqp:` line, written by `slices.py cases` from the `eNN.console.txt` files.
