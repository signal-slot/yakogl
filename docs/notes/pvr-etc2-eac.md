<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# ETC2/EAC on the PowerVR: the 320 AM62P NS-ETC cases, 280 pass, 40 sRGB8_ALPHA8 fail (Mesa sets alpha_msb)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `ad2b5ed`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

ETC2/EAC on the PowerVR (NS-ETC): the 320 AM62P cases, 280 passing through
the decoded formats and 40 `etc2_eac_srgb8_alpha8` Fail; Mesa sets
`IMAGE_WORD1.alpha_msb` for that format and the code does not. The `src/pvr`
fix design, its host test, the CPU decode fallback and what native EAC would
take.

Design note, plan #400 item design-etc2 (roadmap stage 4). It covers the 320
dEQP-GLES3 cases that `tools/cts/am62p-notpass-causes.py` sorted into cause
`NS-ETC` (NotSupported) on the AM62P's PowerVR BXS-4-64 at build `ad2b5ed`. It
says where they were refused, what the TPU can do, the design the code
follows, and what is left. Code addresses are of main `d0b05e3f`
(2026-11-30); line numbers drift, function names are the address. The board numbers are those of `5e4ee804b:docs/es3/am62p-gles3-notpass.tsv`.
Its rows 39-45 were run at `b25997e4` on 2026-11-28 (commit `0ddd88e3`). The
ETC/EAC sampling code (`src/gl/texture.rs` compressed and decode paths,
`src/gl/etc2_store.rs`, `src/core/backend.rs` `PVR_SAMPLED_TEXFMTS`,
`src/pvr/backend.rs` `tex_etc` and the compressed arm of
`texture_descriptor`) is the same at `b25997e4` and at `d0b05e3f`.
The 40 `etc2_eac_srgb8_alpha8` fails are also described in
`docs/notes/pvr-tex-format-sized.md` 3.3 (group F6), which leaves three
hypotheses open. Section 6 here answers its H3 from Mesa's source: Mesa
sets one more bit for this format, `IMAGE_WORD1.alpha_msb`. Section 6 gives
the `src/pvr` fix designed on that reading, its host test, and the decode
fallback.

Mesa is 26.2.1. The vendored `third_party/mesa-26.2.1` holds `texstate.xml`.
`pvr_arch_formats.c`, `pvr_arch_tex_state.c`, `vk_format.h` and
`u_format.yaml` are not vendored; they were read in the full Mesa 26.2.1
tree that `pco_shc` is built from (`tools/cts/deps.toml`). dEQP's sources
were not read: what is said about dEQP is the TSV's message lines and
`docs/notes/etc2-eac.md`.

Nothing was measured on a board for this note. The cause in section 6 is
read from Mesa and is **not confirmed on the board**.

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
- yakogl's IMAGE_WORD0 for it is Mesa 26.2.1's (section 3). Its
  IMAGE_WORD1 is not: Mesa sets `alpha_msb` for this format, yakogl leaves
  it clear on every ETC texture (section 6.1). That is the one difference
  found, and the likely cause; no board has confirmed it.
- No code change is needed for the other 280. Section 6 gives the fix for
  the 40: set `alpha_msb` for the class in `src/pvr/backend.rs`, with a
  host test (6.2). If the board still fails with the bit set, a fallback
  decodes this one name to SRGB8_ALPHA8 on the PowerVR (a named `src/gl`
  change, 6.4).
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
and 44 (`texture.wrap.*`) of `tools/cts/am62p-gles3-tree.txt` (49 images,
counted from 0, since `6f58ed4b`). The run of 2026-11-28 used the 46-image
table, in which `texture.wrap.*` was row 41.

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
(`git show 381b0f09:src/core/backend.rs`, line 190 onward).

### 2.2 At main `d0b05e3f`

The GL core builds the list and the upload refusal from the same test:

- `src/gl/texture.rs:3637` `stored_compressed_formats` builds
  `GL_COMPRESSED_TEXTURE_FORMATS` and `GL_NUM_COMPRESSED_TEXTURE_FORMATS`
  (`src/gl/state.rs:1442`). It lists every name in `COMPRESSED_FORMATS`
  (`texture.rs:3602`, 11 names) that passes one of two checks.
- `src/gl/texture.rs:3626` `stored_compressed_format` checks the block
  classes. It refuses the sRGB pair when `crate::REPORT_ES2` is set or when
  `backend::sampled_texfmts()` (`src/core/backend.rs:335`) lacks the class bit.
