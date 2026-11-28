<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# ETC2/EAC on the PowerVR: the 320 AM62P NS-ETC cases, 280 pass, 40 sRGB8_ALPHA8 fail

Design note, plan #400 item design-etc2 (roadmap stage 4). It covers the 320
dEQP-GLES3 cases that `tools/cts/am62p-notpass-causes.py` sorted into cause
`NS-ETC` (NotSupported) on the AM62P's PowerVR BXS-4-64 at build `ad2b5ed`. It
says where they were refused, what the TPU can do, the design the code
follows, and what is left. Code addresses are of main `df6240d0`
(2026-11-28). The board numbers are those of `docs/es3/am62p-gles3-notpass.tsv`.
Its rows 39-45 were run at `b25997e4` on 2026-11-28 (commit `0ddd88e3`). The
ETC/EAC sampling code (`src/gl/texture.rs` compressed and decode paths,
`src/backend.rs` `PVR_SAMPLED_TEXFMTS`, `src/pvr/backend.rs` `tex_etc` and
the compressed arm of `texture_descriptor`) has not changed between
`b25997e4` and `df6240d0`.

**Short answer.**

- The refusal is gone. At `ad2b5ed` the PowerVR's
  `GL_COMPRESSED_TEXTURE_FORMATS` named only ETC1, `RGB8_ETC2` and
  `RGBA8_ETC2_EAC`. Main lists all eleven names on an ES 3.0 PowerVR build:
  - four of them as native TPU blocks: the linear pair, the sRGB pair, and
    ETC1 as `RGB8_ETC2`;
  - six of them decoded on the CPU at upload (`4e539da8`,
    `docs/notes/etc2-eac.md`).
- On the board at `b25997e4`, **280 of the 320 pass**. The other **40
  fail: every `etc2_eac_srgb8_alpha8` case** (36 `texture.wrap`, 4
  `texture.format.compressed`).
- `SRGB8_ETC2` (the same TPU gamma on `ETC2_RGB`) passes all 40 of its
  cases, and so does `RGBA8_ETC2_EAC` (the same `ETC2A_RGBA` without gamma).
  So the fault is the one combination `ETC2A_RGBA` + IMAGE_WORD0 `gamma`.
  yakogl packs that descriptor exactly as Mesa 26.2.1 does (section 3).
- No code change is needed for the other 280. Section 6 gives the fix for
  the 40: one board run splits the hypotheses, and a fallback decodes this
  one name to SRGB8_ALPHA8 on the PowerVR (a named `src/gl` change).
  Native EAC/punch-through on the TPU is an alternative for memory only
  (section 5).

## 1. The cases

The `NS-ETC` rule (`tools/cts/am62p-notpass-causes.py:154`) matches
`texture.wrap.{etc2,eac}*` and `texture.format.compressed.*`. At `ad2b5ed`
that was 320 NotSupported lines: 8 formats x 40 cases (36 `texture.wrap`
cases plus 4 `texture.format.compressed` cases).

| format (dEQP name) | at `ad2b5ed` | at `b25997e4` |
|---|---|---|
| `etc2_srgb8` | NotSupported 40 | Pass 40 |
| `etc2_eac_srgb8_alpha8` | NotSupported 40 | **Fail 40** |
| `etc2_rgb8_punchthrough_alpha1` | NotSupported 40 | Pass 40 |
| `etc2_srgb8_punchthrough_alpha1` | NotSupported 40 | Pass 40 |
| `eac_r11`, `eac_signed_r11` | NotSupported 2 x 40 | Pass 2 x 40 |
| `eac_rg11`, `eac_signed_rg11` | NotSupported 2 x 40 | Pass 2 x 40 |
| `etc1`, `etc2_rgb8`, `etc2_eac_rgba8` | Pass 3 x 40 | Pass 3 x 40 |

Each `texture.wrap` format has 36 cases: {clamp, repeat, mirror}² x
{nearest, linear} x {pot, npot}. The four `texture.format.compressed` cases
are {2d, cube} x {pot, npot}. The cases are in tree rows 39 (`texture.format.*`)
and 41 (`texture.wrap.*`) of `tools/cts/am62p-gles3-tree.txt` (46 images,
counted from 0).

At `ad2b5ed` the refusals were dEQP checking the context's list before it
made any GL call (`ContextInfo::isCompressedTextureFormatSupported`,
`docs/notes/etc2-eac.md` 7). There were 304 lines of `Compressed texture
format not supported at gluTexture.cpp:142` (`glu::Texture2D`) and 16 of
`...: '' at gluTexture.cpp:345` (`glu::TextureCube`). At `b25997e4` the TSV
has no `Compressed texture format not supported` line at all. The 40 Fails
are `Image verification failed` (wrap) and `Image comparison failed`
(format.compressed). They fail in every wrap mode and filter, at POT and
NPOT, 2D and cube, `clamp_clamp_nearest_pot` included. The fault is
systematic, not a wrap, filter or layout effect.

