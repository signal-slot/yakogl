<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# V3D 7.1 texture state (P10): what the 7.1 table reaches

The V3D 7.1 texture state P10 reached in the table: the texture and sampler
records and how the GL core fills them, the transfer function and R/B swap
per format and revision, TMU config parameter 2, `srgb_decode`,
`glGenerateMipmap` through the TFU with `IOC`, the seamless cube map (U8),
and what is refused by name.

What roadmap step P10 of `docs/notes/pre-study-rpi5.md` (section 8) reached
in the 7.1 GL table (`src/v3d/table71.rs`): the texture shader state record
and the sampler record, how the GL core's texture state fills them, the
transfer function and R/B swap per format and revision, TMU configuration
parameter 2, `srgb_decode`, `glGenerateMipmap` through the TFU with `IOC`,
and the seamless cube map (U8). Every `file:line` is on commit `81a890302`
(re-check after a move). The table's other parts are in
`docs/notes/v3d71-gl-table.md` and `docs/notes/v3d71-table71.md`; every named
refusal is in `docs/notes/v3d71-refusals.md` (sections 6 and 10). This note
does not repeat them: it points at the code and lists the names (section 8).

## 1. The records and who fills them

The TMU reads two records through TMU config parameters 0 and 1: the
`TEXTURE_SHADER_STATE` (P0, 32-byte aligned address, flags in its low bits)
and the `SAMPLER_STATE` (P1). The 7.1 layouts are Mesa 26.2.1's
(`v3d_packet.xml:1633-1707` and `:1709-1734`); the 4.2 records stay in
`v3d_tex.c` unchanged.

| Layer | File | What it does |
| --- | --- | --- |
| C packers | `driver/src/v3d/v3d_tex71.h:82-107` (`struct v3d_tex71_state`), `:140-156` (`struct v3d_tex71_sampler`), `:167-179` (`struct v3d_tex71_p2`); `v3d_tex71.c` | pack the 24-byte records and parameter 2 through Mesa's generated packers, with a round-trip check; a value that does not fit is refused, never masked (`v3d_tex71.h:118-124`, `:158-161`) |
| Record field values | `src/v3d/texstate71.rs:157` (`check_revision`), `:167` (`texture_state`), `:232` (`pack_words`) | size, level, layer-stride and transfer-function checks; the six words of the texture record |
| Format row | `src/v3d/format71.rs:601` (`tmu_format71`), `:584` (`record_bits71`) | the TMU format, swizzle row and transfer function per GL format, transcribed from Mesa's `v3dx_format_table.c` |
| Composition | `src/v3d/texture71.rs:472` (`compose`) | one GL texture to the record's values and the level layout (`v3d_setup_slices`, 4 KiB, UIF/UB-linear/LT per level) |
| Sampler values | `src/v3d/sampler71.rs` (`Input`, `:139-143` the cube and seamless fields) | wraps, filters, LOD clamps, compare, border colour mode |
| GL glue | `src/v3d/texglue71.rs:528` (`gl_tex`), `:600` (`sampler_input`), `:691` (`glue`) | the GL core's binding (`GlesTextureBind`) to the two modules' inputs, one named refusal each |
| C structs | `src/v3d/texfill71.rs:69` (`state_of`), `:91` (`sampler_of`), `:123` (`fill`) | those values into the `v3d_tex71_*` structs; the packed records are checked against Mesa in `tests/v3d71_texfill.rs` |
| Table | `src/v3d/table71tex.rs:599` (`Textures::bind`) | copies the texels, calls `glue`, then `fill`; returns the two records for the job |
| Uniforms | `src/v3d/texuni71.rs:85` (`tmu_p0`), `:99` (`tmu_p1`); `src/v3d/backend71tex.rs:284-296`, `:307` (`resolve`) | place the records and write the compiler's TMU config uniforms (unit in bits 24..31) |

