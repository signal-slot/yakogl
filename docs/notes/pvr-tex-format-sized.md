<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The 158 AM62P `texture.format` fails (T-FORMAT): groups, causes, fixes

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `ad2b5ed`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

The AM62P `texture.format` fails (T-FORMAT): the 158 lines at `ad2b5ed` by
format and target (150 integer cube/array/3D compile refusals, Pass on the
board at `b25997e4`; 8 RGBA32F stored as halves, fixed at `ecd9743e`), and
the open `etc2_eac_srgb8_alpha8` group (4 format + 36 wrap lines): its
hypotheses, a gl_test board check, and fix designs.

Cause row T-FORMAT of `tools/cts/am62p-notpass-causes.py` takes every `Fail`
line of `0f4fae4d0:docs/es3/am62p-gles3-notpass.tsv` under `texture.format.` (`python3
-I tools/cts/am62p-notpass-causes.py --list <(git show 0f4fae4d0:docs/es3/am62p-gles3-notpass.tsv)`).
At build `ad2b5ed` (run 2026-10-13/14) the row held 158 lines. This note
splits them by format and target, gives each group's cause at that build,
and says which commit on main fixes it. It also covers what the row holds
since tree row 39 was rerun at build `b25997e4` on 2026-11-28 (`0ddd88e3`):
12 lines, 8 of the old groups and 4 new ones. The causes were found on the
host; the board data is that of `0ddd88e3`, and nothing new was run on the
board for this note.

**Result.** Each of the 158 lines belongs to one of two causes, and main
fixes both:

- 150 lines are "Failed to compile shader program at
  glsTextureTestUtil.cpp:411". These are the 25 integer formats on the cube,
  2D-array and 3D targets. The PowerVR selector refused integer cube, 3D and
  2D-array samplers. Fixed at or before `381b0f09`. **Board-confirmed:** all
  150 are Pass at `b25997e4`.
- 8 lines are "Image comparison failed". These are `rgba32f` on all four
  targets. GL_RGBA32F was stored as halves. Fixed at `ecd9743e`
  (2026-11-23). They still fail at `b25997e4` (2026-11-21), which is older
  than the fix, so that run does not test it.

The 2026-11-28 run added 4 lines that were `NotSupported` at `ad2b5ed`:
`texture.format.compressed.etc2_eac_srgb8_alpha8_{2d,cube}_{pot,npot}`
("Image comparison failed"). ETC2/EAC is now exposed, and the other 28
`compressed` cases pass. This group (F6, section 3.3) is open, and so are
the 36 `texture.wrap.etc2_eac_srgb8_alpha8.*` lines of the same run, which
no cause row takes yet. Section 3.3 gives the hypothesis, the board check
that decides it, and a fix design for each outcome.

No src/gl change is needed for F1-F5. F6's fallback design does need one
(section 4). What is left on the board is tree row 39 at a build that has
`ecd9743e`, plus the F6 check (section 5).

## 1. Data

- **Cases at `ad2b5ed`.** The 158 `Fail` lines of
  `texture.format.sized.{2d,2d_array,3d,cube}`. The other 48
  `texture.format` lines were `NotSupported`: 32 under `compressed`
  (ETC2/EAC, cause NS-ETC) and 16 `srgb_r8` / `srgb_rg8` (cause
  NS-SRGB-R8RG8). They were not T-FORMAT.
- **Cases at `b25997e4`.** The TSV of `0ddd88e3` has 12 T-FORMAT lines: the 8
  `sized.*.rgba32f_{pot,npot}` lines of F5 and the 4
  `compressed.etc2_eac_srgb8_alpha8_*` lines of F6. The 16 sRGB R8/RG8
  lines are still `NotSupported`. The 32 `compressed` lines became 28 Pass
  and 4 Fail. `0ddd88e3`'s message lists the moves: "Fail -> Pass ...
  texture.format.sized 150", "NotSupported -> Pass ... texture.format.compressed
  28", "NotSupported -> Fail ... texture.format.compressed 4".
- **Builds.** `texture.format.*` is in tree row 39 of
  `tools/cts/am62p-gles3-tree.txt` (counted from 0, the line with
  `texture.filtering.cube.*,texture.format.*,texture.mipmap.*,...`). Before
  `0ddd88e3`, the TSV header put rows 22-45 at build `ad2b5ed` (run
  2026-10-13/14). That commit is not in this repository's history: the
  history's root is `381b0f09` (2026-10-27), and `ad2b5ed` is older. Since
  `0ddd88e3`, the header puts rows 39-45 at build `b25997e4` (2026-11-21;
  run 2026-11-28, image img40, `resets=0`). `381b0f09` is an ancestor of
  `b25997e4`. `ecd9743e` is not.
