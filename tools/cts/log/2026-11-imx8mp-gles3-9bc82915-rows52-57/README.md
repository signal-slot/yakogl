<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 52-57 (entries 51-56)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-09, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows52-57`, rows 52-57 of `tools/cts/imx8mp-gles3-tree.txt` (entries 51-56, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261209-1824-es3-9bc82915-rows52-57-31c26ffa`.

## What ran

Run 2026-12-09, 18:25-19:34 UTC (the board's clock): rows 52-57 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=51-56`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-9bc82915` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16443024 31c26ffaad9f2b8644915c4d8daf1548af61bd697c5891180db49851ba1dd197 x2/es3-9bc82915/zephyr/zephyr.bin
41867592 f4e9d363685ca445ee06af91b16e347301a3f34857097a438b884c75560088cd x2/es3-9bc82915/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-9bc82915.table.conf
132944 a6268a5ced4776571545147220ba2520c97c103b71d2bd9708970810ede01ea7 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732364 ee053c084bd86f8daeea8fb714b9e03c20365dcdf3167ba1c71722bce07833af deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     222568 KB       256 MB     84.90%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows52-57-<image sha8>`):

```
TREE_ROWS=51-56 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0878,017f01dd,00000000 back_after=84s (kexec-dev: a development run, never a row)
board.sh x2 e52 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0842,001302a5,00000009 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e53 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08cc,00000086,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e54 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08d8,00000000,0000008c back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e55 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08bc,00000000,0000007e back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e56 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0894,000000de,0000000c back_after=44s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e51 | 0 | done | absent | 84s | - | 33 | 860 | 477 | 383 | 0 | 0 | - |
| e52 | 0 | done | absent | 46s | - | 5 | 705 | 677 | 19 | 9 | 0 | - |
| e53 | 0 | done | absent | 37s | - | 0 | 134 | 134 | 0 | 0 | 0 | - |
| e54 | 0 | done | absent | 36s | - | 0 | 140 | 0 | 0 | 140 | 0 | - |
| e55 | 0 | done | absent | 36s | - | 0 | 126 | 0 | 0 | 126 | 0 | - |
| e56 | 0 | done | absent | 44s | - | 0 | 234 | 222 | 0 | 12 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e51: 129 failing: dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.isampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.isampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.isampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.isampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.isampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.isampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2darray_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2darray_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2darray_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2darray_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler3d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler3d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler3d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler3d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.usampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.usampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.usampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.usampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.usampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.usampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texture.sampler2darrayshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texture.sampler2darrayshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texture.sampler2dshadow_bias_fragment; dEQP-GLES3.functional.shaders.texture_functions.texture.sampler2dshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texture.sampler2dshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texture.samplercubeshadow_bias_fragment; dEQP-GLES3.functional.shaders.texture_functions.texture.samplercubeshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texture.samplercubeshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isamplercube_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isamplercube_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2darray_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2darray_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2darray_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2darray_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2darrayshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2darrayshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2dshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2dshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler3d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler3d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler3d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler3d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.samplercube_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.samplercube_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.samplercube_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.samplercube_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.samplercubeshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.samplercubeshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usamplercube_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usamplercube_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.isampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.isampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.isampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.isampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.isampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.isampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2darray_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2darray_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2darray_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2darray_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2darrayshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2darrayshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2dshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2dshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler3d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler3d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler3d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler3d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.usampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.usampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.usampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.usampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.usampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.usampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelod.sampler2dshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelod.sampler2dshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelod.samplercube_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelod.samplercube_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.isampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.isampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.isampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.isampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.isampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.isampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.invalid.textureprojoffset_sampler2darrayshadow_vec4_ivec2_vertex,dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2darray_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2darray_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2darray_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2darray_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2dshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2dshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler3d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler3d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler3d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler3d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.usampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.usampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.usampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.usampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.usampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.usampler3d_vertex; PAGE32-NOT-KIND-10
- e52: 19 failing: dEQP-GLES3.functional.state_query.integers.compressed_texture_formats_getfloat; dEQP-GLES3.functional.state_query.integers.compressed_texture_formats_getinteger; dEQP-GLES3.functional.state_query.integers.compressed_texture_formats_getinteger64; dEQP-GLES3.functional.state_query.integers.max_color_attachments_getfloat; dEQP-GLES3.functional.state_query.integers.max_color_attachments_getinteger64; dEQP-GLES3.functional.state_query.integers.max_draw_buffers_getfloat; dEQP-GLES3.functional.state_query.integers.implementation_color_read_getinteger,dEQP-GLES3.functional.state_query.integers.max_draw_buffers_getinteger64; dEQP-GLES3.functional.state_query.integers.max_samples_getfloat; dEQP-GLES3.functional.state_query.integers.max_samples_getinteger64; dEQP-GLES3.functional.state_query.integers.max_vertex_output_components_getfloat; dEQP-GLES3.functional.state_query.integers.max_vertex_output_components_getinteger64; dEQP-GLES3.functional.state_query.integers64.max_combined_fragment_uniform_components_getfloat; dEQP-GLES3.functional.state_query.integers64.max_combined_fragment_uniform_components_getinteger; dEQP-GLES3.functional.state_query.integers64.max_combined_vertex_uniform_components_getfloat; dEQP-GLES3.functional.state_query.integers64.max_combined_vertex_uniform_components_getinteger; dEQP-GLES3.functional.state_query.integers64.max_uniform_block_size_getfloat; dEQP-GLES3.functional.state_query.integers64.max_uniform_block_size_getinteger; dEQP-GLES3.functional.state_query.rbo.renderbuffer_component_size_color; dEQP-GLES3.functional.state_query.shader.program_binary
- e53: none named
- e54: none named
- e55: none named
- e56: none named

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

The name pages (`e51-p0..p32`, `e52-p0..p4`) are not in the table above; their verdict lines are in `verdicts.txt`
beside this README, all `rc=0` except `e51-p32` (below).

## Session notes (measured on the Armadillo-X2)

- **Wall time.** Pass 1 (the six rows, `NAMES=0`): 18:25:03 to 18:31:51 UTC, 6 min 48 s. Pass 2 (the name pages): 18:32:09 to
  19:34:09, 62 min for 38 pages. The whole session took 69 min. Every row ended `rc=0 verdict=done boot_verdict=complete resets=absent`.
- **Per row, jump to ssh (`back_after`):** e51 84 s, e52 46 s, e53 37 s, e54 36 s, e55 36 s, e56 44 s; pages 34-84 s. Row wall times
  (`=== eNN` to `=== eNN rc=0`): e51 140 s, e52 55 s, e53 44 s, e54 44 s, e55 44 s, e56 53 s.
- **One page ended without a result: `e51-p32` (`rc=4 verdict=died_after=render_step_ring`, record `PROGRESS`, uptime 208 ms).**
  The image stopped 208 ms after its start, before any case, at the render-step-ring progress marker; the page is a rerun of
  entry 51 that had finished in pass 1 and in the 32 pages before it. The board came back on its own 81 s after the jump
  (`boot_verdict=complete`, no person needed), the next page ran `rc=0`, and the session went on. Whether the stop was the image's
  own reset path or WDOG1 is not read from the record (no console). `board.sh` stopped paging e51 there: 32 pages name 128 cases,
  so e51 has 129 failing names of 383 (the 129th comes from the pass-1 record). The remaining 254 are counts only, as the recipe's
  rule for a row above 160 fails says. Rows above 160 fails were not meant for pass 2 ("NAMES=0 pass only"); this session ran it
  for all six rows because the wrapper pages every row with fails, and the result is kept as it is.
- **Entry 51 (`shaders.texture_functions.*`):** begun 860, Pass 477, Fail 383. Entry 52 (`state_query.floats` and the others
  behind it): begun 705, Pass 677, Fail 19, NotSupported 9; every Fail is named. Entry 53 (`state_query.texture`): 134 begun, 134 Pass.
  Entries 54 and 55 (`texture.compressed.astc`): 140 and 126 cases, every one NotSupported, no Pass and no Fail. Entry 56
  (`texture.filtering.2d`): 234 begun, 222 Pass, 12 NotSupported. The causes are for the triage item.
- **Case counts.** The filters begin more cases than the entries hold in `tools/cts/gles3-mustpass.txt` (e51 begins 860):
  the runner counts every case its filter matches.
- **Case list.** The tally ran with `DEQP_CASELIST` set to the 48,306 case names of `dEQP-GLES3-cases.txt` of a `DEQP_TARGET=null`
  build of VK-GL-CTS 93bca01 (the `TEST:` lines, one bare name per line: with the `TEST: ` prefix kept, the failure-name pages'
  CRC names do not resolve and `results.tsv` holds `crc:` words).
- **Knobs.** `X2_PING=ssh X2_KEEP_KEY=1` (the host reaches the board only through an ssh forward). The loader and the record
  tool were built with clang and the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd` (no lld on the host). The stage 1 and the image
  were built on the session's host from a `9bc82915` worktree, with the stage 1 in a directory of a different path from the other
  slices': the image's sha256 above differs from theirs (the recipe's note on the libraries' `__FILE__` strings), and so do the two
  stage 1 libraries'.
- **Console.** The console resource's bridge was not opened by this session (`BOARD_UART` unset), so nothing was scanned; the
  record is the result.