The GL core keeps each texture in its own raster. `Textures::bind` therefore
copies the levels, tiled with Mesa's `v3d_store_tiled_image`, into memory of
the table's own (`src/v3d/table71tex.rs:8-44` explains the live and dead
copies; `MAX_COPIES` is `:89`). The copy is keyed on storage, size, levels,
layers, type, class and the two write stamps (`content_gen`, `target_kick`),
so it is kept across draws until the texels or the render-into stamp change.
A binding the GL core marks incomplete gets a 1x1 black stand-in of the
table's own, six faces for a cube (`:629-640`). The refusals before any copy
(`:647-651`) are the glue's. The stand-in is copied like any texture, from
storage laid out as the GL core lays out its own (`move_level` reads layer
`l` of level 0 at `gl_level_layered`'s offset), and the GL core's rows are
whole pixel pairs (`tex_pitch(1)` is 2): a 1x1 face takes 8 bytes, and the
six faces of the cube stand-in 48. `BLACK` (`table71tex.rs:384-386`) is
sized from `tex_pitch`; at six texels, faces 3..5 (-Y, +Z, -Z) were read
from the bytes after the array, so an incomplete cube sampled them instead
of (0, 0, 0, 1) on three faces (dEQP `texture.completeness.cube.*`,
`tests/v3d71_cube_complete.rs`).
A texture with no image (a 0x0 level 0, dEQP
`texture.completeness.cube.not_positive_level_0`) or no texture at all
reaches the table with no binding, so with no type: the table's stand-in
for such a unit was a one-layer 2D texel, which a cube look-up read past on
faces 1..5. It is now the six black faces (`table71.rs`, `bind_stage`):
the 7.1 record has no type field, so these read (0, 0, 0, 1) through a 2D,
cube, array or 3D look-up alike.

## 2. The 7.1 record against 4.2

From `v3d_tex71.h:27-44` (checked against Mesa's packers by
`tools/v3d/check71.d/tex71.sh`):

* the one `sRGB` bit is a 3-bit transfer function at bits 2..4 of word 0;
  `Reverse` is bit 5 and the flips are bits 0..1 (`v3d_tex71.c:141`);
* the R/B swap is bit 32 and the array stride moves to bits 33..56 (24 bits
  of 64-byte units, `texstate71.rs:29`, `pack_words` at `:232-238`);
* the record ends with the chroma fields, which Mesa fills for every texture
  (the base `>> 6` as Cb and Cr base, both offsets 1);
* the sampler's field layout is 4.2's, but a `FOLLOWS` border colour is four
  32-bit words as given: the 7.x TMU converts them itself where 4.2 wants
  f16 (`v3d_tex71.h:36-38`, `:151-155`);
* parameters 0 and 1 are 4.2's bit for bit (`v3d_tex71.h:39-44`).

## 3. Transfer function and R/B swap, per format and per revision

**Per format.** The transfer function is `util_format_is_srgb` of the view's
format (Mesa `v3dx_state.c:1023-1029`, as `v3d_tex71.h:94-96` cites it).
`format71.rs:61` is the `Transfer` enum and `:327` sets `Transfer::Srgb` for a
row whose pipe format is sRGB (`R8G8B8A8_SRGB`, `B8G8R8A8_SRGB`, the sRGB
ETC2 and DXT rows, `format71.rs:95-101`, `:176-192`). The GL classes that
reach it are `GLES_TEXFMT_SRGB8_A8`, `GLES_TEXFMT_ETC2_SRGB_RGB` and
`..._SRGB_RGBA` (`texglue71.rs:463-465`); the ETC2 ones are then refused by
texture71 (`Compressed`, `texture71.rs:418`). PQ, HLG and the rest are no GL
format: `texstate71.rs:203` refuses any value but none and sRGB, by name
(`TransferFunc`, `texstate71.rs:107`).

**R/B swap and reverse.** Gallium never sets either bit. A B-first format
(`B8G8R8A8_UNORM` at `format71.rs:95`, `B8G8R8A8_SRGB` `:97`) is carried by
the row's `ZYXW` swizzle, composed with the view's and GL's, exactly as at
4.2 (`format71.rs:28-33`; `texture71.rs:43-49`). The GL core's BGRA
(`GL_BGRA_EXT`, `bgra` set on an RGBA8 class) maps to that row
(`texglue71.rs:431-438`), and `no_alpha` and `depth_luminance` change the
base swizzle (`texglue71.rs:484-500`). `texstate71.rs:223` sets
`r_b_swap: false` and `format71.rs:594-595` returns both bits false. So the
bit exists in the packer (`v3d_tex71.h:97-102`, `texstate71.rs:237`) and is
not used by the GL path; the Vulkan form that does set it is Mesa's
`v3dvx_image.c:137-157`.

**Per revision.** `record_bits71(row, srgb_decode, ver, iprev)`
(`format71.rs:584`) answers for a hub version and IPREV:

| Hub | Answer |
| --- | --- |
| not 7.1 (`ver != 71`) | `Revision71::NotV3d71` (`format71.rs:564`): 4.2 has the one-bit `srgb` field, no transfer function, no R/B swap |
| 7.1.2 to 7.1.4 (`iprev < 5`) | `Revision71::BelowIprev5` (`:567`, `:588`): these revisions have no R/B swap bit and the stride at bit 32 (`v3d_packet.xml:1686-1690`); Mesa packs the 7.1.5 layout only, so the table refuses them. `texstate71.rs:21` (`MIN_IPREV`), `:157-166` (`RevisionBelow715`) |
| 7.1.5 and later, the Pi 5's 7.1.10 | transfer function sRGB or none, swap and reverse false |

`texture71::compose` takes the three bits from `record_bits71`, not from the
row's constant fields (`texture71.rs:483-488`, "fix 4" of `texture71.rs:62-65`)
and the hub identity comes from `ident71` through the table
(`table71.rs:2286` passes `ident.ver`/`ident.iprev`). The host checks are
`tests/v3d71_texfix.rs:178` (`fix4_transfer_and_rb_swap_per_revision`) and
`tests/v3d71_gl_texfmt.rs:293` (every GL format through the GL core: Mesa's
type, swizzle and transfer, no R/B swap). A per-revision test of its own is
`tests/v3d71_tex_rev.rs`: the code today knows
one answer above IPREV 5 and one refusal below it.

The two other fixes of the same item are in the same call: a depth texture
reads (d, d, d, 1) through `view_swizzle71` (`format71.rs:517`) and a packed
`GL_DEPTH24_STENCIL8` is laid out as its storage row but sampled as
`X8Z24_UNORM` (`sample_row71`, `format71.rs:535`; `texture71.rs:476-482`).
A depth texture whose depth a job stored is sampled from that D24S8 image in
place: type DEPTH24_X8, level 0 strictly UIF, no XOR, the swizzle of the R32F
binding (`table71tex::bind_depth`, `tests/v3d71_depth_sample.rs`).

## 4. TMU configuration parameter 2

Parameter 2 is not a record: the compiler writes it with a constant uniform
(`CONSTANT`, contents 0, `uniform71.rs:27`, filled as `w.data` at `:114`) and
only when it differs from the regular look-up's word (`TMU_P2_REGULAR`, op 15
at bits 20..23, `src/shaderc/online/v3d/select.rs:125-129`; the write is
`select.rs:1098-1099`). The 7.1 layout (`v3d_packet.xml:1575-1590`) is 4.2's
plus bits 24..26: LOD query (24, 4.2 has it too), DIM query (25) and write
conversion (26).

