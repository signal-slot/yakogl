<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# PowerVR: what it takes to claim GL_EXT_color_buffer_float

Plan #400, item `design-cbfloat`, written 2026-11-29 at `7183f6713`. Docs
only: no code change, no host dEQP run, no board run. Every `file:line`
below is of that commit.

Marks: **[C]** read in this tree's code, **[M]** read in Mesa 26.2.1
(`src/imagination/`, the checkout the deps cache holds), **[B]** counted from
the board's not-pass list (`docs/es3/am62p-gles3-notpass.tsv`), **[U]** not
verified here. dEQP's source was not available (the deps cache holds only
its data directory), so what dEQP does is taken from the case messages [B]
and from `docs/notes/es3-float-targets.md` section 2.

**Summary.**

1. 334 AM62P cases are NotSupported only because the extension is not
   listed: 328 `NS-FLOAT-RT` and 6 `NS-PBO-FLOAT` (section 1).
2. The GL core is already complete for the extension (plan #360, done for the
   V3D). On the PowerVR it is switched by one constant outside `src/gl`:
   `FLOAT_RT_FORMATS`, `src/backend.rs:603` (section 2).
3. Of the seven formats the PowerVR back end draws four today (R16F, RG16F,
   RGBA16F, R32F). RG32F, RGBA32F and R11F_G11F_B10F have no path in
   `src/pvr/backend.rs`; R32F draws, but with a PBE source format that
   differs from Mesa's (section 3).
4. The design is four back-end steps, a build option and five host tests
   (sections 4 and 5). **No `src/gl` change is required**; one optional
   `src/gl/draw.rs` change is named in section 4.6.
5. Up to 322 of the 334 cases can become Pass; 12 `fbo.msaa` cases depend
   on the multisample arm, 4 of them stay NotSupported whatever is done
   (section 6).

## 1. The cases

Counted with `python3 -I tools/cts/am62p-notpass-causes.py --list
docs/es3/am62p-gles3-notpass.tsv` at `7183f6713` (the TSV's rows are builds
`b25997e4` and `ad2b5ed`, as its header says) [B]:

| cause | cases | message |
|---|---|---|
| `NS-FLOAT-RT` | **328** | "Format not supported" (213: `fbo.*`), "Unsupported attachment format" (115: `fragment_out.*`) |
| `NS-PBO-FLOAT` | **6** | "Renderbuffer format not supported" (`es3fPixelBufferObjectTests.cpp:200`) |
| total | **334** | |

`NS-FLOAT-RT` (328) by group and format. A `fbo.blit.conversion` name
carries two formats and is counted once, under "other" when it names two
different float formats:

| group | cases | r32f | rg32f | rgba32f | r11f_g11f_b10f | other |
|---|---|---|---|---|---|---|
| `fbo.blit.conversion` | 112 | 19 | 19 | 19 | 19 | 36 pairs of two float formats (12 with r11f, 24 among 16F/32F) |
| `fbo.blit.default_framebuffer` | 22 | 5 | 5 | 5 | 7 | |
| `fbo.color.blend` | 1 | | | | 1 (`r11f_g11f_b10f_src_over`) | |
| `fbo.color.clear` | 4 | 1 | 1 | 1 | 1 | |
| `fbo.color.repeated_clear` | 12 | 3 | 3 | 3 | 3 | |
| `fbo.color.{tex2d,tex2darray,tex3d,texcube}` | 16 | 4 | 4 | 4 | 4 | |
| `fbo.invalidate.format` | 4 | 1 | 1 | 1 | 1 | |
| `fbo.msaa.{2,4,8}_samples` | 12 | 3 | 3 | 3 | 3 | |
| `fbo.render.recreate_color` | 8 | 2 | 2 | 2 | 2 | |
| `fbo.render.resize` | 8 | 2 | 2 | 2 | 2 | |
| `fbo.render.shared_colorbuffer` | 6 | | | | 6 | |
| `fbo.render.shared_colorbuffer_clear` | 8 | 2 | 2 | 2 | 2 | |
| `fragment_out.basic.float` | 48 | 12 | 12 | 12 | 12 | |
| `fragment_out.array.float` | 48 | 12 | 12 | 12 | 12 | |
| `fragment_out.random` | 19 | | | | | seeds 5 7 26 28 32 37 39 40 46 48 51 59 63 73 74 76 80 81 95 (formats not in the name) |
| total | **328** | | | | | |