ASTC (`NS-ASTC`, 1,008 `texture.wrap.astc_*` lines) is not part of this
note: ES 3.0 does not require it.

## 2. The refusal (at `ad2b5ed`) and the code at main

### 2.1 At `ad2b5ed`

`ad2b5ed` is older than the squashed history (`381b0f09`, 0.1.0) and is not
in this clone, so the line cannot be cited at that commit. The refusal is
inferred from its effect. The three names that ran are exactly the three
that `stored_compressed_format` stores on every build. The decoder landed on
2026-11-12 (`4e539da8`) and the ten ES 3.0 names on 2026-11-13 (`455c3bb5`).
At 0.1.0 the PowerVR mask already had the sRGB ETC2 classes
(`git show 381b0f09:src/backend.rs`, line 190 onward).

### 2.2 At main `df6240d0`

The GL core builds the list and the upload refusal from the same test:

- `src/gl/texture.rs:3637` `stored_compressed_formats` builds
  `GL_COMPRESSED_TEXTURE_FORMATS` and `GL_NUM_COMPRESSED_TEXTURE_FORMATS`
  (`src/gl/state.rs:1442`). It lists every name in `COMPRESSED_FORMATS`
  (`texture.rs:3602`, 11 names) that passes one of two checks.
- `src/gl/texture.rs:3626` `stored_compressed_format` checks the block
  classes. It refuses the sRGB pair when `crate::REPORT_ES2` is set or when
  `backend::sampled_texfmts()` (`src/backend.rs:335`) lacks the class bit.
- `src/gl/texture.rs:3855` `stored_decoded_format` checks the six decoded
  names. It applies the same test to the class each one decodes into
  (`decoded_format`, `texture.rs:3834`: R16F, RGBA16F, RGBA8, SRGB8_ALPHA8).
- `src/gl/texture.rs:4149` is the only place that refuses an upload of a
  name outside the list (`GL_INVALID_ENUM`). `glCompressedTexImage2D` tries
  the decode branch first (`texture.rs:4450`), and so does
  `glCompressedTexImage3D` for 2D arrays (`texture.rs:6213`).

On the PowerVR, `sampled_texfmts()` is `PVR_SAMPLED_TEXFMTS`
(`src/backend.rs:215`). That mask holds:

- `GLES_TEXFMT_SRGB8_A8`, `GLES_TEXFMT_ETC2_SRGB_RGB` and
  `GLES_TEXFMT_ETC2_SRGB_RGBA`;
- through `BASE_SAMPLED_TEXFMTS` (`:191`), also `RGBA8`, `RGBA16F` and
  `R16F`.

The AM62P GLES3 images build with `CONFIG_YAKOGL_REPORT_ES2=n`
(`tools/cts/am62p-deqp-images.sh:153`). So all eleven names are listed and
accepted. The unit test `compressed_format_list_has_the_advertised_length`
(`src/gl/state.rs:3578`) pins this list for `gpu-powervr`.

The PowerVR back end has no refusal of its own. `texture_descriptor`
(`src/pvr/backend.rs:6840`) maps the four block classes in the last `else`
arm of its format choice (`:6985-6994`). The six decoded formats arrive as
ordinary R16F/RGBA16F/RGBA8/SRGB8_A8 binds.

That last arm sends **every** class no earlier arm claimed to
`TEXF_ETC2_PT`. This is a hazard for any later change: a new compressed
class that is not given its own arm there would be sampled as punch-through
ETC2, with no error.

## 3. What the BXS texture state can do

The TPU has native formats for all ten ES 3.0 names:

- `third_party/mesa-26.2.1/src/imagination/csbgen/rogue/texstate.xml:224-230`
  lists the `FORMAT_COMPRESSED` values:

  | value | format |
  |---:|---|
  | 68 | `ETC2_RGB` |
  | 69 | `ETC2A_RGBA` |
  | 70 | `ETC2_PUNCHTHROUGHA` |
  | 71 | `EAC_R11_UNSIGNED` |
  | 72 | `EAC_R11_SIGNED` |
  | 73 | `EAC_RG11_UNSIGNED` |
  | 74 | `EAC_RG11_SIGNED` |

  They are generated into `src/pvr/csbgen.rs`. The field is IMAGE_WORD0
  `texformat_compressed` [27:33].
- Mesa 26.2.1 `src/imagination/vulkan/pvr_arch_formats.c:158-167` maps all
  ten VK ETC2/EAC formats onto these values, each sRGB variant on its linear
  value. `pvr_arch_tex_state.c:207-226` then sets `word0.gamma` for every
  sRGB format that does not have 2 components, compressed included. This
  file is not vendored in `third_party/`; it was read in the project's Mesa
  26.2.1 dependency tree (the `PCO_SHC` source). Mesa sets
  `textureCompressionETC2` for every Rogue core without a feature test.