* The compiler sets only the op, offsets S/T/R (4-bit signed, bits 8..11,
  12..15, 16..19) and Disable AutoLOD (bit 1): `select.rs:139`
  (`TMU_P2_USED`), `:147-152` (`tmu_p2`), `:134` (`TMU_P2_CUBE_LOD`, a cube
  look-up at an explicit level). All of those are the same bits at 7.1, so
  the 4.2 word serves unchanged; gather, coefficient mode, sample number,
  offset format 8, LOD query, DIM query and write conversion stay 0.
* Two packers exist for the full 7.1 word, both for a caller that needs the
  upper bits: C `v3d_tex71_p2` (`v3d_tex71.c:238`, round trip through Mesa's
  `V3D71_TMU_CONFIG_PARAMETER_2_pack`/`_unpack`, refusing an op above 15,
  offsets outside -8..7, a gather component or sample number above 3) and
  Rust `texstate71::tmu_config2_word` (`texstate71.rs:276`, same limits,
  `TmuField` refusal, pad bits 27..31 zero). The C packer is checked against
  Mesa's over every field by `tools/v3d/tex71_check.c:942-961`. The Rust
  mirror is `ffi71.rs:634-668`, layout-checked at
  `src/v3d/ffi71_layout_check.c:210-217`.
* No GL path writes DIM query or write conversion (`textureSize` is a
  uniform of `texuni71`'s size words, not a TMU query, `texglue71.rs:645-650`).
  The host test of the word a GL-core draw writes against Mesa's 7.1
  reference is `tests/v3d71_tmu_cfg2.rs`.

## 5. `srgb_decode` (EXT_texture_sRGB_decode)

GL's `GL_TEXTURE_SRGB_DECODE_EXT` is the one sRGB-related input that is not
in the format. The GL core resolves it as the bound sampler object's value
first, else the texture's (`src/gl/texture.rs:639-644`, `srgb_decode_for_unit`;
`:650` is the 2D helper the host test uses; DECODE on a build that does not
expose the extension). The 7.1 bind reads it per draw
(`table71tex.rs:223-246`, `bound_srgb_decode`: 2D and cube bindings only; DECODE
with no context or no texture) and passes it in `GlTexBind71::srgb_decode`
(`texglue71.rs:232`, default true `:257`; set at `table71tex.rs:642`).
`record_bits71` then applies Mesa's rule: `SKIP_DECODE` makes the view's
format linear first (`st_sampler_view.c:359-361`), so the transfer function is
none; otherwise it follows the row (`format71.rs:591-596`, comment `:569-583`).
The stand-in's black RGBA8 is not sRGB. The host test is
`tests/v3d71_srgb_decode.rs` (header `:3-9`): the record's transfer-function
bits follow the sampler's value over the texture's. The state is part of the
draw, not of the copy: a change of `srgb_decode` changes the record and not
the key, so the texels are not copied again.