- **Code cited.** Line numbers are at origin/main `df6240d0` (2026-11-28).
  Its `src/pvr`, `driver/src/pvr`, `src/shaderc/online/powervr`,
  `src/shaderc/mod.rs`, `src/core/backend.rs` and `src/gl` are byte for byte
  those of `5f781c49` and `3df3adfc` (`git diff --stat` over those paths is
  empty).
- **What dEQP's cases do.** The rest of this note relies on this.
  - Upload: each case uploads level 0 only.
  - Sampling: it samples with NEAREST (`docs/notes/etc2-eac.md` section 3:
    `texture.format` uses NEAREST and a 2/255 threshold). The sampler type
    comes from the format (`getSamplerType`; `texture-failure-map.md` 2.1,
    row `format.sized`), so an integer format is read through an
    `isampler*` or `usampler*`.
  - Output: the shader writes `vec4(texel) * u_scale + u_bias` to the RGBA8
    default framebuffer.
  - Levels and filters: there is no mip chain, so the level causes K3, K4
    and K5 (`texture-failure-map.md` 2.2.1) do not apply. No integer format
    is filtered.
  - The level-0 and NEAREST shape is recalled from dEQP's
    `es3fTextureFormatTests.cpp`, not re-read: there is no dEQP source on
    this host. The 2/255 threshold and NEAREST come from `etc2-eac.md`.
- **A control in the same run.** At `ad2b5ed` every integer format on the
  plain **2D** target passed. The TSV has no `texture.format.sized.2d.*`
  integer line; its only `sized.2d` fails are `rgba32f_pot` and
  `rgba32f_npot`. Those 2D cases go through the same upload conversion, the
  same TPU format words and the same output conversion (including the
  32-bit `r32ui` .. `rgba32ui` values through `u2f`). The 150 failures
  differ from them only in the sampler's dimension.

## 2. The per-format table

The counts are lines of the TSV. "pot" and "npot" count as 2 lines per
format and target.

| group | formats | 2d | 2d_array | 3d | cube | lines | message at `ad2b5ed` | state | at `b25997e4` |
|---|---|---:|---:|---:|---:|---:|---|---|---|
| F1 | 4-component integer: `rgba8i`, `rgba8ui`, `rgba16i`, `rgba16ui`, `rgba32i`, `rgba32ui` | 0 | 12 | 12 | 12 | 36 | Failed to compile (glsTextureTestUtil.cpp:411) | fixed at `381b0f09` (or earlier) | 36 Pass |
| F2 | 3-component integer: `rgb8i`, `rgb8ui`, `rgb16i`, `rgb16ui`, `rgb32i`, `rgb32ui` | 0 | 12 | 12 | 12 | 36 | Failed to compile | fixed at `381b0f09` (or earlier) | 36 Pass |
| F3 | 1- and 2-component integer: `r8i`, `r8ui`, `r16i`, `r16ui`, `r32i`, `r32ui`, `rg8i`, `rg8ui`, `rg16i`, `rg16ui`, `rg32i`, `rg32ui` | 0 | 24 | 24 | 24 | 72 | Failed to compile | fixed at `381b0f09` (or earlier) | 72 Pass |
| F4 | packed integer: `rgb10_a2ui` | 0 | 2 | 2 | 2 | 6 | Failed to compile | fixed at `381b0f09` (or earlier) | 6 Pass |
| F5 | `rgba32f` | 2 | 2 | 2 | 2 | 8 | Image comparison failed | fixed at `ecd9743e` | 8 Fail (the build predates the fix) |
| | **total** | 2 | 52 | 52 | 52 | **158** | 150 compile + 8 image | | 150 Pass, 8 Fail |

The row since `0ddd88e3` also holds a group that was not among the 158:

| group | format | 2d | cube | lines | at `ad2b5ed` | at `b25997e4` | state |
|---|---|---:|---:|---:|---|---|---|
| F6 | `compressed.etc2_eac_srgb8_alpha8` | 2 | 2 | 4 | NotSupported (NS-ETC) | Fail, Image comparison failed | open (section 3.3) |