`NS-PBO-FLOAT` (6): `pbo.renderbuffer.{rg32f,rgba32f,r11f_g11f_b10f}_{clears,triangles}`.
The group's `rg16f` and `rgba16f` cases already pass on the board (not in
the TSV), so the float read-back into a pixel buffer works for the 16F
surfaces [B].

No 16F-only name is in the 334: the build lists
`GL_EXT_color_buffer_half_float` (`src/gl/state.rs:112`, `:283`), so the 16F cases
run. Their not-pass rows in these groups (7 Fail in `fbo.color.tex3d` /
`texcube`, 4 Fail in `fbo.render.shared_colorbuffer*` with an RG16F
texture, 24 Fail in `fragment_out.array.float`, 4 NotSupported in
`fbo.msaa`) belong to other causes (plan items `fbo-tex3d-slices`
and `fbo-cube-faces`, the fbo fix designs, `FO-ARRAY-FLOAT`, `NS-MSAA8`,
`NS-MSAA-RGBA16F`) and do not move with the claim [B].

## 2. Where the extension string is decided (the claim point)

All [C], at `7183f6713`:

| what | where |
|---|---|
| **The claim**: `COLOR_BUFFER_FLOAT_EXTENSION = cfg!(feature = "color-buffer-float") && !crate::REPORT_ES2 && crate::backend::color_buffer_float_capable()` | **`src/gl/state.rs:192-193`** |
| the name in the list `glGetStringi` walks, left out when unclaimed | `src/gl/state.rs:133`, `:230-244` |
| the name in the `glGetString(GL_EXTENSIONS)` string | `src/gl/state.rs:290-291` |
| `color_buffer_float_capable()`: all three bits of `FLOAT_RT_FORMATS` | `src/backend.rs:619-622` |
| **`FLOAT_RT_FORMATS`**: all three bits under `gpu-v3d` + `color-buffer-float`, 0 for every other GPU | **`src/backend.rs:603-612`** |
| `rt_format_drawable()` for the three extension surfaces reads that mask | `src/backend.rs:660-668` |
| R32F colour-renderable only when the name is listed | `src/gl/framebuffer.rs:716-722` (`r32f_color_renderable`), used at `:700` |
| RG32F, RGBA32F, R11F_G11F_B10F colour-renderable: listed and drawable | `src/gl/framebuffer.rs:749-752` (`ext_float_color_renderable`), used at `:703`, `:871` |
| a texture of those names as an attachment | `src/gl/framebuffer.rs:764-772` (`ext_float_texture`) |
| 32F draw buffer with `GL_BLEND` on: `GL_INVALID_OPERATION` | `src/gl/draw.rs:5419-5427` |
| read-back as RGBA/FLOAT and the implementation pair | `src/gl/framebuffer.rs:2070` (`implementation_color_read`), `:3378`, `:3634` (`read_float_row`) |
| the Cargo feature and its CMake option | `Cargo.toml:160-171`, `CMakeLists.txt:113`, `capi/Cargo.toml:85`, `capi/yakogl_capi.cmake:214-217` |

So the PowerVR claims the extension when (a) `FLOAT_RT_FORMATS` has the
three bits in a `gpu-powervr` build with the `color-buffer-float` feature
and (b) the image is built with that feature. (a) is one `cfg` in
`src/backend.rs`, not in `src/gl`. Nothing else in the GL core is keyed on
the GPU: the completeness rule, both storage calls, the size and type
queries, `glReadPixels` and the 32F blend rule follow the extension list,
and `tests/es3_color_buffer_float.rs` already runs them on the PowerVR
build through the host knob (`HOST_R32F_RT`, `HOST_FLOAT_RT_FORMATS`).