## 6. `glGenerateMipmap` through the TFU with `IOC`

Mesa 26.2.2 reaches the TFU from `v3d_generate_mipmap` for a 2D texture; the
reference is `tools/v3d/pi5/gl_mipgen.clif` (64x64 RGBA8, 7 levels, `IOC`
`0x00086061`, `tools/v3d/check71.d/tfu71.sh:42-44`).

* **Registers.** `driver/src/v3d/v3d_tfu71.h:24-110`: the 7.1 job is IIA, IIS,
  ICA, IUA, IOA, IOC, IOS, COEF0..3 and then ICFG (which starts it,
  `:65-67`). `IOA` is the destination address alone; the output format,
  `DIMTW`, the number of mip levels (`NUMMM`, shift 4) and the stride moved
  into the new `IOC` register (`:48-53`; `v3d_tfu71.c:12-15`, `:171-177`:
  `DIMTW` when levels are generated). `v3d_tfu71_supports` is Mesa's
  `tfu_supports_tex_format` (`:95-97`); `v3d_tfu71_pack` (`:108`) declines an
  unsupported type, a raster destination for mipmaps, a zero or over-16384
  size, more levels than the larger side halves to 1, and an IOC stride above
  16 bits.
* **Plan.** `src/v3d/tfuplan71.rs:248` (`plan`) makes one job per layer, every
  level after the base in one job (`nummm` = last - base, `ioc_mm` =
  `1 | nummm << 4`, `:286`), source and destination both the base level.
  Refusals: `UnsupportedType`, `LevelCount`, `NoLevels`, `RasterDestination`
  (`:51-76`); `MAX_NUMMM` 15 (`:23`).
* **Inputs from a GL texture.** `src/v3d/mip71.rs:116` (`plan`) composes the
  texture with `texture71::compose` (so the TFU writes the layout the sampler
  reads), takes last level = `GL_TEXTURE_MAX_LEVEL` clamped to the storage,
  and returns a `V3dTfu71Args` per job (`:158-170`); an empty plan when the
  base is the last level (`:121-123`). The padded height (UIF) or 0
  (LINEARTILE, UB-linear) goes in `stride_or_padded_height` (`:146-148`).
* **Table.** `Textures::generate` (`table71tex.rs:719`) answers 1 when the TFU
  made the chain and 0 when the GL core must filter, logging the reason by
  name (`:722-724`). `try_generate` (`:729-799`) copies level 0 into a copy
  with room for the chain, packs each job with `ffi71::v3d_tfu71_pack` and
  runs it through `osal_v3d71_tfu` with `TFU_TIMEOUT_US` (`:95`, `:789`); a
  failed job marks the copy dead and answers 0. The copy then holds the chain
  (`chain`, `:268`) until the GL core asks for it back
  (`Textures::return_chain`, `:803`), when `chain_back` writes it into the
  storage (`:485`). The table's hooks are `table71.rs:2606` (`generate_mipmap`)
  and `:2622` (`return_mipmap_chain`), wired in the table at `:2907-2908`.