So T-FORMAT is 8 + 4 = 12 lines in today's TSV, which matches
`am62p-notpass-causes.py`'s T-FORMAT count of 12.

Checks on the totals:

- By group: 36 + 36 + 72 + 6 + 8 = 158, the T-FORMAT row at `ad2b5ed`.
- By target: 2 + 52 + 52 + 52 = 158.
- By message: 150 compile + 8 image. `grep -P
  "^Fail\tdEQP-GLES3.functional.texture.format" <(git show 0f4fae4d0:docs/es3/am62p-gles3-notpass.tsv)`
  gave 158 lines with these two messages and no others before `0ddd88e3`
  (`git show 0ddd88e3~1:docs/es3/am62p-gles3-notpass.tsv`). At `df6240d0`
  it gives 12, all "Image comparison failed".

F1-F4 are split by how the GL core stores the format, which is also the
part a regression would show up in. They share one cause.

## 3. Causes and fixes

### 3.1 F1-F4 (150): the integer cube, 3D and 2D-array sampler was refused

**Cause at `ad2b5ed`.** The message comes from dEQP's program build in
`glsTextureTestUtil.cpp:411`. The PowerVR online compiler refused the
program: the selector turned down `isamplerCube`, `usamplerCube`,
`isampler3D`, `usampler3D`, `isampler2DArray` and `usampler2DArray`
look-ups, and selected an integer `smp` only for the 2D dimension. It is
the same refusal as K1 and K1b of `texture.specification`
(`texture-failure-map.md` 2.2.1). The 2D control in section 1 shows that
nothing past the compiler failed for these formats.

**Fixed at `381b0f09` (or earlier)**, in `src/shaderc/online/powervr/select.rs`.
The integer selection was already at the history's root, so the fixing
commit is between `ad2b5ed` and `381b0f09` and is not in this repository:

- `smp_type` (`select.rs:153`): a sample takes the sampler's return type
  (S32 for `isampler*`, U32 for `usampler*`), and an integer `smp` is built
  without `fcnorm`.
- The 3D slice-grid arm (`select.rs:1700-1745`; `PVR_NATIVE_3D_DEFAULT` is 0,
  `src/shaderc/mod.rs:342`) reads an integer texture at its nearest slice,
  `floor(clamp(r * depth, 0, depth - 1))`. It does not shift by half a slice
  and does not mix two slices (`let integer = ret != ir::ScalarType::F32`,
  `:1703`).
- The 2D-array arm picks the layer in integers (`array_layer_addr`,
  `select.rs:4270`). Native 2D arrays are the default since `02c5c9af`
  (2026-11-27; `PVR_NATIVE_ARRAY_DEFAULT = 1`, `src/shaderc/mod.rs:314`).
- The native cube (`PVR_NATIVE_CUBE_DEFAULT = 1`, `src/shaderc/mod.rs:282`)
  samples integer texels from the copy that `gl::native_cube` makes.
- Unit test `integer_cube_3d_and_array_lookups_select_as_integer_smp`
  (`select.rs:6574`) checks one `smp` of the integer type per look-up for
  every target. It is present at `381b0f09`.

**Storage at the tip.** No change since `ad2b5ed` is needed for these
cases; this lists why they would draw right:

- F1. RGBA8/16/32 I and UI are their own classes. `es3_formats.rs` rows
  `:167-172` give the classes, and `es3_tex_format` (`src/pvr/backend.rs:1436`)
  maps them to the TPU formats U8U8U8U8 / S8S8S8S8 .. U32U32U32U32 /
  S32S32S32S32 (`TEXF_RGBA8UI` .. at `backend.rs:1412-1417`), all in
  `PVR_SAMPLED_TEXFMTS` (`src/core/backend.rs:215`).
- F2 and F3. The RGB, R and RG integer formats are stored widened to the
  4-component class of the same width and sign (`U8_ST` .. `I32_ST`,
  `R8U_ST` .. `RG32I_ST`, `es3_formats.rs:83-102`; the 1- and 2-component
  classes are not in `PVR_SAMPLED_TEXFMTS`, so the second, wide entry is
  taken). `masked` (`es3_formats.rs:580`) fills the missing components
  with (0, 0, 0, 1) at upload, so the texel the TPU reads is the GL one.
  `83f267dd` (2026-11-27, `int_store_alpha`, `backend.rs:1480`) adds
  SWIZ.ONE for the alpha of such a store. Cases that only upload and
  sample do not need it, because the upload already wrote 1, but it does
  not hurt them. It is for stores that a draw or a NULL upload fills.