- `src/gl/texture.rs:3855` `stored_decoded_format` checks the six decoded
  names. It applies the same test to the class each one decodes into
  (`decoded_format`, `texture.rs:3834`: R16F, RGBA16F, RGBA8, SRGB8_ALPHA8).
- `src/gl/texture.rs:4149` is the only place that refuses an upload of a
  name outside the list (`GL_INVALID_ENUM`). `glCompressedTexImage2D` tries
  the decode branch first (`texture.rs:4450`), and so does
  `glCompressedTexImage3D` for 2D arrays (`texture.rs:6213`).

On the PowerVR, `sampled_texfmts()` is `PVR_SAMPLED_TEXFMTS`
(`src/core/backend.rs:215`). That mask holds:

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

`TEXF_ETC2_SRGB_RGBA` therefore gives the IMAGE_WORD0 Mesa writes for
`VK_FORMAT_ETC2_R8G8B8A8_SRGB_BLOCK`: format 69, gamma on, swizzle RGBA.
Two other words differ from Mesa's:

- IMAGE_WORD1 `alpha_msb`: Mesa sets it for the formats with an alpha
  channel, yakogl clears it for every ETC texture (section 6.1).
- The pack info: yakogl writes 0x11f (`TEX_PCK_INFO_COMPRESSED_UNORM`),
  Mesa's `setup_pck_info` gives 0x1f (`docs/es3/pvr-formats.md` 2.4). The
  three ETC2 names that pass carry the same word, so this is not what the
  40 fail on.

`ETC2_PUNCHTHROUGHA` has a constant (`TEXF_ETC2_PT`, `:1374`), but no GL
name reaches class 3. The EAC values are unused.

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

- `src/core/backend.rs`:
  - five new `GLES_TEXFMT_*` classes: R11, signed R11, RG11, signed RG11
    and sRGB punch-through, with block sizes;
  - their bits, plus class 3 `GLES_TEXFMT_ETC2_RGB_PT`, in
    `PVR_SAMPLED_TEXFMTS`.
- `src/pvr/backend.rs`:
  - `TEXF_EAC_R11*` and `TEXF_EAC_RG11*` via `tex_etc`, with swizzles
    (R, 0, 0, 1) and (R, G, 0, 1);
  - `TEXF_ETC2_SRGB_PT` = `TEXF_ETC2_PT` + `gamma`;
  - `alpha_msb` as Mesa has it (section 6.1): set for the punch-through
    pair, clear for the four EAC formats;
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
  4. `src/gl/etc2_store.rs` `decoded_class` (`:55`), the pure mirror of
     `decoded_format`, follows the same rule, so its tests keep matching.
- What has not been measured: the TPU's EAC decode precision against
  dEQP's nearest threshold, and how it clamps SNORM blocks. The signed
  formats' border colour (Mesa `pvr_arch_border.c`) has not been read.

Native support is a follow-up worth an issue for its memory saving. It is
not needed for stage 4.

## 6. The 40 `etc2_eac_srgb8_alpha8` Fails

`docs/notes/pvr-tex-format-sized.md` 3.3 (group F6) covers the 4
`texture.format.compressed` lines, and its section 6 assigns the 36
`texture.wrap` lines the same cause. dEQP draws these cases into the default
RGBA8 framebuffer, so sRGB render-target changes do not reach them.

### 6.1 The difference from Mesa: `IMAGE_WORD1.alpha_msb` (read, not measured)

What the board shows, with the bit each descriptor carries:

| texture | descriptor | `alpha_msb` | board |
|---|---|---:|---|
| `RGBA8_ETC2_EAC` | `ETC2A_RGBA`, gamma off | 0 | Pass |
| `SRGB8_ETC2` | `ETC2_RGB`, alpha `SRC_ONE`, gamma on | 0 | Pass |
| `SRGB8_ALPHA8`, and the decoded sRGB punch-through | `U8U8U8U8`, gamma on | 1 | Pass |
| `SRGB8_ALPHA8_ETC2_EAC` | `ETC2A_RGBA`, gamma on | 0 | **Fail** |

The failing texture is the only one with gamma on, a real alpha channel
and `alpha_msb` clear.