* **No `WITH_TFU` gate.** `HUB_IDENT1` bit 17 reads 0 on the Pi 5's 7.1.10
  although the TFU runs the job; nothing in the path reads it
  (`mip71.rs:29-32`).
* **Board.** `rpi5_tfu` PASS: one mip-chain job with `IOC 0x00086061`, levels
  0-6 checked, 0 px wrong, done by TFUC in 10 us
  (`407f5906e:tools/cts/RESULTS.md:1068`). `rpi5_cube_ours` PASS: level 1 of six faces
  by six TFU jobs with `IOC` through `v3d_tfu71`, 0 of 24 px wrong
  (`407f5906e:tools/cts/RESULTS.md:1070`).
* **Cube mipmaps: TFU jobs for all six faces.** `glGenerateMipmap` of a
  seamless cube map (RGBA8, `type_` cube, six square layers) is made by the
  TFU. `try_generate` (`table71tex.rs:729`) builds a cube binding
  (`GlTexBind71::cube`, `:737-738`) and declines by name anything that is
  not six square faces (`:733-736`). `mip71::plan` (`table71tex.rs:746`,
  `:779`; `mip71.rs:128-131`, `Target::Cube => 6`, `layer_count` `:143`)
  returns one job per face, each at the face's `texture71` `layer_stride`
  offset; level 0 of every face is tiled into one chain-sized copy
  (`:776`), and the jobs run in turn (`:780-796`, `osal_v3d71_tfu`), so the
  chain is one copy with `chain` set (`:797`). `chain_back`
  (`table71tex.rs:485-502`) writes levels 1.. of every layer back when the
  GL core reads them. Mesa itself does not send a cube to the TFU
  (`mip71.rs:36-40`: its state tracker blits), so this path is predicted,
  not Mesa's. Host test: `tests/v3d71_gl_cube_mip.rs:205`
  (`a_mipmapped_cube_draw_runs_a_tfu_job_per_face`: six jobs, `IOC` set, one
  copy) and `:213` (`each_face_job_makes_the_levels_of_its_own_face`:
  `IIA` = `IOA`, faces one `layer_stride` apart). Board: only the
  `rpi5_cube_ours` probe (above) has run cube TFU jobs; a mipmapped cube
  through the GL core has not been on the board.

## 7. The seamless cube map (U8)

Mesa's reading is in `docs/notes/v3d71-cube-seamless.md`: the 7.1 packets have
no cube field and no seamless field (the texture record's only type is the
data format; the sampler has none), a cube look-up (`TMUSCM`) is seamless at
7.1 and nothing turns that off (`sampler71.rs:14-17`, `v3d71-cube-seamless.md:43`,
`:47`). So the table's rules are:

* A cube binding needs its six layers (`texglue71.rs:523-524`,
  `Refusal::CubeLayers`); texture71 makes the layout with six layers, the
  record's depth is 6 and the array stride is the face stride / 64
  (`texture71.rs:563`, `v3d_tex71.h:106`, `:89-90`);
  `texstate71.rs:180-186` refuses a non-square cube or a layer count that is
  not a multiple of 6 by name.
* The sampler wraps are forced to CLAMP_TO_EDGE for a seamless cube
  (`texglue71.rs:625-629`; the same as Mesa's state tracker and Mesa's
  `gl_cube` reference, which shows wrap R 1 though GL left it at REPEAT,
  `texglue71.rs:43-49`). Seamless is GL_TEXTURE_CUBE_MAP_SEAMLESS, which
  is ES 3.0's: the table asks for it unless the build reports ES 2.0
  (`table71tex.rs:626`, `seamless: !crate::REPORT_ES2`), as Mesa sets
  `CubeMapSeamless` only for an ES 3 context. An ES 2.0 cube keeps GL's
  wraps (`sampler71.rs:14-22`): the GL core keys every cube look-up whose
  filters can see a seam (`LodKey::cube_noseam`), the compiler makes it a
  layer look-up of the face (`docs/v3d-noseamless-cube.md`), and the TMU
  wraps that look-up inside the face with the record's wrap modes. Forced to
  CLAMP_TO_EDGE there, a REPEAT cube read the edge texel where dEQP's
  non-seamless reference reads the opposite one (CLAMP and MIRROR agree at
  an edge, so only REPEAT shows it: `shaders.texture_functions.vertex.
  texturecubelod`, `texture.vertex.cube.wrap.repeat_repeat`). An unkeyed
  look-up (NEAREST filters) is TMUSCM, which ignores the wraps. The 4.2
  sampler keeps GL's wraps the same way (`src/v3d/texture.rs`, `sampler`).
