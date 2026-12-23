<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-69b037b9, rows 7, 10, 19-20, 30, 84-85, 107, 118-119, 122 (entries 6, 9, 18-19, 29, 83-84, 106, 117-118, 121)

commit 69b037b919f7c3c7facabfa6c2631c2f0b1509d2

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-23, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-23-x2-gles3-69b037b9-x2rerun`, rows 7, 10, 19-20, 30, 84-85, 107, 118-119, 122 of `tools/cts/imx8mp-gles3-tree.txt` (entries 6, 9, 18-19, 29, 83-84, 106, 117-118, 121, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261223-1621-es3-69b037b9-x2rerun-18415405`.

## What ran

Run 2026-12-23, 16:21-16:37 UTC (the board's clock): rows 7, 10, 19-20, 30, 84-85, 107, 118-119, 122 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=6,9,18-19,29,83-84,106,117-118,121`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-69b037b9` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17134408 18415405db2eee6175b712c7a188ba3e21db955f99772725cfd4ebcabf709c47 x2/es3-69b037b9/zephyr/zephyr.bin
52289168 e44802ac6aa787405c984ee417729a633c70cf2f7eb4d43b1e08d2e89c6a60fc x2/es3-69b037b9/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-69b037b9.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203480 KB       256 MB     77.62%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 69b037b919f7c3c7facabfa6c2631c2f0b1509d2 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261223-1621-es3-69b037b9-x2rerun-18415405`, gitignored), one call per entry (`N` = 6, 9, 18, 19, 29,
83, 84, 106, 117, 118, 121, in order, the transform-feedback entries last; the next call started only after the
previous one ended with wrapper rc 0 or 4):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-69b037b9/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_PING=ssh X2_KEEP_KEY=1 \
  timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- `BOARD_UART` was the console bridge's RFC 2217 address, so `board.sh` captured each boot's console itself. The
  lease's console tool had first held the bridge's one connection; it was given back and leased again, and from
  then on the tool was not used, so the bridge stayed free for `board.sh`.
- Before that, entry 6 had run once with the bridge held (`X2_CONSOLE_LOG` an empty file, `resets=unread`, the same
  record `594b08ce,00040162,00000021`). Without its console it cannot name cases, so it is not part of this slice;
  its record directory is `records/x2/20261223-1619-es3-69b037b9-x2rerun-18415405`, and entry 6 was run again with
  the console as the first entry of this slice.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- No entry needed the host `timeout`. ssh came back by itself after every reset; nothing was typed into the
  console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec`, apart from board.sh's own
  lease file and the kept key (`X2_KEEP_KEY=1`: after every entry the persisted `authorized_keys` was put back as
  it was).
- The image was built on the task machine at the commit above (stage 1 from the dependency cache's VK-GL-CTS tree
  at its pin, then `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-69b037b9 'dEQP-GLES3.info.*'
  --table tools/cts/imx8mp-gles3-tree.txt`, rc=0). The loader and the record tool were compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`, outside the tree.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ce,00040162,00000021 back_after=67s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00260129,00000041 back_after=65s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0818,000000fc,00000030 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,00000108,00000030 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e29 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00900438,00000000 back_after=86s (kexec-dev: a development run, never a row)
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,00000080,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000062,000e0000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e106 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f2,00000099,00000000 back_after=102s (kexec-dev: a development run, never a row)
board.sh x2 e117 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e118 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e121 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0838,0000003c,00000000 back_after=40s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e6 | 0 | done | 0 | 67s | - | 0 | 391 | 354 | 4 | 33 | 0 | - |
| e9 | 0 | done | 0 | 65s | - | 0 | 400 | 297 | 38 | 65 | 0 | - |
| e18 | 0 | done | 0 | 45s | - | 0 | 300 | 252 | 0 | 48 | 0 | - |
| e19 | 0 | done | 0 | 40s | - | 0 | 312 | 264 | 0 | 48 | 0 | - |
| e29 | 0 | done | 0 | 86s | - | 0 | 1224 | 1080 | 144 | 0 | 0 | - |
| e83 | 0 | done | 0 | 41s | - | 0 | 128 | 128 | 0 | 0 | 0 | - |
| e84 | 0 | done | 0 | 40s | - | 0 | 112 | 98 | 0 | 0 | 14 | - |
| e106 | 0 | done | 0 | 102s | - | 0 | 153 | 153 | 0 | 0 | 0 | - |
| e117 | 0 | done | 0 | 55s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e118 | 0 | done | 0 | 52s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e121 | 0 | done | 0 | 40s | - | 0 | 60 | 60 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e6: none named
- e9: none named
- e18: none named
- e19: none named
- e29: none named
- e83: none named
- e84: none named
- e106: none named
- e117: none named
- e118: none named
- e121: none named

## Resets and hangs

No entry hung, and none reset the GPU or ended through the watchdog's expiry. The transform-feedback entries
(117, 118, 121) ran last and ended like the others.

## Console

Captured by `board.sh` (`BOARD_UART`), one `console.txt` per run under `$REC`.
`tools/cts/imx8mp-console-scan.py` over the eleven consoles: `recoveries 0` on every row and a finish line
(`deqp: summary: N cases begun, N with a result, 0 without`) on every row. No `GC7000 stall dump` and no
`recover:` line. Each entry ended by the image's own SoC reset, and Linux came back to ssh after each entry.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's status.

Not-pass cases by group (case prefix, the console's reason text):

- `fbo.color.repeated_clear.blit.tex2d.{r8,rg8}`, `fbo.color.repeated_clear.sample.tex2d.{rgba32i,rgba32ui}`:
  "Image comparison failed".
- `fbo.render.shared_colorbuffer{,_clear}.tex2d_rg16f*`: "Image comparison failed".
- `fbo.msaa.{2,4}_samples.*`: "Got GL_INVALID_OPERATION at es3fFboTestCase.cpp:154".
- `shaders.derivate.*.texture.float_{fastest,nicest}.*_highp`: Fail with no message (the mediump cases of these
  groups pass).
- `shaders.derivate.*.{fbo_msaa2,fbo_msaa4,fastest.fbo_msaa4,nicest.fbo_msaa4,texture.msaa4}.*`: "Runtime check
  failed: 'gl.checkFramebufferStatus(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE' at es3fShaderDerivateTests.cpp:757".
- `texture.mipmap.cube.*`: QualityWarning, "Low-quality method used".

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