What the claim hands the PowerVR back end, which it does not get today [C]:

- `GLES_SURF_RG32F` (27, 8 bytes a pixel), `GLES_SURF_RGBA32F` (28, 16
  bytes) and `GLES_SURF_R11F_G11F_B10F` (29, one packed word) as a draw's
  `target_format` / `targets[i].format` (`src/backend.rs:459-461`).
- A renderbuffer of each name in its own surface
  (`src/gl/framebuffer.rs:871`). A texture: GL_RGBA32F and GL_RG32F in the
  16-byte class `GLES_TEXFMT_RGBA32F`, drawn as `GLES_SURF_RGBA32F` (an
  RG32F texture with only red and green written); GL_R11F_G11F_B10F in
  `GLES_TEXFMT_R11G11B10F`, drawn as the packed surface
  (`src/gl/framebuffer.rs:767-768`). The PowerVR already stores and samples
  both classes (`PVR_SAMPLED_TEXFMTS`, `src/backend.rs:215-231`;
  `rgba32f_own_class`, `src/gl/texture.rs:6618-6627`).
- R32F as a colour target again (`GLES_SURF_R32F`), which the GL core has
  kept incomplete since the half-float-only rule.

## 3. Per-format state at `7183f6713`

"Renders" is a draw and a clear into the surface by `src/pvr/backend.rs`.
"Blends" is `GL_BLEND` on. On this GPU the blend is the fragment shader's
tail (`src/shaderc/online/powervr/blend.rs`), not PBE state: it reads the
pixel's output registers, so it needs a shader class, not a PBE feature.
"Reads back" is `glReadPixels` (RGBA/FLOAT and RGBA/UNSIGNED_BYTE), which the
GL core does on the CPU from the surface's memory for every float surface
(`read_float_row`, `src/gl/framebuffer.rs:3634`).

| GL format | surface the GL core hands over | renders | blends | reads back | missing for the claim |
|---|---|---|---|---|---|
| R16F | `GLES_SURF_R16F` | **yes**: PBE `F16`, F16 source, class `SHC_RT_F16` (`src/pvr/backend.rs:1203`, `:1215-1219`; `src/backend.rs:707`) | **yes** (`blend.rs:503-509`) | **yes** | nothing |
| RG16F | `GLES_SURF_RGBA16F` (no surface of its own; blue and alpha are constants of the PBE swizzle, `pbe_four_lanes` `src/pvr/backend.rs:971`) | **yes** | **yes** | **yes**; `pbo.renderbuffer.rg16f_*` pass on the board [B] | nothing |
| RGBA16F | `GLES_SURF_RGBA16F` | **yes**: PBE `F16F16F16F16`, F16 source, two output dwords (`src/pvr/backend.rs:1202`, `:1127`); beside RGBA8 since `2a632a89c` | **yes** (`blend.rs:497-502`) | **yes**; `pbo.renderbuffer.rgba16f_*` pass [B] | nothing |
| R32F | `GLES_SURF_R32F` | **yes, but not as Mesa**: PBE `F32` with `F16_PER_CHANNEL` source (`src/pvr/backend.rs:1204`, `:1215-1217`); Mesa gives a 32-bit component `8_PER_CHANNEL` (`pvr_arch_job_common.c:51-53` [M]). The program writes the raw float (`assemble.rs:1979`, `:2035`). No board record of an R32F colour draw read back at full precision was found [U] | not allowed: the GL core answers `GL_INVALID_OPERATION` (no `GL_EXT_float_blend`). A colour mask still takes the blend tail, which reads the raw float (`blend.rs:510-515`) | **yes** (GL core) | source format as Mesa's; a board check (section 4.1) |
| RG32F | `GLES_SURF_RG32F` (renderbuffer); `GLES_SURF_RGBA32F` with red and green written (texture) | **no**: no PBE row (`pbe_emit_words` falls to `U8U8U8U8`, `:1206`), `surf_out_dwords` says 1 (`:1128`), no clear, no frame load, no shader class | not allowed, as R32F | **yes** in the GL core (host-tested through the knob); nothing to read until it renders | section 4.2 |
| RGBA32F | `GLES_SURF_RGBA32F` | **no**, as RG32F. Sampling the class works (`TEXF_RGBA32F`, `src/pvr/backend.rs:1418`) | not allowed, as R32F | as RG32F | section 4.2 |
| R11F_G11F_B10F | `GLES_SURF_R11F_G11F_B10F` | **no**, as RG32F. Sampling the class works (`TEXF_R11G11B10F`, `:1406`) | **no** path; dEQP has one case (`fbo.color.blend.r11f_g11f_b10f_src_over`) | **yes** in the GL core (`src/gl/framebuffer.rs:3676` decodes the word) | section 4.3 |

