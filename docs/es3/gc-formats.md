<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000UL: the texture descriptor of every storage class (formats-gc)

Item formats-gc of plan #19 (ES 3.0). For each `GLES_TEXFMT_*` storage class
of `src/core/backend.rs`: the texture-engine (TE) format the GC7000UL's texture
descriptor names it with, the swizzle, whether this core samples it and from
which HALTI level, how an integer sampler reads it, sRGB and border handling,
and what Mesa's etnaviv does where the hardware has no direct format. The
code is `src/vivante/texture.rs` (`gc_texfmt`, `format_words`) and
`src/shaderc/online/vivante/int_tex.rs`; the test is `tests/es3_formats_gc.rs`,
which reads section 2's table out of this file and compares every row with the
descriptor words the back end builds and with the rnndb header's values.

> Removed code: the tiled texture twin (`src/vivante/tiled_copy.rs`) and the
> knobs `gc_tiled_chain` and `gc_tiled_sample` are deleted (issue #24). Each
> uncompressed texture and single-sampled renderbuffer is one owned TILED
> resource, depth and depth-stencil ones SUPER_TILED, with no linear copy
> ([`gc-tiled-storage.md`](../notes/gc-tiled-storage.md) section 6).

## 1. Sources and the core

* **Mesa 26.2.1**, tag `mesa-26.2.1`, commit
  `da14d65e4499e66468094be52bff9ea0915a695e` (the tarball
  `third_party/mesa-26.2.1/UPSTREAM` names; the etnaviv driver is not
  vendored, it was read from the same release's source tree in the deps
  cache). Paths below are relative to its `src/`; `F` is
  `gallium/drivers/etnaviv/etnaviv_format.c`, `D` is
  `gallium/drivers/etnaviv/etnaviv_texture_desc.c`, `S` is
  `gallium/drivers/etnaviv/etnaviv_screen.c`, `X` is
  `etnaviv/hw/common_3d.xml.h`, `T` is `etnaviv/hw/texdesc_3d.xml.h`.
* The values themselves are the rnndb header the back end is written from,
  `driver/src/vivante/hw/common_3d.xml.h` (identical to `X` but for the added
  SPDX first line, so its line numbers are `X`'s plus one).
* **The core**: GC7000UL, model 0x7000 revision 0x6204 (i.MX8MP), the hwdb row
  `etnaviv/hwdb/nxp/gc_feature_database.h:18841`, with **HALTI0 to HALTI5**
  all set (`docs/es3/backend-caps.md` §1.2). Every HALTI gate of
  `gpu_supports_texture_format` (`S:394-449`) is therefore met: sRGB and the
  extended (`EXT_FORMAT`) formats need HALTI0 (`S:406-410`), snorm HALTI1
  (`S:416-417`), pure integer and float HALTI2 (`S:419-421`), the 128-bit
  integer formats HALTI5 and the 128-bit float ones HALF_FLOAT
  (`S:423-429`). This core takes the descriptor path (halti >= 5,
  `D:139-207`), not the TE_SAMPLER registers (`etnaviv_texture_state.c`).

How etnaviv writes the format: `translate_texture_format` (`F:275-294`)
returns the table's `.tex` (`F:86-273`); a value with `EXT_FORMAT` goes into
`TEXDESC_CONFIG1.FORMAT_EXT` with `CONFIG0.FORMAT` 0, any other into
`CONFIG0.FORMAT` (`D:179-186`). The swizzle is the view's, in
`CONFIG1.SWIZZLE_*` (`get_texture_swiz`, `F:346-384`): the format's own
channels with the view's GL_TEXTURE_SWIZZLE_* on top (R8_UNORM, emulated
with L8, and DXT1_RGB patch it). This back end composes the same way:
`descriptor_swizzle` (`src/vivante/texture.rs`) takes the format's channels
(identity, with the no-alpha ONE and the depth-luminance (d, d, d, 1)) and
applies `GlesTextureBind::swizzle` (`swizzle_source`) on top; the wrap in
the W direction (`SAMP_CTRL0`) is `wrap_r` for a 3D texture. Both are in
the tree (`840ea7ec`; `tests/es3_tex_swizzle_gc.rs`,
`docs/notes/gc-texture-swizzle-wrap.md`). A 128-bit class takes no GL swizzle: a
binding whose swizzle the two planes cannot express is refused by name
(below, section 3). A pure signed-integer format with
8- or 16-bit channels also sets `CONFIG2.SIGNED_INT8` / `SIGNED_INT16`
(`D:187-189`; `X:165-166`). `SAMP_CTRL0.INT_FILTER` is set for a unorm,
non-sRGB format that is not R10G10B10A2 or ETC2 R11/RG11, outside 3D, without
anisotropy (`texture_use_int_filter`, `F:296-338`). sRGB is
`SAMP_CTRL1.SRGB` on the format of the same class without the sRGB curve
(`D:246-247`; `F:278`).

## 2. The table

Columns: the storage class; the TE format by its rnndb name (`TEXTURE_FORMAT_*`
in CONFIG0, `TEXTURE_FORMAT_EXT_*` in CONFIG1, `none` where the descriptor
decodes nothing); the swizzle the descriptor writes for a texture that has
alpha (four of `R G B A 0 1`); CONFIG2's sign bit; INT_FILTER; whether the
GC7000UL samples the format and the HALTI gate (`S:`); whether the class is
in `GC_SAMPLED_TEXFMTS` (`src/core/backend.rs`, the mask the GL core stores
natively by; the linear ETC block classes are not in any back end's mask, the GL
core's compressed upload picks them, and the sRGB ones are in the PowerVR's and this one's); the integer sampler; sRGB and border; Mesa's fallback; Mesa's
row.

Every row: no border. ES 3.0 has no `CLAMP_TO_BORDER` (that is ES 3.2 /
EXT_texture_border_clamp); etnaviv maps it to CLAMP_TO_EDGE ("XXX",
`gallium/drivers/etnaviv/etnaviv_translate.h:173-174`) and never writes the
descriptor's border words (`T:170,194-200`; no reference in `D`). The GL
core's `no_alpha` (a GL_RGB / GL_LUMINANCE base) turns the alpha swizzle into
`1`, and `depth_luminance` the green and blue into `R`, for every class
(`texture.rs` `format_words`); the column is the swizzle without them, and without the GL
swizzle of the binding (section 1), which is composed on top for every class
but the 128-bit ones (refused when not identity, section 3).

| class | TE format | swizzle | CONFIG2 | INT_FILTER | GC7000UL samples it | in mask | integer sampler | sRGB, border | Mesa's fallback | Mesa |
|---|---|---|---|---|---|---|---|---|---|---|
| `GLES_TEXFMT_RGBA8` | `TEXTURE_FORMAT_A8B8G8R8` | RGBA | - | yes | yes (no gate) | yes | - | linear; none | - (R,G,B,A bytes: A8B8G8R8; a texture the PE wrote, B,G,R,A, is A8R8G8B8, which is Mesa's own choice for its PE-order resources, `F:155,417-425`) | `F:155,164`; `X:52` |
| `GLES_TEXFMT_ETC2_RGB` | `TEXTURE_FORMAT_EXT_NONE` | RGB1 | - | yes | yes (HALTI0) | no (block) | - | linear; none | the extended format 0 ("Extd. format NONE doubles as ETC2_RGB8") decodes ETC1 blocks and ETC2's T, H and planar modes; ES 2.0 ETC1 textures go through it too (a strict superset) | `F:237,244`; `X:65-67` |
| `GLES_TEXFMT_ETC2_RGBA` | `TEXTURE_FORMAT_EXT_RGBA8_ETC2_EAC` | RGBA | - | yes | yes (HALTI0) | no (block) | - | linear; none | - | `F:246`; `X:68` |
| `GLES_TEXFMT_ETC2_RGB_PT` | `TEXTURE_FORMAT_EXT_RGB8_PUNCHTHROUGH_ALPHA1_ETC2` | RGBA | - | yes | yes (HALTI0) | no (block) | - | linear; none | - | `F:245`; `X:67` |
| `GLES_TEXFMT_ETC2_SRGB_RGB` | `TEXTURE_FORMAT_EXT_NONE` | RGB1 | - | no | yes (HALTI0) | yes | - | sRGB; none | - (etnaviv samples it as the ETC2 block format of its non-sRGB counterpart, `F:278`, with `SAMP_CTRL1.SRGB`, `D:246-247`; in the mask since etc2-srgb-gc, so the GL core stores GL_COMPRESSED_SRGB8_ETC2 as blocks here) | `F:244`, `F:278`; `X:66` |
| `GLES_TEXFMT_ETC2_SRGB_RGBA` | `TEXTURE_FORMAT_EXT_RGBA8_ETC2_EAC` | RGBA | - | no | yes (HALTI0) | yes | - | sRGB; none | - (as the row above; GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC) | `F:246`, `F:278`; `X:68` |
| `GLES_TEXFMT_RGB565` | `TEXTURE_FORMAT_R5G6B5` | RGBA | - | yes | yes (no gate) | yes | - | linear; none | - (B5G6R5_UNORM, red in the high bits as GL's 5_6_5) | `F:114`; `X:54` |
| `GLES_TEXFMT_RGBA16F` | `TEXTURE_FORMAT_EXT_A16B16G16R16F` | RGBA | - | no | yes (HALTI2) | yes | - | linear; none | - | `F:205`; `S:419-421`; `X:75` |
| `GLES_TEXFMT_R16F` | `TEXTURE_FORMAT_EXT_R16F` | RGBA | - | no | yes (HALTI2) | yes | - | linear; none | - (the TE fills G, B with 0 and A with 1) | `F:106`; `X:73` |
| `GLES_TEXFMT_R32F` | `TEXTURE_FORMAT_EXT_R32F` | RGBA | - | no | yes (HALTI2) | yes | - | linear; none | - | `F:140`; `X:76` |
| `GLES_TEXFMT_L8` | `TEXTURE_FORMAT_L8` | RGBA | - | yes | yes (no gate) | yes | - | linear; none | - (L8_UNORM; Mesa's R8_UNORM is L8 with G, B swizzled to 0, `F:364-370`) | `F:96,88`; `X:45` |
| `GLES_TEXFMT_A8` | `TEXTURE_FORMAT_A8` | RGBA | - | yes | yes (no gate) | yes | - | linear; none | - | `F:95`; `X:44` |
| `GLES_TEXFMT_LA8` | `TEXTURE_FORMAT_A8L8` | RGBA | - | yes | yes (no gate) | yes | - | linear; none | - | `F:111`; `X:47` |
| `GLES_TEXFMT_R11G11B10F` | `TEXTURE_FORMAT_EXT_B10G11R11F` | RGBA | - | no | yes (HALTI2: float) | yes | - | linear; none | - (R in the low 11 bits, GL's 10F_11F_11F_REV word) | `F:187`; `S:419-421`; `X:91` |
| `GLES_TEXFMT_RGB9E5` | `TEXTURE_FORMAT_E5B9G9R9` | RGBA | - | no | yes (HALTI2: float) | yes | - | linear; none | - (a CONFIG0 format, not an extended one) | `F:186`; `S:419-421`; `X:64` |
| `GLES_TEXFMT_RGB10A2` | `TEXTURE_FORMAT_EXT_A2B10G10R10` | RGBA | - | no | yes (HALTI0) | yes | - | linear; none | - (no INT_FILTER by name, `F:330-331`; rendered too, section 6) | `F:167`; `S:409-410`; `X:78` |
| `GLES_TEXFMT_RGB10A2UI` | `TEXTURE_FORMAT_EXT_A2B10G10R10UI` | RGBA | - | no | yes (HALTI2: integer) | yes | `usampler*`: the raw 10/10/10/2-bit integers | linear; none | - | `F:170`; `S:419-421`; `X:92` |
| `GLES_TEXFMT_RGBA8_SNORM` | `TEXTURE_FORMAT_EXT_A8B8G8R8_SNORM` | RGBA | - | no | yes (HALTI1: snorm) | yes | - | linear; none | - (R8/RG8 snorm have their own EXT formats, `F:89,119`; the GL core widens them to RGBA) | `F:156`; `S:416-417`; `X:83` |
| `GLES_TEXFMT_RGBA8UI` | `TEXTURE_FORMAT_EXT_A8B8G8R8I` | RGBA | - | no | yes (HALTI2: integer) | yes | `usampler*`: the bytes, zero-extended | linear; none | - (one format for both signs; R8/RG8 have EXT_R8I/EXT_G8R8I, `F:90-91,120-121`) | `F:159`; `D:187-189`; `X:87` |
| `GLES_TEXFMT_RGBA8I` | `TEXTURE_FORMAT_EXT_A8B8G8R8I` | RGBA | `SIGNED_INT8` | no | yes (HALTI2: integer) | yes | `isampler*`: the bytes, sign-extended by CONFIG2 | linear; none | - | `F:160`; `D:187-189`; `X:87,165` |
| `GLES_TEXFMT_RGBA16UI` | `TEXTURE_FORMAT_EXT_A16B16G16R16I` | RGBA | - | no | yes (HALTI2: integer) | yes | `usampler*`: the halves, zero-extended | linear; none | - (R16/RG16 have EXT_R16I/EXT_G16R16I, `F:102-103,147-148`) | `F:201`; `D:187-189`; `X:90` |
| `GLES_TEXFMT_RGBA16I` | `TEXTURE_FORMAT_EXT_A16B16G16R16I` | RGBA | `SIGNED_INT16` | no | yes (HALTI2: integer) | yes | `isampler*`: the halves, sign-extended by CONFIG2 | linear; none | - | `F:202`; `D:187-189`; `X:90,166` |
| `GLES_TEXFMT_RGBA32UI` | `TEXTURE_FORMAT_EXT_G32R32I` | RGBA | - | no | yes, as two planes (HALTI5): the format of each plane; in the mask (`8f019dae`) | yes | `usampler*`/`isampler*`: the planes' R,G halves joined (section 3); GL_RGB32UI stores alpha 1 (`tests/es3_rgb32_alpha.rs`) | linear; none | two G32R32I planes (R,G then B,A), a companion sampler slot and the shader's two look-ups joined (`etnaviv_nir_lower_128bit.c:89-170`; `etnaviv_texture_state.c:286-296,516-557`); R32UI and RG32UI are EXT_R32I / EXT_G32R32I on HALTI5 (`F:286-291`) | `F:229`; `S:423-429`; `X:96` |
| `GLES_TEXFMT_RGBA32I` | `TEXTURE_FORMAT_EXT_G32R32I` | RGBA | - | no | yes, as two planes (HALTI5): the format of each plane, no CONFIG2 sign bit for 32-bit channels (`D:187-189`); in the mask (`8f019dae`) | yes | `isampler*`: the planes' R,G halves joined, as RGBA32UI (section 3); GL_RGB32I stores alpha 1 (`tests/es3_rgb32_alpha.rs`) | linear; none | as RGBA32UI | `F:230`; `S:423-429`; `X:96` |
| `GLES_TEXFMT_RGBA32F` | `TEXTURE_FORMAT_EXT_G32R32F` | RGBA | - | no | yes, as two planes (HALF_FLOAT): the format of each plane; in the mask (`8f019dae`) | yes | - | linear; none | two G32R32F planes, as RGBA32UI; the GL core stores RGBA32F / RGB32F / RG32F here, RGB32F with alpha 1 (GL_RGBA32F through `sized_format`'s `rgba32f_own_class`, `681b728b`, `src/gl/texture.rs`; `docs/es3/sized-formats.md`) | `F:233`; `S:423-429`; `X:77` |
| `GLES_TEXFMT_SRGB8_A8` | `TEXTURE_FORMAT_A8B8G8R8` | RGBA | - | no | yes (HALTI0) | yes | - | `SAMP_CTRL1.SRGB`; none | - (the RGBA8 row, its non-sRGB counterpart, `F:278`; no INT_FILTER for sRGB, `F:317-318`) | `D:246-247`; `S:406-407` |
| `GLES_TEXFMT_R32UI` | `TEXTURE_FORMAT_EXT_R32I` | RGBA | - | no | yes (HALTI5: `TEXTURE_FORMAT_EXT_R32I`, 0x23); in the mask (gc-r32-flip) | yes | - | linear; none | - (own class since gc-r32-flip, `b5e04b14`; before it GL_R32UI was stored in RGBA32UI, which this back end refuses. One format for both signs, no CONFIG2 bit for 32-bit channels, `D:187-189`) | `F:137,286-291`; `X:95` |
| `GLES_TEXFMT_R32I` | `TEXTURE_FORMAT_EXT_R32I` | RGBA | - | no | yes (HALTI5: `TEXTURE_FORMAT_EXT_R32I`, 0x23); in the mask (gc-r32-flip) | yes | - | linear; none | - (as R32UI; before the flip it was stored in RGBA32I) | `F:136,286-291`; `X:95` |
| `GLES_TEXFMT_RG32UI` | `TEXTURE_FORMAT_EXT_G32R32I` | RGBA | - | no | yes (HALTI5: `TEXTURE_FORMAT_EXT_G32R32I`, 0x24); in the mask (gc-r32-flip) | yes | - | linear; none | - (as R32UI; the table's EXT_G32R32F, `F:209`, is replaced on HALTI5) | `F:209,286-291`; `X:96` |
| `GLES_TEXFMT_RG32I` | `TEXTURE_FORMAT_EXT_G32R32I` | RGBA | - | no | yes (HALTI5: `TEXTURE_FORMAT_EXT_G32R32I`, 0x24); in the mask (gc-r32-flip) | yes | - | linear; none | - (as RG32UI; before the flip it was stored in RGBA32I) | `F:210,286-291`; `X:96` |
| `GLES_TEXFMT_R8_SNORM` | `TEXTURE_FORMAT_EXT_R8_SNORM` | RGBA | - | no | yes (HALTI1: snorm: `TEXTURE_FORMAT_EXT_R8_SNORM`, 0x0e); in the mask (gc-narrow-flip) | yes | - | linear; none | - (GL-core class, stored in RGBA8_SNORM where the mask lacks the class, then RGBA16F meanwhile) | `F:89`; `X:80` |
| `GLES_TEXFMT_RG8_SNORM` | `TEXTURE_FORMAT_EXT_G8R8_SNORM` | RGBA | - | no | yes (HALTI1: snorm: `TEXTURE_FORMAT_EXT_G8R8_SNORM`, 0x0f); in the mask (gc-narrow-flip) | yes | - | linear; none | - (GL-core class, stored in RGBA8_SNORM where the mask lacks the class, then RGBA16F meanwhile) | `F:119`; `X:81` |
| `GLES_TEXFMT_R8UI` | `TEXTURE_FORMAT_EXT_R8I` | RGBA | - | no | yes (HALTI2: integer: `TEXTURE_FORMAT_EXT_R8I`, 0x15); in the mask (gc-narrow-flip) | yes | - | linear; none | - (GL-core class, stored in RGBA8UI where the mask lacks the class meanwhile) | `F:90`; `X:85` |
| `GLES_TEXFMT_R8I` | `TEXTURE_FORMAT_EXT_R8I` | RGBA | `SIGNED_INT8` | no | yes (HALTI2: integer: `TEXTURE_FORMAT_EXT_R8I`, 0x15); in the mask (gc-narrow-flip) | yes | - | linear; none | - (GL-core class, stored in RGBA8I where the mask lacks the class meanwhile) | `F:91`; `D:187-188`; `X:85,165` |
| `GLES_TEXFMT_RG8UI` | `TEXTURE_FORMAT_EXT_G8R8I` | RGBA | - | no | yes (HALTI2: integer: `TEXTURE_FORMAT_EXT_G8R8I`, 0x16); in the mask (gc-narrow-flip) | yes | - | linear; none | - (GL-core class, stored in RGBA8UI where the mask lacks the class meanwhile) | `F:120`; `X:86` |
| `GLES_TEXFMT_RG8I` | `TEXTURE_FORMAT_EXT_G8R8I` | RGBA | `SIGNED_INT8` | no | yes (HALTI2: integer: `TEXTURE_FORMAT_EXT_G8R8I`, 0x16); in the mask (gc-narrow-flip) | yes | - | linear; none | - (GL-core class, stored in RGBA8I where the mask lacks the class meanwhile) | `F:121`; `D:187-188`; `X:86,165` |
| `GLES_TEXFMT_R16UI` | `TEXTURE_FORMAT_EXT_R16I` | RGBA | - | no | yes (HALTI2: integer: `TEXTURE_FORMAT_EXT_R16I`, 0x18); in the mask (gc-narrow-flip) | yes | - | linear; none | - (GL-core class, stored in RGBA16UI where the mask lacks the class meanwhile) | `F:102`; `X:88` |
| `GLES_TEXFMT_R16I` | `TEXTURE_FORMAT_EXT_R16I` | RGBA | `SIGNED_INT16` | no | yes (HALTI2: integer: `TEXTURE_FORMAT_EXT_R16I`, 0x18); in the mask (gc-narrow-flip) | yes | - | linear; none | - (GL-core class, stored in RGBA16I where the mask lacks the class meanwhile) | `F:103`; `D:187-189`; `X:88,166` |
| `GLES_TEXFMT_RG16UI` | `TEXTURE_FORMAT_EXT_G16R16I` | RGBA | - | no | yes (HALTI2: integer: `TEXTURE_FORMAT_EXT_G16R16I`, 0x19); in the mask (gc-narrow-flip) | yes | - | linear; none | - (GL-core class, stored in RGBA16UI where the mask lacks the class meanwhile) | `F:147`; `X:89` |
| `GLES_TEXFMT_RG16I` | `TEXTURE_FORMAT_EXT_G16R16I` | RGBA | `SIGNED_INT16` | no | yes (HALTI2: integer: `TEXTURE_FORMAT_EXT_G16R16I`, 0x19); in the mask (gc-narrow-flip) | yes | - | linear; none | - (GL-core class, stored in RGBA16I where the mask lacks the class meanwhile) | `F:148`; `D:187-189`; `X:89,166` |

## 3. Integer samplers

**The look-up is the float one.** etnaviv emits an `isampler*`/`usampler*`
look-up as the same `texld` / `texldl` / `texldb` / `txf` it emits for a
float sampler, with nothing that names the result type
(`gallium/drivers/etnaviv/etnaviv_compiler_nir_emit.c:206-247`, called from
`etnaviv_compiler_nir.c:538-570`), and its texture lowering
(`etnaviv_nir_lower_texture.c:449-499`) has no integer case: the TE returns
the texel's integers in the destination register, sign-extended for the
signed formats by CONFIG2 (`D:187-189`).

The online compiler did the opposite: its selector (`src/shaderc/online/
select.rs`, `ir::Op::es100_tex`, `three_lane_lookup`, `fetch_level`) matched
only a float result and refused every integer look-up by name ("an ES 3.00
texture look-up (... an integer result ...) is not selected yet"). Now
`vivante::int_tex::float_typed_lookups` runs on the GC7000's module before
selection (`codegen.rs` `compile_vivante`) and gives every non-shadow integer
look-up the float result type, so it selects as the float shape of the same
dimension and level: `texture`, `textureLod`, `texture` with a bias,
`textureProj` and `texelFetch` on 2D, 3D, 2D array and (but `texelFetch`)
cube. The value's consumers are unchanged and read the register as the
integers it holds: `vec4(texture(u, uv))` is the front end's own `u2f`, an
integer output is a plain move. A look-up the float path does not select
either (an offset, a gradient, a cube `texelFetch`) is still refused by name.

**Filtering.** ES 3.0 3.8.13 makes an integer texture complete only with
NEAREST filters (the GL core, `docs/es3/sized-formats.md`); `INT_FILTER` is
off for every integer class (`F:313-315`: unorm only), and the descriptor
carries no other filter state.

**The 128-bit classes are not decoded as one format.** The TE has no 128-bit
format. Mesa splits RGBA32F/I/UI into two G32R32 planes in its own resource
layout, binds a companion sampler slot to the second plane, and rewrites each
look-up into two whose R,G halves it joins (`etnaviv_nir_lower_128bit.c:89-170`,
keyed per draw on `tex_is_128bit`). Here the GL core keeps the 16-byte texels
interleaved, and a `usampler2D` names an RGBA8UI and an RGBA32UI texture
alike, so the same program needs both shapes: the compiler's plane join
(`src/shaderc/online/vivante/wide128.rs`) is chosen per draw
(`src/gl/draw.rs`, `wide128_variant`, from `vivante::texture::wide128_sampled`).
`gc_texfmt` still reports the classes as not decoded (no single descriptor
reads one); a binding without a companion slot or owned planes samples the
back end's black texel, with a log line naming the class (`emit_slot`), not
texels read as another format.

Mesa's design is in and offered (`8f019dae`: RGBA32F/UI/I are in
`GC_SAMPLED_TEXFMTS`, and `681b728b` stores GL_RGBA32F in the class, so the
GL core stores them here): the owned layout holds
16-byte texels as two page-aligned G32R32 planes, which the CPU tile
de-interleaves at upload, and
`emit_slot` emits the descriptor pair (`EXT_G32R32F` / `EXT_G32R32I`, the
row's TE format) at the unit's slot and at a companion packed after the
stage's own slots (`tests/es3_wide128_gc.rs`, `es3_wide128_planes_gc.rs`,
`es3_wide128_slots_gc.rs`); the compiler joins the two look-ups. The board has
sampled them: their `texture.format` cases have run on the Armadillo-X2 in place
of the i.MX8MP, from owned storage's planes too
(the X2 records are the slices under `tools/cts/log/`, read with
`python3 -I tools/cts/slices.py families --rules
tools/cts/x2-gles3-families --board x2 --set gles3`). A GL texture swizzle the planes cannot
express (a channel moved across the planes, or ZERO/ONE on a lane; ONE on
alpha of a GL_RGB32* texture is fine, its stored alpha is 1) is refused by
name (`its texture swizzle is not joined by the 128-bit planes`,
`src/gl/draw.rs`, `wide128_swizzle_refusal`): the draw is dropped with
GL_NO_ERROR, not drawn with the swizzle ignored. A `textureGather` on a keyed unit stays
refused by name, and RGBA32I/UI as a render target stays refused
(`GC_INT_RT_128BPP`). The design
and the companion-slot policy are in
`docs/notes/gc-128bit-texture-sampling.md`; the GL texture swizzle on these
classes (refused by name unless identity, until the join learns it) in `docs/notes/gc-128bit-swizzle.md`.

## 4. Status and what is left

Built (host tested; for what has run on the GPU, see the record under "Left"):

1. The descriptor decodes R11G11B10F, RGB9E5, RGB10A2, RGB10A2UI,
   RGBA8_SNORM, RGBA8UI/I, RGBA16UI/I and R32I/UI, RG32I/UI (section 2), in dEQP case-count
   order (the 16- and 8-bit integer formats first, about 205 mustpass cases
   each in `texture.format` + `texture.specification`; snorm 101; RGB10_A2UI,
   R11F_G11F_B10F, RGB9_E5 and RGB10_A2 about 25 each). An RGBA16UI or
   RGBA16I texture has 8-byte texels and is stored as RGBA16F is: one TILED
   resource with a page-aligned base, which the texture unit samples, with no
   linear copy (`src/vivante/owned.rs` `layout_of`, `WIDE_BASE_ALIGN`).
2. Integer look-ups select (section 3).

**In `GC_SAMPLED_TEXFMTS`** (`src/core/backend.rs`): the eight classes above and
R32UI, R32I, RG32UI, RG32I (`b5e04b14`) are in the mask, so the GL core
stores them natively on this back end; so is `GLES_TEXFMT_RGB10A2`, which
the pixel engine also renders (section 6). RGBA32F, RGBA32UI and RGBA32I are
in the mask as two planes (`8f019dae`, section 3), and so are the ten
narrow classes, R8/RG8 snorm, R8/RG8 and R16/RG16 integer (classes 30-39,
`gc-narrow-flip`; the words are those of `F:89-91,102-103,119-121,147-148`,
unchanged by the flip). The test fails when
the mask and the `in mask` column disagree. The two compressed
sRGB ETC2 classes are in the mask too (etc2-srgb-gc): the GL core stores
GL_COMPRESSED_SRGB8_ETC2 and GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC as blocks
and lists them in GL_COMPRESSED_TEXTURE_FORMATS (5 formats), sampled as the
non-sRGB class's block format with `SAMP_CTRL1.SRGB` (section 2).

Left (nothing in the sampling classes; what stays is the board's):

4. RGBA32F/I/UI as two planes (section 3), R32I/UI and RG32I/UI, and the
   narrow classes 30-39 are all in the mask; their dEQP `texture.format`
   cases have run on the board
   (measured on the Armadillo-X2, on owned storage too). GL_RGBA32F is stored in the 128-bit class (`sized_format`'s
   `rgba32f_own_class`). The 32-bit integer texture colour attachments have
   `integer_texture_surface` rows (`6c5b004f`, `src/gl/framebuffer.rs`) and a
   host test (`tests/es3_int32_rt_gc.rs`; `docs/es3/int-rt-gc.md`).
5. (done: the narrow classes are Mesa's EXT_R8_SNORM / G8R8_SNORM / R8I /
   G8R8I / R16I / G16R16I rows, one per class, since `gc-narrow-flip`. A draw
   that needs a sampler slot past 31, the 128-bit planes included, is
   refused by name: `emit_textures_inner`.)

## 5. Host dEQP (GPU=vivante, HOST-ONLY)

`tools/cts/host-deqp-run.sh --gpu=vivante --module=gles3`, filters
`functional.texture.format.` and `functional.texture.specification.`. The
host's Linux OSAL reads every pixel black, so a render verdict means nothing;
what the run shows is which cases get past upload and compile.

Run 2026-10-22, library at `c206c2aa` (this item) and with the one-line
compiler hook taken out for "before" (the descriptor change cannot move a host
outcome while the mask is unchanged), VK-GL-CTS `93bca01`, surface 256x256.
"Upload" counts the cases ending in GL_INVALID_OPERATION at `glTexImage*`
(the GL core's refusal by name), "compile" those ending in a refused shader;
the rest of the failures are image comparisons against a black read-back.

| run | `texture.format` (546) | `texture.specification` (1,163) |
|---|---|---|
| before (base `70142d35` behaviour) | 498 fail, 48 n/s; upload 200, compile 0, image 298 | 6 pass, 1,157 fail; upload 448 (`es3fTextureSpecificationTests.cpp:220`), compile 0, image 706, fbo 3 |
| after (this item, mask unchanged) | **identical** (the failure lists compare byte for byte) | **identical** |
| the eight classes in `GC_SAMPLED_TEXFMTS` (measured on the commit that added them, HOST-ONLY) | 498 fail, 48 n/s; upload 64, compile 0, image 434 | 6 pass, 1,157 fail; upload 141, compile 0, image 1,013, fbo 3 |
| the same mask without this item's compiler pass | upload 64, **compile 136** (`glsTextureTestUtil.cpp:411`), image 298 | upload 141, **compile 307** (`sglrGLContext.cpp:863`), image 706 |

Read: with the eight classes in the mask, 136 + 307 = 443 cases get past upload and
compile that the integer sampler refusal would otherwise stop, and 204 of the
205 remaining upload refusals (64 + 141) are the 32-bit integer formats
(R/RG/RGB/RGBA 32I/UI, the RGBA32UI/I class, section 3); the other is
`specification.random_teximage2d.cube_7`, not traced. The run predates the R32I/UI and
RG32I/UI classes (`b5e04b14`), the GL texture swizzle (`840ea7ec`) and the
`integer_texture_surface` rows (`6c5b004f`); it was not repeated here.
A host run cannot say whether those cases then pass; GPU results are the Armadillo-X2
records under `tools/cts/log/`.

Run 2026-11-19 for `gc-narrow-flip` (`ed77c9ab`: classes 30-39, the 32-bit
integer classes, RGBA32F/UI/I as two planes and the compressed sRGB ETC2 classes
all in the mask), VK-GL-CTS `93bca01`, HOST-ONLY:

| run | `texture.format` (546) | `texture.specification` (1,163) |
|---|---|---|
| `ed77c9ab` (mask: every ES 3.0 sampled class) | 530 fail, 16 n/s; upload 0, compile 0, image 530 | 9 pass, 1,154 fail; upload 0, compile 0, image 1,154 |

No case ends in a refusal: every failure is "Image comparison failed" (the
host reads black), so the 205 upload refusals of the 2026-10-22 baseline (64 + 141)
are gone, and so are the compile refusals. The 16 `texture.format`
not-supported cases are dEQP's own (formats the context does not report). This
includes the compressed sRGB ETC2 cases, whose glCompressedTexImage* was
GL_INVALID_ENUM before: none refuses now. Whether they render is not
something this run shows (the GPU results are the records under
`tools/cts/log/`). The same commit's `functional.fbo` (2,028: 563
pass, 1,210 fail, 255 n/s) and `functional.fragment_out` (940: 825 fail, 115
n/s) groups carry upload-free failures too, but also GL_INVALID_OPERATION at the
draw in 124 fragment_out cases (96 integer-format cases: 48 RGBA32I/UI, the by-name refusals, and 48
RG32I/UI and RGBA16I/UI, not traced, since `int-rt-gc.md` has those drawn;
and 28 `random`) and GL_INVALID_ENUM at framebuffer
setup in 26: these belong to the render-target work (`docs/es3/int-rt-gc.md`),
not to sampling, and were not traced here.

## 6. RGB10_A2 as a render target (`gc-rgb10a2-held-rgba8`)

GL_RGB10_A2 is its own surface on this back end, `GLES_SURF_RGB10_A2`, the
10/10/10/2 unorm word of the class `GLES_TEXFMT_RGB10A2` (red in the low 10
bits, alpha in the top 2: GL's `UNSIGNED_INT_2_10_10_10_REV`). Before, the
class was out of `GC_SAMPLED_TEXFMTS`, so `rt_format_drawable` said no and
the GL core held the format as RGBA8: a GL_RGB10_A2 renderbuffer answered
8/8/8/8 to GL_RENDERBUFFER_RED/GREEN/BLUE/ALPHA_SIZE where dEQP wants
10/10/10/2 (`es3fRboStateQueryTests.cpp:223`).

* **Sampling**: the table's row (section 2), `TEXTURE_FORMAT_EXT_A2B10G10R10`
  in `TEXDESC_CONFIG1`, no INT_FILTER (`F:330`).
* **Rendering**: Mesa gives R10G10B10A2_UNORM the PE format
  `PE_FORMAT_A2B10G10R10` (0x16, `F:167`; `etnaviv/hw/state_3d.xml.h:102`),
  an extended one (`>= PE_FORMAT_R16F`: `PE_COLOR_FORMAT.FORMAT_EXT` with
  `FORMAT_MASK`, `etnaviv_state.c:281-283`; `PE_RT_CONFIG`'s format for
  targets 1-7) and renderable from HALTI0 (`S:510-512`). The PE writes the
  word in the texel layout, no R/B swap (the format has no `PE_FORMAT_RB_SWAP`
  bit, `F:52-55`), so the GL core reads it back as stored.
  `vivante::backend::pe_color_format` maps the surface to it; the fragment
  output mode stays the unorm one (`shader.rs` `ps_color_output_mode`: only
  integer targets take another), and blending is the PE's on the unorm word.
* **What stays on the GL core**: glReadPixels (GL_RGBA with
  GL_UNSIGNED_INT_2_10_10_10_REV, the implementation read pair, or
  GL_UNSIGNED_BYTE scaled field by field), glBlitFramebuffer (decode,
  convert, encode, `gl/blit.rs`) and glGenerateMipmap (the CPU box filter: the
  PE mipmap path, `vivante/mipmap.rs`, takes RGBA8 only), the same code the
  PowerVR's RGB10_A2 surface uses (`docs/es3/pvr-formats.md` 10.1).
* **Not taken**: the resolve engine's colour fill (`rs_clear_of` takes
  A8R8G8B8 / X8R8G8B8 targets only, so a clear is the clear quad) and the
  tiled colour shadow (`tiled_rt_spec` of `tiled_rt.rs`, deleted since, issue
  #24; the surface is owned storage drawn in place).
* **Multisampling**: a 4x colour renderbuffer holds its samples in its own
  storage, 2 x 2 texels a pixel (`src/vivante/ms_colour.rs`), and so does a
  4x EGL surface. The samples of a renderbuffer are averaged when a
  glBlitFramebuffer reads it; a surface's are averaged into its rows where
  the command stream leaves it and where a kick ends. Several 4x targets are
  drawn in one draw. Half floats have no 4x form: the resolve engine averages
  none, and such a renderbuffer is stored and drawn with one sample a pixel
  (`docs/notes/es3-msaa-renderbuffers.md` (c3)).
* **4x GL_RGB10_A2**: `msaa_hw::gc::rs_resolve_format_of_surface` has no row
  for the 10/10/10/2 word, so a GL_RGB10_A2 renderbuffer of more than one
  sample is not this surface: the GL core stores it as RGBA8888
  (`rgb10a2_renderbuffer_surface`, `src/gl/framebuffer.rs`), draws it with
  its samples and resolves it as RGBA8, alone and beside a 4x depth or
  stencil image, and its size queries report 8/8/8/8 (`tests/gc_ms_rgb10a2.rs`).
  That is fewer than the 10 bits a colour ES 3.0 section 4.4.2.2 asks for;
  Mesa's etnaviv offers the format at one sample only and goes on to an 8-bit
  one. Mesa's RS/BLT format for the word (`BLT_FORMAT_A2R10G10B10`,
  `etnaviv_translate.h:342-344`) is not used.

`tests/gc_rgb10a2_rt.rs` holds the size queries, completeness, the
`PE_COLOR_FORMAT` word of a draw into the surface and the descriptor word of
a texture of the class. Board status: the cases of this cause pass on the
GC7000UL (measured on the Armadillo-X2).
