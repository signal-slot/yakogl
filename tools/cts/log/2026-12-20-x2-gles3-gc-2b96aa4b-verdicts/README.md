<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 entries 6, 7, 8, 20, 21, 23, 43, 52 and 128: board verdicts of seven host-fixed GC7000UL families at 2b96aa4b

commit 2b96aa4b1c19782e2ed38cb811996f128ad3ee3e

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the Verdin i.MX8MP (off the farm since
2026-11-16; owner's decision of 2026-11-27), with tools/board.sh x2 (crash-route kexec).

Plan #561, item x2-verdicts: the board verdict on seven cause families of `tools/cts/x2-gles3-families/` whose fix
is on origin/main but had no X2 slice at or after it. The commit above was origin/main's tip when the session
started; every fix below is its ancestor.

| family | cases | fix on main |
|---|---|---|
| gc-idiv-float-quotient | `shaders.precision.*` (entry 43) | b6bbee76 (tests/gc_idiv_exact.rs) |
| gc-default-uniform-overflow | `uniform_api.random.23`, `.83` (entry 128) | 8348fcbf (tests/gc_default_uniform_overflow.rs) |
| gc-ubo-const-limit | `state_query.integers64.*` (entry 52) | a6854269 (tests/gc_ubo_memory_load.rs) |
| rc1-float-targets | `fbo.completeness.renderable.renderbuffer.*` (entry 7), `...renderable.texture.color0.r32f` (entry 8) | c558647b |
| blit-int-tex-attachment | `fbo.color.repeated_clear.blit.tex2d.{rgb10_a2ui,rgba16i,rgba16ui,rgba8i,rgba8ui}` (entry 6) | ca583834 |
| appendix-a-t6-instanced | `instanced.*` (entry 21) | 6c4759ea |
| gc-negative-api-fixed | `negative_api.buffer.clear_buffer{iv,uiv}`, `negative_api.shader.*`, `negative_api.texture.*` (entry 23) | 8f019dae |

Entry 20 (`implementation_limits`, family rc10-limits-state) ran too, as the board's state before that family's
host fix (plan #561, rc10-fix). Entries count from 0 over the non-comment lines of
`tools/cts/imx8mp-gles3-tree.txt` (entry N is the table's row N+1). `set=gles3-gc` keeps this targeted run apart
from the whole-tree `gles3` slices.

## What ran

Run 2026-12-20, 17:50-18:12 UTC (the host's clock), one crash-route kexec per entry, from one image built on the
task machine from the commit above:

```
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-2b96aa4b 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt
```

Stage 1 from the machine's VK-GL-CTS tree at the pin (`93bca01`, `external/fetch_sources.py` run; the dependency
cache's HOST_DEQP_CTS tree given as `CTS`, from which `cts-build-zephyr.sh` clones the committed sources and
applies both yakogl patches); stage 1 `rc=0`, image `rc=0`, `check-deqp-images: the dEQP image recipes build what
conformance needs`. `tools/cts/imx8mp-gles3-artefacts.sh x2/es3-2b96aa4b` (bytes, sha256, file below
`$IMX8MP_OUT`):

```
17020816 a66e39f4aae0c8a5f82414a94228ebf6b8021dc30473667b549da58f0395b630 x2/es3-2b96aa4b/zephyr/zephyr.bin
50531584 fc5c030c9bf32545704295a1305f861ed1421b941dd1c33eadcf2fa96e1d65fa x2/es3-2b96aa4b/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-2b96aa4b.table.conf
132944 ff37d9680008b2c71f4a784d09595cc2d6a92e724d19fb56859bb825cce9ceaa deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732820 85f0a3760c9a0e85bc2d1215566eba586a87c69219a69ff815ae610f4ba6bd92 deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 2b96aa4b1c19782e2ed38cb811996f128ad3ee3e --out $IMX8MP_OUT`
ended `preflight: all ok` (image es3-2b96aa4b is commit 2b96aa4b, carries `gc_wdog_arm: armed`, the board is the
Armadillo-X2, `/tmp` is a tmpfs).

The run, knob names only (`BOARD_HOST` from the lease's environment; `$REC` is
`records/x2/20261220-1750-es3-2b96aa4b-verdicts-a66e39f4`, gitignored), one call per entry, `N` = 6, 7, 8, 20,
21, 23, 43, 52, 128:

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-2b96aa4b/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<the relay's capture file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
tools/cts/slices.py cases --mustpass tools/cts/gles3-mustpass.txt <the nine runs' console.txt>
```

The loader and the record tool came from the commit's `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`. `X2_KEEP_KEY=1` found every live key persisted already and changed
nothing. Nothing was typed into the console; nothing on the board was written outside the tmpfs `/tmp`.

Entries 6-23 ran back to back. The runner stops its loop on a non-zero `rc`, and entry 23 ended `rc=4`
(`verdict=done_with_resets`, see below), so entries 43, 52 and 128 were started by a second call. Its first
attempt at entry 43 was stopped on the host before the jump (at the stage step: the board was not kexec'd); its
run directory (only `meta.txt`) was moved out of `$REC`, and the board lease file it had left in the board's tmpfs
`/tmp` (holder the stopped process) was removed by hand, after which the second attempt took the lease and ran.
No entry was run twice on the board.

| entry | lease taken / start | end | wall |
|---|---|---|---|
| e6 | 17:50:47 | 17:52:32 | 1 min 45 s |
| e7 | 17:52:32 | 17:53:22 | 50 s |
| e8 | 17:53:22 | 17:54:27 | 1 min 5 s |
| e20 | 17:54:27 | 17:55:21 | 54 s |
| e21 | 17:55:21 | 17:56:07 | 46 s |
| e23 | 17:56:07 | 17:57:16 | 1 min 9 s |
| e43 | 18:07:58 | 18:09:26 | 1 min 28 s |
| e52 | 18:09:26 | 18:10:27 | 1 min 1 s |
| e128 | 18:10:27 | 18:11:44 | 1 min 17 s |

No entry hung or ended through the watchdog's expiry. The verdict lines `tools/board.sh x2` printed, and the
per-entry counts, are in the commit message that added this directory, not here.

## Verdict per family

All seven confirmed: every case each rule file names that the nine entries ran (inside
`tools/cts/gles3-mustpass.txt`) is `Pass` in `cases.tsv`; `uniform_api.random.23`, outside the mustpass and so
not in `cases.tsv`, is `deqp: Pass` on entry 128's console as well. `tools/cts/slices.py families --rules
tools/cts/x2-gles3-families --board x2 --set gles3-gc` lists none of the seven.

## Not-pass list

Every not-pass case of this slice falls in a family of `tools/cts/x2-gles3-families/` other than the seven:
gc-color-buffer-float-absent, gc-draw-buffers-indexed-ext-absent, gc-int64-mrt-beside, gc-msaa-fbo-off,
gc-narrow-target, gc-negative-blit-rgba32-int-attachment, gc-rg-int-attachment, gc-rgb10a2-held-rgba8,
rc1-int-color-rt, rc8-blit-msaa, rc14-mrt-draw-buffers, and the two families of plan #561's Track B:

- rc10-limits-state: `implementation_limits.max_vertex_output_components` ("Requirement not satisfied"),
  `state_query.integers.max_vertex_output_components_getfloat` ("Got invalid float value") and
  `..._getinteger64` ("Got invalid integer value");
- rc17-fbo-completeness: `fbo.completeness.renderable.texture.color0.rgba32i` and `.rgba32ui` ("Framebuffer
  checked is incomplete, expected complete").

## Console

Captured through the lease's console (the farm's serial tool held the bridge's one connection) by
`tools/cts/imx8mp-glmark2-console-relay.py`, which polled the tool's `serial_read` and appended every byte to one
file (`relay: lost 0`), handed to `board.sh` as `X2_CONSOLE_LOG`. `tools/cts/x2-console-split.py` cut it at the
nine jump lines (`sysrq: Trigger a crash`) and wrote each run's `console.txt` (`selector N: ok` for all nine).
On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` after `complete=1`, with the
  record's counts;
- entry 23 (multisample, negative_api, ...) recovered the GPU twice (`GC7000 stall dump: fence timeout`, then
  `recover: GPU reset and re-initialised`), while `negative_api.vertex_array.draw_elements_instanced_invalid_program`
  and `negative_api.vertex_array.gen_vertex_arrays` ran; both cases then reported `Pass` and the entry finished.
  These cases are outside gc-negative-api-fixed's rules. No other entry recovered the GPU;
- each entry was ended by the image's own SoC reset, U-Boot then printing `reset cause: watchdog`, and Linux came
  back to its login prompt after each.

The console files are not copied here because they print addresses.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every mustpass case of the nine
entries with the status of its `deqp:` line (cases of the entries' filters outside
`tools/cts/gles3-mustpass.txt` are left out, as `slices.py cases --mustpass` does).