**yakogl.** The twiddled IMAGE_WORD1 of an ETC texture is packed by
`tex_twiddled_image_word1` (`src/pvr/backend.rs:1533`) with
`alpha_msb = !etc`, so 0. Its three callers are the 2D word (`:7208`), the
cube (`:7051`) and the native 2D array (`:7115`). `tex_etc` (`:1346`) also
gives every ETC format `alpha_msb: false`, but the twiddled word does not
read that field. The sRGB class differs from its linear twin only by word 0
bit 3, which
`a_compressed_srgb_texture_is_the_etc2_descriptor_with_the_tpu_gamma`
(`:12150`) pins.

**Mesa.** `pvr_arch_tex_state.c:308-309` (the twiddled word; `:253-254` is
the stride word) sets `word1.alpha_msb` when
`vk_format_is_alpha_on_msb(format)`. That is `vulkan/util/vk_format.h:214-226`:
colourspace RGB or sRGB, and `swizzle[3] == W`. With the swizzles of
`util/format/u_format.yaml:997-1038`:

| pipe format | swizzle | Mesa `alpha_msb` | yakogl |
|---|---|---:|---:|
| `ETC2_RGB8`, `ETC2_SRGB8` | X, Y, Z, 1 | 0 | 0 |
| `ETC2_RGBA8` | X, Y, Z, W | 1 | 0 |
| `ETC2_SRGBA8` | X, Y, Z, W | 1 | **0** |
| `ETC2_RGB8A1`, `ETC2_SRGB8A1` | X, Y, Z, W | 1 | 0 (class not used) |

**Why the bit can matter only with gamma.** Mesa's comment at
`pvr_arch_tex_state.c:220-223`, in the two-component branch, says: "If
Channel 0 happens to be the Alpha Channel, the ALPHA_MSB bit would not be
set thereby disabling Gamma for Channel 0." So the TPU's gamma stage takes
from `alpha_msb` which end the alpha channel is at, and leaves that channel
linear. The reading for four channels is: with gamma on and `alpha_msb`
clear, the TPU leaves channel 0 (red) linear and decodes alpha. That fits
all four rows of the board table:

- without gamma the bit changes nothing (`RGBA8_ETC2_EAC` passes with it
  clear);
- `SRGB8_ETC2` carries Mesa's own value (0) and passes;
- only `SRGB8_ALPHA8_ETC2_EAC` carries a value Mesa does not.

What Mesa states for certain is the bit's value. What the TPU does with a
wrong value for a four-channel format is this note's reading of that one
comment.

**Against the hypotheses of `pvr-tex-format-sized.md` 3.3.**

- **H3 (Mesa does something more): yes.** That note could not read
  `pvr_arch_tex_state.c`. The file sets `alpha_msb` for this format. The
  format value and `twocomp_gamma` are as yakogl has them.
- **H1 (the TPU gamma-decodes the EAC alpha)** is what this cause looks
  like from outside, with one addition: red would be left linear.
- **H2 (gamma ignored for format 69)**: nothing read supports it. Mesa uses
  the same gamma bit for this format.

### 6.2 The fix: `alpha_msb` as Mesa states it

PowerVR only, in `src/pvr/backend.rs`. No `src/gl` change, no generated
file, no driver change.

1. `TEXF_ETC2_SRGB_RGBA` (`:1362`) becomes
   `TexFormat { gamma: true, alpha_msb: true, ..TEXF_ETC2_RGBA }`.
   `tex_etc` keeps `alpha_msb: false`.
2. The three ETC callers of `tex_twiddled_image_word1` (`:7208`, `:7051`,
   `:7115`) pass the format's bit through `tex_twiddled_image_word1_msb`
   (`:1546`): `fmt.alpha_msb` for an ETC texture, `true` as now for the
   others.
3. Only the failing class changes. `RGBA8_ETC2_EAC` passes 40 of 40 on the
   board with the bit clear and stays as it is. Bringing it and the unused
   punch-through class to Mesa's value is a separate change with its own
   board run.

**Host test.** In `src/pvr/backend.rs` `mod tests`, next to the test at
`:12150`: `an_srgb_etc2_rgba_texture_states_alpha_msb_as_mesa`. It builds
the descriptor (`desc`) for each of the five ETC2 classes as a 2D texture
with 1 and 4 levels, as a cube and as a native 2D array. It asserts on
IMAGE_WORD1 bit 59 (descriptor dword 3, bit 27):

- set for `GLES_TEXFMT_ETC2_SRGB_RGBA` in all three shapes;
- clear for `ETC2_RGB`, `ETC2_RGBA`, `ETC2_RGB_PT` and `ETC2_SRGB_RGB`;
- every other bit of the sRGB RGBA descriptor equals the linear RGBA one,
  but for word 0 bit 3 (gamma).