- F4. `rgb10_a2ui` is one 10/10/10/2 dword (`es3_formats.rs:139-147`, encode
  at `:677`). It is read as the TPU format A2R10B10G10 without `fcnorm`
  (`GLES_TEXFMT_RGB10A2UI => (TEXF_RGB10A2, ..)`, `backend.rs:1441`), which
  is in the sampled mask (`src/core/backend.rs:222`).

**Host evidence at the tip.**

- `tests/pvr_int_targets_deqp.rs` (`ad589d91`, 2026-11-25) compiles and
  links dEQP's exact fragment shader for all six integer sampler types
  under three switch settings: the defaults, every native target on, and
  every native target off. It does the same for the vertex stage with
  `textureLod`. With the native targets on, it checks that the `smp` has
  the native `dmn`.
- `tests/pvr_int_cube.rs` (`0ec67c94`) checks the texel placement and the
  NEAREST look-up of integer cubes (R8UI, R32UI, RG16I, RGBA8I, RGBA16UI,
  RGBA32I) on both the stacked and the native cube.
- The host dEQP-GLES3 run at `9390b7d2` (`docs/es3/host-gles3-part-powervr.tsv`,
  section `notpass`) has no compile line and no `gl-error` line for any
  `texture.format.sized` case. Its only such lines are the 16 sRGB R8/RG8
  `NotSupported`. The host keeps the command stream and reads black pixels,
  so an image verdict there means nothing. What it shows is that the 150
  programs now build.

**Board evidence.** On the AM62P, tree row 39 at `b25997e4` (`0ddd88e3`,
run 2026-11-28) has all 150 of these cases as Pass, on the library's
default arms: native cube, native 2D array, and the 3D slice grid
(`PVR_NATIVE_3D_DEFAULT` 0). `0ddd88e3` counts them under "Fail -> Pass ...
texture.format.sized 150".

**Fix design.** None needed. **Host test.** The three pins above.

### 3.2 F5 (8): GL_RGBA32F stored as halves

**Cause at `ad2b5ed`.** The GL core kept GL_RGBA32F as RGBA16F halves on the
PowerVR. `rgba32f_own_class` (`src/gl/texture.rs:6618`) opted in only
`gpu-vivante` (see the diff of `ecd9743e`). dEQP's float values go beyond
the half maximum 65504 (the `ecd9743e` message gives +-1e5), so those
texels became infinity and the image comparison failed on all four
targets.