- The TI DDK headers (`third_party/ti-img-rogue-ddk-25.2`) are the kernel
  side only. They have no texture-state format table, so they neither add
  to Mesa's answer nor contradict it.

yakogl uses two of these values, without and with gamma:

- `TEXF_ETC2_RGB`, `TEXF_ETC2_RGBA` (`src/pvr/backend.rs:1356-1358`);
- `TEXF_ETC2_SRGB_RGB`, `TEXF_ETC2_SRGB_RGBA`, the same words with gamma
  (`:1361-1362`). The unit test
  `a_compressed_srgb_texture_is_the_etc2_descriptor_with_the_tpu_gamma`
  pins this.

`TEXF_ETC2_SRGB_RGBA` is therefore the word Mesa writes for
`VK_FORMAT_ETC2_R8G8B8A8_SRGB_BLOCK`: format 69, gamma on, swizzle RGBA,
pack info 0x11f. `ETC2_PUNCHTHROUGHA` has a constant (`TEXF_ETC2_PT`,
`:1374`), but no GL name reaches class 3. The EAC values are unused.

## 4. The design main follows

| GL name | stored as | PowerVR descriptor | AM62P, `b25997e4` |
|---|---|---|---|
| `RGB8_ETC2`, `ETC1_RGB8_OES` | blocks, twiddled grid | `ETC2_RGB`, alpha `SRC_ONE` | Pass 80 |
| `RGBA8_ETC2_EAC` | blocks | `ETC2A_RGBA` | Pass 40 |
| `SRGB8_ETC2` | blocks | `ETC2_RGB` + `gamma` | Pass 40 |
| `SRGB8_ALPHA8_ETC2_EAC` | blocks | `ETC2A_RGBA` + `gamma` | **Fail 40** |
| `R11_EAC`, `SIGNED_R11_EAC` | decoded to R16F | `F16` | Pass 80 |
| `RG11_EAC`, `SIGNED_RG11_EAC` | decoded to RGBA16F (r, g, 0, 1) | `F16F16F16F16` | Pass 80 |
| `RGB8_PUNCHTHROUGH_ALPHA1_ETC2` | decoded to RGBA8 | `U8U8U8U8` | Pass 40 |
| `SRGB8_PUNCHTHROUGH_ALPHA1_ETC2` | decoded to SRGB8_ALPHA8 | `U8U8U8U8` + `gamma` | Pass 40 |

`docs/notes/etc2-eac.md` 1-3 gives the decoded values, the rounding
(`es3_formats::f32_to_half`) and the margin against dEQP's thresholds.

The board settled three risks this note named before the run:

- **F16 STRIDE images under REPEAT/MIRRORED_REPEAT at NPOT** (64
  `wrap.eac_*` cases): all pass.
- **The decoded NPOT cube** (6 `format.compressed.*_cube_npot` cases): all
  pass.
- **The sRGB ETC2 blocks on silicon** (80 cases): `SRGB8_ETC2` passes
  and `SRGB8_ALPHA8_ETC2_EAC` fails.

## 5. The alternative: native EAC and punch-through on the TPU

This would replace the CPU decode of the six with TPU formats 70-74. It
would remove the decode's memory cost: R11 takes 4x the bytes, RG11 and
punch-through 8x. `glCompressedTexSubImage*` would then write blocks. The
board shows no correctness reason for it: all 240 decoded cases pass.

### 5.1 What it would take

- `src/backend.rs`:
  - five new `GLES_TEXFMT_*` classes: R11, signed R11, RG11, signed RG11
    and sRGB punch-through, with block sizes;
  - their bits, plus class 3 `GLES_TEXFMT_ETC2_RGB_PT`, in
    `PVR_SAMPLED_TEXFMTS`.
- `src/pvr/backend.rs`:
  - `TEXF_EAC_R11*` and `TEXF_EAC_RG11*` via `tex_etc`, with swizzles
    (R, 0, 0, 1) and (R, G, 0, 1);
  - `TEXF_ETC2_SRGB_PT` = `TEXF_ETC2_PT` + `gamma`;
  - arms for them in `is_etc2` (`:1364`) and explicit arms in
    `texture_descriptor`'s compressed branch, replacing the fall-through
    to `TEXF_ETC2_PT`;
  - the pack info. Mesa's `setup_pck_info` gives a compressed format 0x1f,
    with the UNORM bit only when `util_format_is_unorm`, so the signed EAC
    formats would be 0x1f, not 0x11f. pco reads this word only for shadow
    compares and formatless stores, but a host test should still pin it.