The same commit changes two existing pins:

- the assertion `s[1..] == l[1..]` in
  `a_compressed_srgb_texture_is_the_etc2_descriptor_with_the_tpu_gamma`
  then holds for the RGB pair only;
- the reference model in `src/pvr/backend_csbgen_tests.rs` (the ETC words
  at `:92` and `:137-138`, "no alpha_msb") gains the bit for the class.

```text
cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --lib pvr::backend::tests
```

The host test shows the word, not the picture: no TPU runs on the host.

### 6.3 The board check

Rerun tree rows 39 (`texture.format.*`, the 4 lines) and 44
(`texture.wrap.*`, the 36) on the AM62P with the fix. The 40 must become
Pass and the other 364 cases of the family (section 1) must stay Pass. No
other case of the TSV uses this class.

The gl_test check of `pvr-tex-format-sized.md` 3.3 is worth running before
and after the fix. It needs no dEQP image: one SRGB8_ALPHA8_ETC2_EAC block
of flat R = G = B = 128 and alpha 128, drawn NEAREST, one pixel read, with
an RGBA8_ETC2_EAC control. It tells the readings apart:

| reading | R | G, B | A |
|---|---:|---:|---:|
| correct | 55 | 55 | 128 |
| section 6.1 (red linear, alpha decoded) | 128 | 55 | 55 |
| H1 alone (alpha decoded too) | 55 | 55 | 55 |
| H2 (gamma ignored) | 128 | 128 | 128 |

If red is not the odd channel before the fix, the bit means something else
than read here. If the 40 still fail with the bit set, 6.4 is the fix.

### 6.4 The fallback: decode it on the CPU (a `src/gl` change)

Hold the format as the six decoded names are held: decoded at upload into
SRGB8_ALPHA8. The board samples that class correctly (the uncompressed
format's cases and the 40 decoded sRGB punch-through cases pass). The
decoder exists (`src/gl/etc2.rs:298` `decode_rgba_block`). The changes:

- `src/core/backend.rs:219`: remove `GLES_TEXFMT_ETC2_SRGB_RGBA` from
  `PVR_SAMPLED_TEXFMTS`. Alone, this makes the name `GL_INVALID_ENUM` and
  the 40 cases NotSupported again.
- **The src/gl change**, in `src/gl/texture.rs`:
  1. `enum Decode` (`:3808`): a new `RgbaSrgb`.
  2. `decoded_format` (`:3834`): the arm
     `GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC => (Decode::RgbaSrgb,
     GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE, GLES_TEXFMT_SRGB8_A8, 16, 4)`.
     It applies only where `stored_compressed_format` returns `None` for
     the name, so the GC7000UL and the V3D keep the blocks.
  3. `glCompressedTexImage2D` (`:4450`) and `glCompressedTexImage3D`
     (`:6213`) ask `stored_decoded_format` first; for this name they must
     keep the block class first.
  4. `decode_block_texels` (`:3865`): the `RgbaSrgb` arm copies
     `etc2::decode_rgba_block`'s texels.
  5. `src/gl/etc2_store.rs` `decoded_class` (`:55`), the pure mirror of
     `decoded_format`, follows the same rule.
- Host tests: `tests/es3_etc2_eac.rs` gains the name under `gpu-powervr`
  (decoded texels equal `etc2`'s reference decode, stored as
  `GLES_TEXFMT_SRGB8_A8`; blocks under `gpu-vivante` and `gpu-v3d`), and
  `compressed_srgb_etc2_is_stored_as_blocks_in_the_srgb_class` changes for
  the PowerVR.

Cost: 4 bytes a texel instead of 1, and the rules of a decoded texture
(`docs/notes/etc2-eac.md` 4). `COMPRESSED_FORMATS` keeps its 11 names.

It is not the first choice: it needs `src/gl`, which a PowerVR fix of plan
#400 must not touch, it costs memory, and it leaves the descriptor
different from Mesa's.

## 7. What is not measured

- Whether `alpha_msb` is the cause of the 40 Fails (section 6.1). Only the
  board can say; no board has run the fix or the gl_test check of 6.3.
- What the failing pictures look like: this note had the TSV's message
  lines only, not the records of the 2026-11-28 run.
- yakogl has never programmed the TPU's native EAC formats (70-74).
- The counts in this note are the TSV's at `b25997e4`. A later board run of
  rows 39 and 44 replaces them.