The 2D `rg32f`, `rgb32f` and `r32f` cases passed in the same run because
they take the `es3_formats` row's storage list `F32_ST =
[GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA16F]` (`es3_formats.rs:82`). That
list starts with the 32-bit class, which the PowerVR's sampled mask already
held (`src/core/backend.rs:230`). Only the GL_RGBA32F name took the halves path
(`ecd9743e`'s rewritten comment above `rgba32f_own_class`).

**Fixed at `ecd9743e`** (2026-11-23). `rgba32f_own_class` now includes
`gpu-powervr` (`texture.rs:6621`), so GL_RGBA32F is stored as
`GLES_TEXFMT_RGBA32F` and read as F32F32F32F32 (`TEXF_RGBA32F`,
`backend.rs:1418`). `ecd9743e` is an ancestor of the board pin `472630df`.

**Host test.** `tests/es3_rgba32f_pvr.rs` (`ecd9743e`, extended in `6c262deb`):

- `rgba32f_samples_full_floats` checks the bound class and the uploaded
  floats (1e5 and -1e5 among them) for 2D, 2D array, stacked cube and 3D.
- `rgba32f_native_cube_copy_carries_full_floats` does the same for the
  native cube's copy.

The 2D-array shape runs at the default switch, which is native since
`02c5c9af`.

**Board state.** The 8 lines are still Fail at `b25997e4`, with the same
message. That is expected: `b25997e4` (2026-11-21) is older than
`ecd9743e` (2026-11-23) and does not contain it (`git merge-base
--is-ancestor ecd9743e b25997e4` is false). The run does not test the fix.

**Fix design.** None needed.

### 3.3 F6 (4): `compressed.etc2_eac_srgb8_alpha8` draws wrong (open)

**Lines.** `texture.format.compressed.etc2_eac_srgb8_alpha8_{2d,cube}_{pot,npot}`,
"Image comparison failed", at `b25997e4`. The same run also has the 36
`texture.wrap.etc2_eac_srgb8_alpha8.*` cases as Fail ("Image verification
failed"). `am62p-notpass-causes.py` puts those 36 under `unattributed`, but
they are the same format and very likely the same cause.

**Controls in the same run.** The same image passes these cases:

| case family | TPU format (`src/pvr/backend.rs:1356-1362`) | gamma | result at `b25997e4` |
|---|---|---|---|
| `etc2_eac_rgba8` (format and wrap) | `COMPRESSED_ETC2A_RGBA` (`TEXF_ETC2_RGBA`) | off | Pass |
| `etc2_srgb8` (format and wrap) | `COMPRESSED_ETC2_RGB` (`TEXF_ETC2_SRGB_RGB`) | on | Pass |
| `etc2_srgb8_punchthrough_alpha1` | decoded at upload to `SRGB8_ALPHA8` (`src/gl/etc2_store.rs:62`), then U8U8U8U8 (`TEXF_SRGB8_A8`) | on | Pass |
| `etc2_eac_srgb8_alpha8` (format and wrap) | `COMPRESSED_ETC2A_RGBA` (`TEXF_ETC2_SRGB_RGBA`) | on | **Fail** |

So the GL core's block upload, the twiddled block grid, the EAC alpha
half and the TPU gamma bit each work on the board in some case. Only the
combination fails: the ETC2A_RGBA format with `gamma` on.

**What yakogl sends.** `TEXF_ETC2_SRGB_RGBA` is `TEXF_ETC2_RGBA` with
`gamma: true` (`backend.rs:1362`). That sets TEXSTATE_IMAGE_WORD0 bit 3
and changes nothing else. The host unit test
`a_compressed_srgb_texture_is_the_etc2_descriptor_with_the_tpu_gamma`
(`backend.rs:12150`) pins that `s[0] == l[0] | 1 << 3` and that the other
words match. This is what Mesa's `pvr_arch_pack_tex_state` does for
VK_FORMAT_ETC2_R8G8B8A8_SRGB_BLOCK (`docs/es3/pvr-formats.md:406`,
`docs/es3/srgb.md` 4.3). The upload is the linear class's, and
`compressed_srgb_etc2_is_stored_as_blocks_in_the_srgb_class`
(`src/gl/texture.rs:9926`) pins it. The host cannot read back what the TPU
decodes, so it cannot tell the hypotheses below apart.

**Hypotheses, most likely first.**

- **H1. The TPU gamma-decodes the EAC alpha too.** For four-channel
  uncompressed formats, alpha is not gamma'd (`srgb.md` 4.3). The ETC2A
  decoder may hand the gamma stage four channels with no "alpha is linear"
  mark. If so, every alpha below 1.0 reads low, and dEQP compares alpha
  because the default framebuffer has alpha bits. This fits the results:
  `etc2_srgb8` has a constant alpha of 1, and gamma(1) = 1.
- **H2. The gamma bit is ignored for ETC2A_RGBA.** In that case RGB would
  read as the linear `etc2_eac_rgba8` does: too bright by the sRGB curve.
- **H3. Mesa's driver does something more** for this format that the
  vendored tree does not show: there is no `pvr_arch_tex_state.c` under
  `third_party/`, only `csbgen`. For example it could set `twocomp_gamma`,
  or a different format value. The citation in `srgb.md` 4.3 is from the
  file as read when that note was written.
  **Answered 2026-11-30: yes.** Mesa 26.2.1's `pvr_arch_tex_state.c:308-309`
  sets `IMAGE_WORD1.alpha_msb` for this format, and yakogl clears it on
  every ETC texture. `docs/notes/pvr-etc2-eac.md` 6 has the reading, the
  `src/pvr` fix with its host test, and how the board check below reads
  under it (R 128, G and B about 55, A about 55). Not confirmed on the
  board.

**Board check that decides it (gl_test, AM62P).** Upload one 4x4
SRGB8_ALPHA8_ETC2_EAC block. Use an ETC2 RGB half of one flat colour
(R = G = B = 128 as an individual-mode block) and an EAC alpha half of
flat 128. Draw it NEAREST to an RGBA8 target with blending off, then read
one pixel:

- expected: RGB about 55 (sRGB 128 decodes to 0.216), A 128;
- H1: RGB about 55, A about 55;
- H2: RGB 128, A 128.

Run the same draw with GL_COMPRESSED_RGBA8_ETC2_EAC as a control (expected
128, 128). This fits as a new check in gl_test 204 (the sRGB texture case,
`srgb.md` 4.3 "gl_test 204 check 6"). It needs one AM62P image and no
dEQP.

**Fix designs.**

- **If H1 (alpha gamma'd), PowerVR-only fix, preferred: read alpha
  through a swizzle that skips the gamma stage.** This works only if the
  TPU applies gamma before the swizzle and a swizzle can route a channel
  past it, and nothing in the tree says either. Otherwise H1 needs the
  decode fallback below.
- **Decode fallback, any outcome: decode at upload.** Store
  SRGB8_ALPHA8_ETC2_EAC the way the punch-through sRGB format already is:
  `decoded_format` (`src/gl/texture.rs:3834`) maps
  GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2 to `Decode::PunchSrgb`,
  stored as GL_SRGB8_ALPHA8 / `GLES_TEXFMT_SRGB8_A8`, 4 bytes a texel.
  Then the TPU reads U8U8U8U8 with gamma (`TEXF_SRGB8_A8`), the path that
  passes `texture.format.sized.*.srgb8_alpha8` and the punch-through sRGB
  cases on the board. The change has two parts:
  1. `src/core/backend.rs`: drop `GLES_TEXFMT_ETC2_SRGB_RGBA` from
     `PVR_SAMPLED_TEXFMTS` (`:219`). Then `stored_compressed_format`
     (`src/gl/texture.rs:3626`) returns None for the name on the PowerVR.
     This file is not src/gl.
  2. **src/gl change:** in `decoded_format` (`src/gl/texture.rs:3834`),
     add `GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC` → a new `Decode::Rgba8EacSrgb`
     (`GL_SRGB8_ALPHA8`, `GL_RGBA`, `GL_UNSIGNED_BYTE`,
     `GLES_TEXFMT_SRGB8_A8`, 16-byte block, 4 bytes a texel). Its
     `decode_block_texels` arm (`:3865`) joins `etc2`'s RGB decode of bytes
     8..16 with the EAC alpha of bytes 0..8 (`src/gl/etc2.rs`, the
     RGBA8_ETC2_EAC layout at `:42`). `glCompressedTexImage2D` tries
     `stored_decoded_format` before the block path (`texture.rs:4450`), so
     the new entry must apply only where `stored_compressed_format` refuses
     the name. That keeps the blocks on the GC7000UL and the V3D, which
     sample them. Do the same in the 3D/array path (`:6213`) and keep the
     pure mirror `src/gl/etc2_store.rs` `decoded_class` (`:55`) in step.
     This change belongs to whoever owns src/gl (plan #397 holds src/gl
     now). It is named here and not made.

  Cost: 4 bytes a texel instead of 1. No read-back is affected, because ES
  3.0 has no compressed-image read. GL_COMPRESSED_TEXTURE_FORMATS keeps
  the name, because `stored_compressed_formats` (`:3637`) also takes
  `stored_decoded_format`.
- **If H3 (Mesa differs):** copy Mesa's word into `TEXF_ETC2_SRGB_RGBA`
  (src/pvr only) and pin the new word in
  `a_compressed_srgb_texture_is_the_etc2_descriptor_with_the_tpu_gamma`.

**Host tests for the fix.** For the decode fallback, extend
`tests/es3_etc2_eac.rs` (the decoded names; its
GL_COMPRESSED_TEXTURE_FORMATS check at `:690-697` already lists the name)
with an SRGB8_ALPHA8_ETC2_EAC block whose decoded texels must
equal `etc2`'s reference decode, stored as `GLES_TEXFMT_SRGB8_A8` under
`gpu-powervr` and as blocks under `gpu-vivante` / `gpu-v3d`. Then update
`compressed_srgb_etc2_is_stored_as_blocks_in_the_srgb_class` for the
PowerVR. For H3, the descriptor unit test named above.

## 4. src/gl

F1-F5: none. Both fixes are on main. F5's fix was a src/gl change
(`src/gl/texture.rs` `rgba32f_own_class`, `ecd9743e`), and it has landed.

F6: only the decode fallback needs one, `src/gl/etc2_store.rs`
`decoded_class` and `block_texels` (section 3.3), and only if the board
check rules out a src/pvr fix. Its src/core/backend.rs half is outside src/gl.

## 5. What is left: the board check, and what to do if it fails

Two board steps are left:

1. **F5.** Run tree row 39 on the AM62P at a build that contains
   `ecd9743e`, for example the pin `472630df` (2026-11-27, item board-d)
   or the origin/main tip of plan #400. The expected result is that the 8
   `rgba32f` lines become Pass, the 150 F1-F4 lines stay Pass, and the 16
   sRGB R8/RG8 lines stay `NotSupported`.
2. **F6.** Run the gl_test check of section 3.3 to decide H1/H2/H3, then
   land the matching fix with its host test and rerun rows 39 and 44. Row
   39 holds `texture.format.*` (the 4 lines) and row 44 `texture.wrap.*`
   (the 36; row 41 in the 46-image table of the 2026-11-28 run), so the
   4 + 36 `etc2_eac_srgb8_alpha8` lines need both images.

T-FORMAT is closed when both steps end with 0 lines. Row 39 also holds
`texture.filtering.cube` and `texture.mipmap`, whose causes are separate.

If some lines still fail on the board, read the group and the message
against this table. Each row is a contingency, not a known defect:

| still failing | most likely place | design | host test |
|---|---|---|---|
| F1-F4 on `cube` only, image | the native cube copy of the 4-, 8- and 16-byte integer stores (`gl::native_cube`; every F1-F3 format is stored 4-component, so those are the only widths) | compare against the stacked cube (`DEQP_PVR_NATIVE_CUBE=0` image, or `pvr_set_native_cube(0)`). If only native fails, fix the copy's texel size and twiddle for that store in the copy code | extend `tests/pvr_int_cube.rs`. It already covers the three store widths (R8UI and RGBA8I 4 bytes, RG16I and RGBA16UI 8, R32UI and RGBA32I 16); add an RGB format (F2) and `rgb10_a2ui` (F4) |
| F1-F4 on `3d` `_npot` only, image | the slice grid of an NPOT volume (`vol_uv` / `vol_cells`, `select.rs` near `:1737`) | run the native-3D image (board-n3d, `DEQP_PVR_NATIVE_3D=1`). If native passes, the fix is the `PVR_NATIVE_3D_DEFAULT` flip (a shared switch in `src/shaderc/mod.rs:342`, decided in n3d-default-decide), not src/pvr | `tests/es3_pvr_3d.rs` with an `isampler3D` 11x31x7 case |
| F1-F4 on `2d_array`, image | the native array copy (default since `02c5c9af`) | compare against the stacked arm (`DEQP_PVR_NATIVE_ARRAY=0`). Fix in the native array copy for that texel width | `tests/pvr_array_native_cases.rs` with integer formats |
| F5 on any target, image | `ecd9743e` is missing from the build (as at `b25997e4`), or the TPU's F32F32F32F32 read | check the build's ancestry first. Otherwise compare the board picture with `es3_rgba32f_pvr`'s texels | `tests/es3_rgba32f_pvr.rs` |
| F6 after its fix | the decode or the descriptor chosen in section 3.3 | compare against `etc2_srgb8_punchthrough_alpha1` (same stored class after the decode fallback) | as named in section 3.3 |
| a compile line again | a regression in `select.rs` | `tests/pvr_int_targets_deqp.rs` and the `select.rs:6574` unit test must catch it on the host first | as named |

## 6. Corrections to the documents this note relies on

- `src/core/backend.rs:207-209` (the doc comment of `PVR_SAMPLED_TEXFMTS`) still
  says that "the other integer sampler dimensions are refused by name at
  compile time". That has not been true since `381b0f09` (section 3.1).
  This note does not edit that comment; the work is in the report.
- `am62p-notpass-causes.py` describes T-FORMAT as "integer / sized formats
  sampled or uploaded wrongly". At `ad2b5ed` none of the 158 lines was an
  upload or sampling error: 150 were compile refusals and 8 were the
  RGBA32F half storage. Since `0ddd88e3` the row holds the 4 F6 lines, an
  ETC2 sRGB format, which the description does not name.
- The same script leaves the 36 `texture.wrap.etc2_eac_srgb8_alpha8.*`
  lines `unattributed`. Section 3.3 gives them F6's cause.
- `docs/es3/srgb.md` 4.3 says the punch-through sRGB format is "Not built".
  At `df6240d0` it is decoded at upload to SRGB8_ALPHA8
  (`src/gl/texture.rs:3845`) and passes on the board.
