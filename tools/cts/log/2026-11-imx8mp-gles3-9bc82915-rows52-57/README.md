<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 52-57 (entries 51-56)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-10, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows52-57`, rows 52-57 of `tools/cts/imx8mp-gles3-tree.txt` (entries 51-56, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261210-1204-es3-9bc82915-rows52-57-1bf844e4`.

## What ran

Run 2026-12-10, 12:04-13:09 UTC (the board's clock): rows 52-57 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=51-56`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-9bc82915` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16443024 1bf844e4793f0f5b7ec46cc3dae0f46c2f2e4dcd8b37d635e1add39d7a3522eb x2/es3-9bc82915/zephyr/zephyr.bin
41867496 8e6cc285ddd8663b64cbf222c5586cd1c395dbe34fb58b03552eee0b526e4fbd x2/es3-9bc82915/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-9bc82915.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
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
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0878,017f01dd,00000000 back_after=89s (kexec-dev: a development run, never a row)
board.sh x2 e52 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0842,001302a5,00000009 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e53 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08cc,00000086,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e54 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08d8,00000000,0000008c back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e55 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08bc,00000000,0000007e back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e56 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0894,000000de,0000000c back_after=40s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e51 | 0 | done | absent | 89s | - | 33 | 860 | 477 | 383 | 0 | 0 | - |
| e52 | 0 | done | absent | 47s | - | 5 | 705 | 677 | 19 | 9 | 0 | - |
| e53 | 0 | done | absent | 36s | - | 0 | 134 | 134 | 0 | 0 | 0 | - |
| e54 | 0 | done | absent | 36s | - | 0 | 140 | 0 | 0 | 140 | 0 | - |
| e55 | 0 | done | absent | 36s | - | 0 | 126 | 0 | 0 | 126 | 0 | - |
| e56 | 0 | done | absent | 40s | - | 0 | 234 | 222 | 0 | 12 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e51: 129 failing: dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.isampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.isampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.isampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.isampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.isampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.isampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2darray_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2darray_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2darray_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler2darray_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler3d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler3d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler3d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.sampler3d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.usampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.usampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.usampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.usampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.usampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texelfetchoffset.usampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texture.sampler2darrayshadow_fragment; crc:8888; dEQP-GLES3.functional.shaders.texture_functions.texture.sampler2dshadow_bias_fragment; dEQP-GLES3.functional.shaders.texture_functions.texture.sampler2dshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texture.sampler2dshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texture.samplercubeshadow_bias_fragment; dEQP-GLES3.functional.shaders.texture_functions.texture.samplercubeshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texture.samplercubeshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isampler3d_vertex; crc:d5a3; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.isamplercube_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2darray_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2darray_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2darray_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2darray_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2darrayshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2darrayshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2dshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler2dshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler3d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler3d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler3d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.sampler3d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.samplercube_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.samplercube_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.samplercube_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.samplercube_float_vertex; crc:cdff; crc:36e2; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usamplercube_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegrad.usamplercube_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.isampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.isampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.isampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.isampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.isampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.isampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2darray_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2darray_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2darray_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2darray_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2darrayshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2darrayshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2dshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler2dshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler3d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler3d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler3d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.sampler3d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.usampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.usampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.usampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.usampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.usampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturegradoffset.usampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelod.sampler2dshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelod.sampler2dshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelod.samplercube_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelod.samplercube_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.isampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.isampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.isampler2darray_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.isampler2darray_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.isampler3d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.isampler3d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2d_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2d_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.invalid.textureprojoffset_sampler2darrayshadow_vec4_ivec2_vertex,dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2darray_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2darray_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2darray_float_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2darray_float_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2dshadow_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler2dshadow_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler3d_fixed_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler3d_fixed_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.sampler3d_float_fragment; crc:919c; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.usampler2d_fragment; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.usampler2d_vertex; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.usampler2darray_fragment; crc:7317; dEQP-GLES3.functional.shaders.texture_functions.texturelodoffset.usampler3d_fragment; crc:86bb; PAGE32-NOT-KIND-10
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

## Session notes

- Image: `es3-9bc82915` built on the host in a worktree of the campaign commit with `IMX8MP_BOARD=x2` (the dEQP-GLES3
  stage 1 built with the Zephyr SDK from VK-GL-CTS 93bca01); preflight `all ok` (`BOARD_UART` unset). The image's sha256
  above differs from the rows68-75 image's (a rebuilt image, not the same bytes).
- `DEQP_CASELIST` was the full dEQP-GLES3 case list (the `txt-caselist` export of a `DEQP_TARGET=null` build of VK-GL-CTS
  93bca01), so the pages' CRC names resolve against every case.
- Pass 1 (`NAMES=0`, rows e51-e56) 12:04-12:11, 6 rows in 6 min 40 s; the jump-to-ssh times are in the table. Pass 2
  (name pages) 12:12-13:09: e51 33 pages, e52 5 pages, then the pass stopped as the rows with fails are only
  e51, e52 (e54, e55, e56 are NotSupported counts; no page names them).
- e51 has 383 fails, above the 160 names its 40 pages can hold, so it is named in part (129 of 383). Page e51-p32
  ended `rc=4 verdict=died_after=render_step_ring` (PROGRESS record, `where 0x108`, uptime 206 ms): one page's four cases
  hung the GPU, the image's watchdog brought the board back after 81 s, and the session went on; the four names of that
  page are not recorded.
- e54, e55 and e56 are NotSupported entries (140, 126 and 12 cases).