The hardware renders all seven: Mesa's `pvr_pbe_format_table` has a row for
each, with the bind flag `R` (`pvr_arch_formats.c`; rows listed in
`docs/es3/pvr-formats.md` section 2.2 and its extension table) [M]. The gap
is this tree's back end.

## 4. Fix design

The order is the order to land them. Each step is a change in `src/pvr/**`
or beside it (`src/backend.rs`, `src/target_key.rs`,
`src/shaderc/online/**`), never `src/gl/**`. Mesa's values are the
reference for every PBE word [M].

### 4.1 R32F: the PBE source format

`pbe_emit_words` (`src/pvr/backend.rs:1188`): a surface with a 32-bit
float component takes `ROGUE_PBESTATE_SOURCE_FORMAT_8_PER_CHANNEL`, as an
integer one does, with `norm` 0 and the pack mode it has (`F32`). This is
Mesa's rule (`pvr_vk_format_has_32bit_component`,
`pvr_arch_job_common.c:51-53`) and the program already writes the raw
float. It moves the pins that say "F16 source" for R32F
(`src/pvr/backend_tests.rs`, `src/pvr/backend_csbgen_tests.rs:241`).

Because R32F draws on the board today with the other value (shadow-map
targets), this step needs one board comparison before it is trusted: an
R32F target cleared and drawn with values a half cannot hold (1e-6, 65537.0,
a quiet NaN's bits are not needed), read back with RGBA/FLOAT, old word
against new [U]. If the old word turns out to be the one that stores 32
bits, keep it and write down why Mesa differs.

### 4.2 RG32F and RGBA32F: raw dwords, as the 32-bit integer targets

A 32F target is never blended and never converted, so its pixel is exactly
an RG32UI / RGBA32UI pixel whose dwords are the floats' bits. Mesa treats
it so: "no packing required" for a 32-bit channel (`pco_nir_pvfio.c`
`pack_to_format`, the max-channel-size 32 case) and the same source format
[M]. Everything the integer targets have is reused:

| piece | today for RG32UI / RGBA32UI | for RG32F / RGBA32F |
|---|---|---|
| PBE pack mode (`pbe_emit_words`) | `U32U32` / `U32U32U32U32` (`pbe_int_packmode`, `:1094`) | `ROGUE_PBESTATE_PACKMODE_F32F32` (42) / `_F32F32F32F32` (13) (`src/pvr/csbgen.rs:519`, `:490`); source `8_PER_CHANNEL`, `norm` 0; Mesa rows `pvr_arch_formats.c:251`, `:257` |
| PBE swizzle (`pbe_swizzle`, `:924`) | identity, no constants | identity, no constants; an RG32F texture in the RGBA32F surface is written under a write mask of blue and alpha, as an R or RG integer texture is (see 4.6) |
| output dwords (`surf_out_dwords`, `:1124`) | 2 / 4 | 2 / 4 |
| clear (`clear_uniform`, `:4571`; `clears_by_quad`, `:4796`) | by quad, the four raw values, the 2/3/4-dword clear programs | by quad, the floats' bits unclamped (`f32::to_bits`), the same programs |
| frame load (`fbload_row`, `:2476`) | `FBLOAD_U32X2` / `FBLOAD_U32X4`, the target bound as a raw unsigned texel | the same two programs, the target bound as `U32U32` / `U32U32U32U32` texels: a raw copy needs no float decode |
| partial-render store and reload (`src/pvr/spm.rs`) | what the 2- and 4-dword integer targets do today | the same, by dword count. `SpmLoad` has no four-dword shader (`spm.rs:45-54`): check what RGBA32UI does on a partial render and take the same refusal or path |
| fragment program | the integer key `shc_blend_key_int_rt` (`src/shaderc/mod.rs:198`), `pack_int_output` (`chain.rs:1441`) | a raw-float variant, below |

The fragment program. The GL core keys a draw by
`shc_blend_key_target(gles_surf_rt_class(fmt), off)`
(`src/gl/draw.rs:1541`), and `gles_surf_rt_class` (`src/backend.rs:704`)
answers `SHC_RT_RGBA8` for the three extension surfaces. The key's class
field is two bits and full (`src/shaderc/mod.rs:107-110`, sRGB already
borrows a tag, `:119`), so there is no key for "two raw floats".

Chosen: the back end asks for the variant itself, as the V3D does for its
32F targets (`src/v3d/backend.rs` `F32RtProgram`, `f32_rt_program`;
`shaderc::online::backend::v3d_f32_rt_variant`,
`src/shaderc/online/backend.rs:2041`), "the GL core does not know of it":

- `src/shaderc/online/powervr/chain.rs`: `TargetPack` (`:1617`) gains
  `Raw32 { channels }` (2 or 4): the float output's first `channels`
  components moved to the pixel's output registers with no pack and no
  clamp, a channel the shader does not write taking 0, 0, 0, 1.0 (ES 3.0
  4.2.1); `dwords()` is `channels`. A colour mask is the integer path's
  (`(old & keep) | new` per dword, reading the pixel).
- `src/shaderc/online/backend.rs`: `pvr_f32_rt_variant(prog, channels,
  masked, out, log)`, built from the program's record and source like
  `v3d_f32_rt_variant`, cached like any program record.
- `src/pvr/backend.rs` `pvr_backend_draw`: when the one colour target is
  `GLES_SURF_RG32F` or `GLES_SURF_RGBA32F`, look up or build the variant for
  the draw's fragment program (a small table as the V3D's eight slots) and
  draw with it; the mask comes from the key the GL core made (class RGBA8,
  bits 26-29). A draw that cannot get one (no online compiler, an offline
  table shader) is refused by name.