- `src/gl/texture.rs`:
  1. Six arms in `compressed_format_info` (`:3588`), one for each decoded
     name, with its new class and its block size (8 or 16).
  2. In `stored_compressed_format` (`:3626`), the mask test applies to every
     new class, not only the sRGB pair. A back end without the bit then
     falls back to the decode.
  3. `glCompressedTexImage2D` (`:4450`), `glCompressedTexImage3D` (`:6213`)
     and `texture_write_decoded` (`:3919`) take `stored_decoded_format`
     only when `stored_compressed_format(internalformat)` is `None`.
- What has not been measured: the TPU's EAC decode precision against
  dEQP's nearest threshold, and how it clamps SNORM blocks.

Native support is a follow-up worth an issue for its memory saving. It is
not needed for stage 4.

## 6. The 40 `etc2_eac_srgb8_alpha8` Fails

### 6.1 What is known

- yakogl's descriptor is Mesa's (section 3).
- Gamma on `ETC2_RGB` passes (`etc2_srgb8`, 40/40).
- `ETC2A_RGBA` without gamma passes (`etc2_eac_rgba8`, 40/40).
- Gamma with a real alpha channel passes on a STRIDE `U8U8U8U8` image
  (`etc2_srgb8_punchthrough_alpha1`, 40/40, and the uncompressed
  `srgb8_alpha8` format cases).
- The GL core stores this name as blocks with alpha
  (`compressed_srgb_etc2_is_stored_as_blocks_in_the_srgb_class`,
  `texture.rs`, `no_alpha` false).
- dEQP draws these cases into the default RGBA8 framebuffer, so the sRGB
  render-target changes after `b25997e4` (`pbe_reg_words_gamma`) do not
  reach them.

### 6.2 Hypotheses

1. **The TPU applies the gamma decode to the EAC alpha of `ETC2A_RGBA`** (or
   decodes the alpha block differently with gamma on). Then RGB would be
   right, alpha would be darkened (about α^2.2), and every case would fail.
   If this is it, Mesa has the same fault on this core, and its Vulkan path
   would show it in `dEQP-VK.texture.compressed.etc2_r8g8b8a8_srgb*`.
2. **The gamma bit with format 69 selects a different decode on this
   core**: wrong RGB as well as alpha.
3. **A GL-core difference for class 25 outside the descriptor**, for
   example a path that treats `GLES_TEXFMT_ETC2_SRGB_RGBA` as having no
   alpha or as linear. No such path was found in `src/gl/draw.rs` or
   `texture.rs`. It is listed because only the board can rule it out.

### 6.3 The board step that splits them

Rerun the 40 cases (rows 39 and 41 filtered to `*etc2_eac_srgb8_alpha8*`,
`tools/cts/README.md` 2e) and **keep the record with dEQP's result and
reference images**. The `0ddd88e3` record was not kept. Compare the images
channel by channel:

- correct RGB and wrong alpha is hypothesis 1;
- wrong RGB is hypothesis 2 or 3.

A second arm with a debug knob in `src/pvr/backend.rs` (sample class 25 as
`TEXF_ETC2_RGBA`, gamma off) separates 2 from 3. That arm's RGB is expected
to be too bright, and its alpha should then be right.

### 6.4 The fix

Under hypothesis 1 or 2, the TPU cannot sample these blocks. The fix is to
**decode this one name on the CPU to SRGB8_ALPHA8 on the PowerVR**, the path
`etc2_srgb8_punchthrough_alpha1` already passes on:

- `src/backend.rs`: drop `GLES_TEXFMT_ETC2_SRGB_RGBA` from
  `PVR_SAMPLED_TEXFMTS`. `stored_compressed_format` then refuses the block
  class on the PowerVR.
- `src/gl/texture.rs` (**the src/gl change**):
  - a seventh `Decode` kind, `EacSrgbRgba`, for
    `GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC` in `decoded_format` (`:3834`):
    `(GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE, GLES_TEXFMT_SRGB8_A8, 16, 4)`;
  - its arm in `decode_block_texels` through `etc2::decode_rgba_block`;
  - an order rule: `decoded_format` answers for this name only when
    `stored_compressed_format` is `None`. Otherwise the GC7000UL and the
    V3D, which store the blocks, would start decoding too.
- `COMPRESSED_FORMATS` keeps its 11 names.
- Pins:
  - in `src/pvr/backend.rs` tests, class 25 never reaches
    `texture_descriptor` on the PowerVR;
  - in `tests/es3_etc2_eac.rs`'s `gpu-powervr` arm, the decoded texels
    against Mesa's `etc2_rgba8` decode, sRGB bytes unconverted.

Under hypothesis 3 the fix is in the GL core path the record points at.

## 7. What is not measured

- No board has compared the result images of the 40 Fails (section 6.3).
- yakogl has never programmed the TPU's native EAC formats (70-74).
- The counts in this note are the TSV's at `b25997e4`. A later board run of
  rows 39 and 41 replaces them.
