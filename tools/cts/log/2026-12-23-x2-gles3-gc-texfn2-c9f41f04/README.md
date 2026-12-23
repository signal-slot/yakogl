<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 entries 51 and 85-90 (shaders.texture_functions, texture.shadow) at c9f41f04, second verdict

commit c9f41f042272f3115da11dfcb90d4185926af442

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the Verdin i.MX8MP (off the farm since
2026-11-16; owner's decision of 2026-11-27), with tools/board.sh x2 (crash-route kexec).

Plan #380, item x2-board-texfn2 (acceptance c9): the second board verdict on the GC7000UL ES 3.00 texture look-ups,
from origin/main's tip when the session started. That commit holds the gc-shadow-image, gc-shadow-lodgrad and
gc-texsize-level work (b673db4c8 is an ancestor: `git merge-base --is-ancestor b673db4c8 c9f41f042272f3115da11dfcb90d4185926af442`). The same
entries as `2026-12-23-x2-gles3-gc-texfn-f21d71c3`: entry 51 (shaders.texture_functions, shaders.uniform_block,
state_query.boolean, state_query.buffer_object, state_query.fbo) and entries 85-90 (texture.shadow 2d, 2d_array
and cube), counted from 0 after the five header lines of `tools/cts/imx8mp-gles3-tree.txt`, as the selector does.

## What ran

Run 2026-12-23, 15:33-15:43 UTC (the host's clock), one crash-route kexec per entry, from one image built on the
task machine from the commit above (the workspace was that commit, no local change):

```
CTS=<VK-GL-CTS at 93bca01 in the dependency cache> IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh --gles3 es3-c9f41f04 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt
```

Image `rc=0`, `imx8mp: 133 table rows`, `check-deqp-images: the dEQP image recipes build what conformance
needs`. `tools/cts/imx8mp-gles3-artefacts.sh x2/es3-c9f41f04` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17134408 45047f9dbe4f2ed781ce167cdce63dd1e10ebb50855c69b74846fc913aa15e49 x2/es3-c9f41f04/zephyr/zephyr.bin
52250072 13f67bc162a0cda463c99ae65e546fa91d41c89eb346b08cfa40040b4eec5bcb x2/es3-c9f41f04/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-c9f41f04.table.conf
132944 ff37d9680008b2c71f4a784d09595cc2d6a92e724d19fb56859bb825cce9ceaa deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732820 85f0a3760c9a0e85bc2d1215566eba586a87c69219a69ff815ae610f4ba6bd92 deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit c9f41f042272f3115da11dfcb90d4185926af442 --out $IMX8MP_OUT` ended `preflight: all ok`.

The run, knob names only (`BOARD_HOST` from the lease's environment; `$REC` is
`records/x2/20261223-1534-es3-c9f41f04-gc-texfn2-45047f9d`, gitignored), one call per entry, `N` = 51, then
85 ... 90, each started only after the previous one ended:

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-c9f41f04/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<the relay's capture file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: 38 files clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
tools/cts/slices.py cases <this directory> --mustpass tools/cts/gles3-mustpass.txt
```

The loader and the record tool (`X2_TOOLS`, outside the tree) came from the commit's `driver/tools/kexec-zephyr`,
compiled with clang (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`. Nothing was typed into the console; nothing on the board was written
outside the tmpfs `/tmp/yakogl-kexec` apart from the persisted `authorized_keys` (put back byte for byte by
`X2_KEEP_KEY=1`) and board.sh's own lease file. No entry needed the host `timeout`; no entry hung, reset the GPU
or ended through the watchdog's expiry.

## Verdict lines

Verbatim from `tools/board.sh x2` (`DEV` and "never a row" are board.sh's words, rows here by the owner's
decision of 2026-11-27); the run printed them and `board.sh x2 tally` recomputed the same lines:

```
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0878,003e031e,00000000 back_after=97s (kexec-dev: a development run, never a row)
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=52s (kexec-dev: a development run, never a row)
```

## Result

`cases.tsv` holds every mustpass case of the seven entries with the status and reason of its `deqp:` line. Its
status column is identical, case for case, to `2026-12-23-x2-gles3-gc-texfn-f21d71c3`, and so is the reason
column: the `shaders.texture_functions.texturesize.*` cases still answer "Got unexpected texture size" (the
programs compile, the size is wrong), the shadow look-ups other than plain `texture()` / `textureOffset()` /
`textureProj*()` on `sampler2DShadow` and `samplerCubeShadow` still "Fail", and every `texture.shadow.*`
case still answers "Image verification failed". No console has a `Failed to compile shader program` or
`Shader failed` line.

## Console

Captured through the lease's console by `tools/cts/imx8mp-glmark2-console-relay.py` (polling the farm's serial
tool; `relay: 700024 bytes, lost 0`), handed to `board.sh` as `X2_CONSOLE_LOG`. `eNN.console.txt` is each
entry's console from the crash jump (`sysrq: Trigger a crash`) to the image's own reset line (`I: sample done
(-1): resetting the SoC`), after `imx8mp-gles3-redact.py --fix`, with the non-printing bytes removed. The time
stamps are the relay's. `tools/cts/imx8mp-console-scan.py` over the seven consoles: `recoveries 0` and a finish
line (`deqp: summary: ... 0 without`) on every row.