- Refused by name in this step: a 32F extension surface beside another
  attachment (`gles_surf_target_key`, `src/target_key.rs:64-71`, gives no
  key past `GLES_SURF_RGB10_A2`, so the GL core makes no mixed key and the
  draw arrives with the first target's key). RGBA32F fills the pixel's four
  output registers alone anyway.

`src/backend.rs:603`: `FLOAT_RT_FORMATS` gets the RG32F and RGBA32F bits
under `gpu-powervr` + `color-buffer-float` only when 4.3 is in too: the
claim needs all three bits (`color_buffer_float_capable`).

### 4.3 R11F_G11F_B10F: four halves and the PBE's packed store

Mesa writes an R11G11B10_FLOAT attachment as R16G16B16_FLOAT
(`to_pbe_format`, `pco_nir_pvfio.c:106-107`): halves in two dwords, F16
source, pack mode `F10F11F11`, accumulation F16 (`pvr_arch_formats.c:258`)
[M]. That is this tree's RGBA16F pixel with another pack mode, the way
RGB10_A2 is handled as halves today (`unorm_halves`,
`src/pvr/backend.rs:1139`), but unclamped:

- `pbe_emit_words`: `ROGUE_PBESTATE_PACKMODE_F10F11F11` (29,
  `src/pvr/csbgen.rs:506`), `F16_PER_CHANNEL`, `norm` 0.
- `surf_out_dwords` 2; `pixel_class` (`:1169`) `SHC_RT_F16X4`, so the
  clear (`pack_clear_float`, `:4609`, halves, not clamped below 0 by us:
  the PBE's unsigned 11/10-bit floats clamp [U]), the two-dword background
  program (`:11041`) and the frame load (`FBLOAD_F16X4`, the target bound
  as `TEXF_R11G11B10F`, whose swizzle reads alpha as 1) are RGBA16F's.
- The shader class: `gles_surf_rt_class` (`src/backend.rs:704`) answers
  `SHC_RT_F16X4` for `GLES_SURF_R11F_G11F_B10F` in a `gpu-powervr` build,
  and `gles_surf_target_key` (`src/target_key.rs:64`) gives it that
  class's key. Then the GL core's existing key carries blend and mask, the
  F16X4 blend tail blends it (dEQP's one blend case), and the mixed key
  takes it beside other targets as an RGBA16F. No variant machinery.
- Alpha: the format has none. The destination alpha a blend reads must be
  1: the program's fourth half is written 1.0 (the GL core's
  `fb_target_channel_mask_n` already marks the format's channels; the
  back end's `alpha_one` / `target_absent` is the existing mechanism for
  RGB16F in the RGBA16F surface).
- `FLOAT_RT_FORMATS` bit 2.

### 4.4 The build option

- `Cargo.toml`'s feature text (`:160-171`) and `src/backend.rs`'s comments
  say "the V3D alone": reword when the PowerVR bits land.
- A Zephyr image cannot ask for the feature today: `zephyr/Kconfig` and
  `zephyr/CMakeLists.txt` have `YAKOGL_MSAA_FBO` (`zephyr/CMakeLists.txt:179-185`)
  and nothing for `color-buffer-float` [C]. Add `CONFIG_YAKOGL_COLOR_BUFFER_FLOAT`
  (default n) the same way, and pass it through
  `tools/cts/am62p-deqp-images.sh` as an arm, as the msaa arm is (plan item
  `msaa-arm-fix`). Until the board run of section 6 is green the option
  stays off by default, as on the V3D.

### 4.5 Board checks before the default is turned on

Three things the host cannot show [U]:

1. 4.1's source format for R32F.
2. An RG32F *texture* drawn as the RGBA32F surface: blue and alpha of the
   store must stay the 0 and 1.0 the upload put there. On the PowerVR a
   masked integer write reads the pixel back; confirm the frame load brings
   those two dwords in before the first masked draw of a frame.
3. R11F_G11F_B10F: what the PBE stores for a negative half, an infinity and
   a value above the format's maximum (ES 3.0 2.1.3 and 2.1.4 let an
   implementation clamp; dEQP's clear and gradient values are in range).

### 4.6 `src/gl` changes

**None is required** by the design above.

One optional change would replace the back-end variant of 4.2, named here
so the choice is explicit; it is **not** part of the design:

- `src/gl/draw.rs`, `current_blend_key` (starts `:1484`), after the integer
  branch that ends at `:1515`: for `GLES_SURF_RG32F` / `GLES_SURF_RGBA32F`
  in a `gpu-powervr` build return a raw-float key (a new
  `shc_blend_key_raw32f(channels)` in `src/shaderc/mod.rs`, in the integer
  key's shape with a free width/sign combination) with the mask of the
  channels the attachment has (`framebuffer::fb_target_channel_mask_n(c,
  n)`), exactly as the integer branch builds its key at `:1508-1514`. The GL
  core would then own the variant and its cache, and
  `src/gl/target_keys.rs:45` could mix the surface with others. It costs a
  `src/gl` change that plan #397 holds, and a second key shape that the
  GC7000UL and V3D builds must ignore; the back-end variant costs neither.

Comments in `src/gl` that go stale with the claim, to fix whenever that
tree is next free (no behaviour): `src/gl/state.rs:186-191` ("false on
every GPU today"), `src/gl/framebuffer.rs:713` ("none lists it yet").

## 5. Host tests to add

All with `--no-default-features`; "cbf" is `host-test,gpu-powervr,shaderc-online,color-buffer-float`.

| test | feature set | pins |
|---|---|---|
| `src/pvr/backend.rs` unit `float32_pbe_words_are_mesas` | `host-test,gpu-powervr` | per surface R32F, RG32F, RGBA32F, R11F_G11F_B10F: STATE_WORD1 pack mode (54, 42, 13, 29), `norm` 0, source format (8P, 8P, 8P, F16), identity swizzle; `surf_out_dwords` 1, 2, 4, 2. The model is `integer_pbe_words_are_mesas` (`src/pvr/backend.rs:11936`) |
| `src/pvr/backend_tests.rs` `a_32f_frame_clears_raw_floats` and `an_r11f_frame_clears_halves` | `host-test,gpu-powervr` | a frame into each surface: the clear program by dword count, the uniform words (`to_bits` of 1e-6, -3.5, 65537.0, 1.0; halves for R11F), the background program, the end-of-tile emit words. Model: `an_srgb_frame_clears_linear_halves_and_the_pbe_encodes_them` (`:6935`) |
| `tests/es3_cbf_pvr_gl.rs` (new) | cbf | through the GL API on the recording PowerVR rig: the extension is listed; a renderbuffer and a texture of each of the seven formats is complete; a draw into RG32F and RGBA32F reaches the back end with a raw-float program of 2 and 4 output dwords (the variant, built once per program and reused); a colour mask gives the masked variant; `GL_BLEND` on with a 32F buffer is `GL_INVALID_OPERATION` and reaches no back end; R11F_G11F_B10F with `SRC_ALPHA, ONE_MINUS_SRC_ALPHA` takes the F16X4 blend key; a 32F surface beside a second attachment is refused by name, not drawn wrongly |
| `tests/usc_exec`-based `tests/pvr_raw32f_exec.rs` (new) | `host-test,gpu-powervr,shaderc-online` | the raw variant executed: outputs `vec4(1e-6, -3.5, 65537.0, 1.0)` land bit-exact in output registers 0..3 (RGBA32F) and 0..1 (RG32F); with green masked, register 1 keeps the old pixel's dword |
| `tests/es3_color_buffer_float.rs` (existing, no edit needed) | cbf; already a gate row (`tools/check.sh:2352-2353`) | `claimed_path` (`:771`) follows `backend::color_buffer_float_capable()`: once the PowerVR bits are in, the same row checks that both names are listed and the seven formats are complete without the host knob. The other tests' "not claimed" assertions are `cfg(not(feature = "color-buffer-float"))`; any that assume "the feature on the PowerVR claims nothing" move in the same change |

Pins that move, to regenerate or edit in the same commit: the R32F
"F16 source" assertions (4.1), `surf_out_dwords_holds_the_pinned_target_key_counts`
(`src/pvr/backend_tests.rs:6882`, three new rows if the surfaces get target
keys), `tests/target_key_dwords_pin.rs`, and `tests/es3_caps.rs`'s printed
masks if `FLOAT_RT_FORMATS` is in them.

Host dEQP (HOST-ONLY: API and completeness verdicts count, pictures read
black) is the cheap check of the claim before the board:
`tools/cts/host-deqp-run.sh` with `GPU=powervr MODULE=gles3
EXTRA_FEATURES=color-buffer-float` on `fbo.color.*`, `fbo.completeness.*`,
`fragment_out.*` and `pbo.renderbuffer.*`. Expected: the 33 `fbo.color`
NotSupported and the 4 float `pbo.renderbuffer` NotSupported of
`docs/notes/es3-float-targets.md` section 8 become run cases, none
"incomplete framebuffer", none `GL_INVALID_OPERATION` from a refused draw.

## 6. Expected effect on the dEQP cases

On an AM62P image built with the feature, after sections 4.1 to 4.4. No
case has been run for this note; "expected" is from the code read, not a
measurement.

| cases | group | expected | depends on |
|---|---|---|---|
| 6 | `pbo.renderbuffer.{rg32f,rgba32f,r11f_g11f_b10f}_*` | Pass | 4.2, 4.3; the 16F twins pass today |
| 96 | `fragment_out.{basic,array}.float.*` 32F and r11f | Pass for `basic` (48). `array` (48) writes several outputs: R32F and R11F as today's per-target float classes; RG32F / RGBA32F arrays are several 32F targets in one draw, refused by name in 4.2, so up to 24 Fail until a raw mixed key exists | 4.2's single-target limit; also the open `FO-ARRAY-FLOAT` cause of the 16F rows |
| 19 | `fragment_out.random.*` | unknown: the seeds' formats are not in the names. Any seed with a 32F surface beside another target is refused (Fail) | as above |
| 66 | `fbo.color.{clear,repeated_clear,tex2d,tex2darray,tex3d,texcube}`, `fbo.invalidate.format`, `fbo.render.{recreate_color,resize,shared_colorbuffer,shared_colorbuffer_clear}` | Pass, except `tex3d` / `texcube` (8), which fail today for the 16F formats too and follow `fbo-tex3d-slices` and `fbo-cube-faces` | 4.2, 4.3 |
| 1 | `fbo.color.blend.r11f_g11f_b10f_src_over` | Pass: the F16X4 blend tail with the destination alpha read as 1 (the 16F `*_src_over` cases pass on the board today [B]) | 4.3 |
| 134 | `fbo.blit.{conversion,default_framebuffer}` | Pass where the GL core's colour blit takes the pair. Not read for this note: which path a float-to-float and a float-to-RGBA8 blit takes on the PowerVR [U] | GL-core blit; back-end frame load of 4.2 and 4.3 |
| 4 | `fbo.msaa.8_samples.*` | **stay NotSupported** (`GL_MAX_SAMPLES` is 4 at most): they move to cause `NS-MSAA8` | |
| 8 | `fbo.msaa.{2,4}_samples.*` | NotSupported on today's images (no multisample arm reaches them, plan item `msaa-arm-fix`); with the arm they are float 4x renderbuffers, which `docs/notes/es3-msaa-renderbuffers.md` (d) keeps unsupported for RGBA16F: Fail or NotSupported, not Pass | the msaa arm; a float 4x store is a separate design |

Totals: 334 leave the two causes. At best 322 Pass (334 less the 12
`fbo.msaa`); known exposure to Fail until follow-up work: up to 24
`fragment_out.array`, up to 19 `fragment_out.random`, 8 `fbo.color`
`tex3d` / `texcube` (of the 66), 8 `fbo.msaa`, and whatever the blit read finds.
`tools/cts/am62p-notpass-causes.py`'s `NS-FLOAT-RT` and `NS-PBO-FLOAT`
rules then match nothing on such an image; the cases that fail need rules
of their own.

A claim that is made before 4.2 and 4.3 work would turn all 334 into Fail,
which is why `color_buffer_float_capable` gates the string on all three
bits and the feature stays off by default.

## 7. Not decided here

- Whether stage 4's "0 Fail" wants the claim at all: ES 3.0 requires none of
  these formats to be colour-renderable, so the 334 NotSupported are a
  conformant answer (`docs/notes/es3-float-targets.md` section 7 kept the
  PowerVR arm a draft for that reason).
- A raw mixed key (RG32F / RGBA32F beside other targets): the follow-up
  that the `fragment_out.array` and `random` exposure of section 6 waits
  for. It belongs with `docs/notes/pvr-int-mixed-targets.md`.
- Float multisample renderbuffers.