* The look-up in the shader is the compiler's: a cube look-up at an explicit
  level uses `TMU_P2_CUBE_LOD` (`select.rs:155`).

**Evidence.** Host: `tests/v3d71_cube.rs` (state against `gl_cube.clif`) and
`tests/v3d71_gl_cube.rs:193-194` (a seamless cube draw through the GL core has
Mesa's texture and sampler state). Board: `rpi5_tex` PASS `v3d_cube: PASS
seamless=yes 0 of 54 samples wrong` (4x4 cube LINEAR at face centres, edges and
corners; `407f5906e:tools/cts/RESULTS.md:1069`), and `rpi5_cube_ours` PASS
`v3d_cube71: PASS seamless=yes 0 of 3456 px wrong` through our job builder
(`407f5906e:tools/cts/RESULTS.md:1070`). So U8 is answered yes: the 7.1.10 TMU filters
across cube edges, and now through the GL core's table on the board as well:
the gl_test cube case (115) is PASS in
`tools/cts/log/2026-12-16-pi5-gltest-97ccd0f5-tex/` (section 9). The
`REF_ADDRESS` that refused case 115 and the small textures of case 2 in the
earlier `-tex` slice had a small-copy cause, now fixed: a tiled copy is asked
of the OSAL in whole pages (`copy_bytes`, `src/v3d/table71tex.rs:385-387`,
module docs `:23-36`), so `gpu32` (`:389-390`) finds it page-aligned, and the
Zephyr OSAL's `z_gpu_alloc` (`src/osal/zephyr_v3d71.c:359`, align `:366`)
starts a request of a page or more on a page. A texture whose layout is under
a page now occupies a whole 4 KiB page.
Case 115 judges its interior LINEAR and NEAREST pixels and leaves the face-edge
pixels out, so seamless edges are still shown by the probes (section 7), not by this case.

## 8. What is refused, by name, and where

These strings are the table's own; the full list with the cases that meet
each is `docs/notes/v3d71-refusals.md` (sections 6 and 10). The line
numbers there are checked by `refusaldoc71c`; those below are this
commit's.

| Where | Names |
| --- | --- |
| `src/v3d/table71tex.rs:98-106` (`TABLE71TEX_REFUSALS`, `:98`) | a sampled texture with no CPU view; out of GPU memory for the tiled copy; copy not 4 KiB aligned inside 32 bits; storage texel size not the TMU format's; a binding of rendered depth whose stored image is not there; storage rows not at the copy's pitch |
| `src/v3d/texglue71.rs:334-372` (`Refusal`) | 2D array (`:334`), 3D (`:337`), a cube without its six faces, `bgra` on a class other than RGBA8 (`:354`), unknown texel class (`:351`), swizzle code, the program's return size against the format's (`:372`, `check_return_size`) |
| `src/v3d/texture71.rs:219-220` | compressed formats (`Compressed`, e.g. ETC2), separate stencil, texel size, zero size, levels beyond the chain, base level missing or above max, layout size, address overflow, texstate71's |
| `src/v3d/texstate71.rs:107` and the enum at `:30-90` | not a V3D 7.1 hub, revision below 7.1.5, zero size, dimension over 4096, layers over 2048, cube not square, cube faces, level out of range, transfer function other than none and sRGB, array stride missing, not 64-byte aligned or too large |
| `src/v3d/tfuplan71.rs:51-76`, `mip71.rs` | unsupported TFU type (depth, and 32-bit float types for mipmaps), level count, no level after the base, raster destination, source not the base; a refusal answers 0 and the GL core filters |
| `driver/src/v3d/v3d_tex71.c`, `v3d_tfu71.c` | a value that does not fit its field, never masked |

A failed `glGenerateMipmap` is not a GL error: the table logs
`yakogl/v3d71: glGenerateMipmap left to the CPU: <name>` and answers 0
(`table71tex.rs:719-727`). Every named refusal above is reached through the GL
core by `tests/v3d71_refusal_names.rs`.

## 9. What is still open

* A mipmapped cube through the GL core on the board (the TFU path is host-tested, section 6).
* The board, texture cases 2, 115 and 118 through the table: PASS. The slice
  `tools/cts/log/2026-12-16-pi5-gltest-97ccd0f5-tex/` (board `pi5`, set
  `gltest`) ran the three cases through the GL core and the 7.1 texture path:
  case 2 (the small textures, mip levels and two units), case 115 (the
  seamless cube: the first GL-path board answer for U8) and case 118 (mip
  chains, with `glGenerateMipmap` through the TFU with `IOC`). An earlier set
  of the same slices (`tools/cts/log/2026-12-14-pi5-gltest-2425b754-tex/`)
  had refused cases 2 and 115 at their first draw with `REF_ADDRESS`: the
  Zephyr OSAL placed a small tiled copy off a 4 KiB page; the whole-page copy
  (section 7) fixed that. The host evidence for the three cases is below.
  Case 115 does not judge the face-edge pixels: seamless edges through the GL core
  stay shown by the probes (`c675a6e6c:tools/cts/RESULTS.md:1068-1070`).
* 2D arrays, 3D textures, compressed formats and the TFU on non-2D shapes are
  refused, not drawn.

### Host evidence for cases 2, 115 and 118

`tests/v3d71_gl_texcases.rs` (header, lines 3-43) runs the three cases'
GL calls through the GL core and the 7.1 table on the host: one job per
`glFinish`, no GL error, no refusal. Nothing renders on the host, so
no pixel is checked. For every job the texture and sampler records are
compared with the table's own composition (`check_records`,
`tests/v3d71_gl_texcases.rs:317-339`); a Mesa reference is added where one
exists. The three-case run on one context is
`cases_2_115_118_run_in_a_row_on_one_context` (`:811`: 36 jobs, 2 TFU jobs).

* **Case 115** (`case_115_texcube_draws_mesas_gl_cube_records_job_by_job`,
  `:657`): all 12 draws (6 faces x 2 filters) against Mesa's `gl_cube`
  (`:663-670`). The texture record equals Mesa's with the base address moved
  to our copy (`:668`); the sampler record equals Mesa's whole, with no field
  changed (`:669`). The six 4x4 faces are one record of 6 layers (`:671`).
* **Case 118** (`case_118_texmip_draws_mesas_gl_mipgen_records_and_tfu_job`,
  `:753`): the one TFU job of `glGenerateMipmap` on texture G equals the
  SUBMIT_TFU line of `gl_mipgen.stdout` register for register, IOC included
  (`:762-789`); only the input and output addresses (`iia`, `ioa`) are
  compared with G's level 0 at our copy instead (`:784-786`). All 12 draws'
  texture records equal `gl_mipgen`'s at our copy (`:795-796`), and their
  samplers equal `gl_mipgen`'s with the draw's min filter and mip mode and
  CLAMP_TO_EDGE set (`:798-800`). The texel values are stand-ins (the
  records do not depend on them).
* **Case 2** (`case_2_texture_draws_with_the_composed_records_and_mesas_where_one_exists`,
  `:547`). Checked against Mesa: the 64x64 RGBA8 job's texture record (job 4)
  against `gl_tex2d` at our copy (`:563-565`) and its sampler with
  CLAMP_TO_EDGE (`:566-567`); the samplers of the mipmapped jobs 6, 9 and 10
  against `gl_mipgen`'s mip sampler with their own filters (`:569-574`).
  Checked against the composition and the GL sizes only, with no Mesa
  reference: the 2x2, 4x4, 8x8 and 1x1 textures, the three-level 4x4 chain's
  texture records and the two-unit job (`:553-561`). Also checked: the
  4x4 base's `glGenerateMipmap` makes one TFU job and nothing is left to the
  CPU (`:575-578`), but that job's registers are not compared with a Mesa
  job.
