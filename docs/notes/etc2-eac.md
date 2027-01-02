<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# ES 3.0 ETC2/EAC: the six formats the GL core decodes at upload

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Design, plan #354 (roadmap stage 4), decided by its design item at main
`6f9e52d4` against VK-GL-CTS `93bca01`. ES 3.0 requires ten ETC2/EAC formats.
The GL core stores four of them as blocks (`RGB8_ETC2`, `SRGB8_ETC2`,
`RGBA8_ETC2_EAC`, `SRGB8_ALPHA8_ETC2_EAC`; `ETC1_RGB8_OES` is the fifth name
and is not one of the ten). This note is about the other six and why they do
not get a class of their own yet. Function names are the address; line
numbers are of main at `6dc53970` and drift.

Status: the decoder (`src/gl/etc2.rs`, with Mesa's outputs as vectors), the
six names in the GL core (`decoded_format`, `decoded_image_2d`,
`decoded_image_array`, `texture_write_decoded` in `src/gl/texture.rs`;
`GlTexture::decoded_from`), the four ETC2 classes in `V3D_SAMPLED_TEXFMTS`
and the host tests (`tests/es3_etc2_eac.rs`, `tests/es3_etc2_v3d.rs`,
`tests/es3_decoded_class_v3d.rs`) are on main, and section 7 is the host dEQP
before/after run over the pinned CTS. Nothing here was measured on a board.

## 1. The decision

The GL core decodes the six formats on the CPU at upload (decoder
`src/gl/etc2.rs`) into a class every back end already samples, on v3d, pvr
and vivante:

| GL name | stored as | texel | value |
|---|---|---|---|
| `R11_EAC` | `R16F` | (r, 0, 0, 1) | u16 / 65535 |
| `SIGNED_R11_EAC` | `R16F` | (r, 0, 0, 1) | max(i16 / 32767, -1) |
| `RG11_EAC` | `RGBA16F` | (r, g, 0, 1) | as R11_EAC per channel |
| `SIGNED_RG11_EAC` | `RGBA16F` | (r, g, 0, 1) | as SIGNED_R11_EAC per channel |
| `RGB8_PUNCHTHROUGH_ALPHA1_ETC2` | `RGBA8` | alpha 0 or 255 | rgb 0 where alpha is 0 |
| `SRGB8_PUNCHTHROUGH_ALPHA1_ETC2` | `SRGB8_A8` | alpha 0 or 255 | rgb 0 where alpha is 0 |

`RG11` goes to RGBA16F because there is no RG16F class. The memory cost is 4x
for R11 (16 bits a texel against 4) and 8x for the others (RGBA16F 64 bits a
texel against 8; RGBA8 32 bits against 4). This is what Mesa's `util_format`
does when a driver has no hardware for a compressed format.

A format is stored only if the build is not `report-es2` and the back end
samples its decode class (`backend::sampled_texfmts()`, the same test
`stored_compressed_format` applies to the sRGB pair today). The four native
formats stay native. The Mali samples none of the decode targets, so the six
stay `GL_INVALID_ENUM` there.

Why not a native class now: each back end needs its own class constants, mask
bits and, on the GC, new `gc_texfmt` arms (section 6); the V3D and PowerVR
files are owned by other plans. The decode needs nothing from a back end.

## 2. Why R16F and not R32F

ES 3.0 does not filter 32-bit float (`es3_formats::filterable`), and
`texture.wrap` has LINEAR cases for the EAC formats. The GC does not sample
RGBA32F either. A half float holds all 2048 unsigned and all 2047 signed R11
codes as distinct values, so nothing is lost by the narrower class.

## 3. dEQP's tolerance for 11-bit EAC

Sources are the CTS files named; they are not in this machine's deps cache,
so the lines below are the design item's reading, not re-read for this note
(the sRGB `colorBits` line was read in 93bca01).

- The reference decoder widens an 11-bit value with
  `extend11To16(v) = (v << 5) | (v >> 6)` (`tcuCompressedTexture.cpp:804-816`;
  the signed form applies the sign) and the reference level is
  `UNORM_INT16` / `SNORM_INT16`. Our decode (`u16 / 65535`,
  `max(i16 / 32767, -1)` on the same 16-bit value) is the same number.
- `texture.wrap` (`es3fTextureWrapTests.cpp:388-399`) uses
  `computeColorBitsThreshold(8, colorBits) / colorScale`. `colorBits` is 6
  for every sRGB format in every filter mode, nearest-only included
  (`es3fTextureWrapTests.cpp:391-392`); for the other formats it is 7 for
  nearest-only and 6 otherwise. `tcuTexVerifierUtil.cpp:49-56` gives
  `(2^(b-n) + 1/256) / (2^b - 1)`: 7 bits 0.0078585, 6 bits 0.015702. The
  signed formats (colour scale 0.5) double them: 0.015717 and 0.031403. So
  the R11/RG11 formats get 0.0078585 (unsigned) or 0.015717 (signed) with
  nearest-only filtering, and the sRGB formats get 0.015702 whatever the
  filter.
- `texture.format` (`es3fTextureFormatTests.cpp:192/413/590`) uses
  2/255 = 0.00784 and NEAREST.
- Our error is the half-float rounding of a 16-bit value in [0, 1] or
  [-1, 1]: 2.37e-4 unsigned, 2.29e-4 signed with round-to-nearest-even
  (`es3_formats::f32_to_half`), about 3% of the tightest tolerance (nearest,
  0.0078585). The truncating `texture::float_to_half` gives 4.88e-4. Use
  `f32_to_half`.

The punch-through pair has no such margin question: RGBA8 holds the decoded
8-bit result exactly, and SRGB8_A8 is sampled through the same sRGB decode as
the native pair. Both are exact, so they are inside any threshold above,
including the sRGB 6-bit one.

## 4. The GL core's rules for a decoded texture

- `GlTexture.decoded_from` (a new field; grep `tests/` and `src/` for struct
  literals of `GlTexture` when it is added) records the compressed name.
- `glCompressedTexSubImage*` must use the same name; any other is
  `GL_INVALID_OPERATION`. A sub-image must be block aligned as for any
  compressed format; the blocks are decoded into the stored texels.
- `glCopyTexSubImage*`, `glGenerateMipmap`, colour-renderability
  (`src/gl/framebuffer.rs`) and EGLImage export (`src/gl/egl.rs`) are refused:
  they would read or write texels that are not the compressed data.
- A level-0 respecify with another format, or `glTexStorage*` with a format
  that is not one of the six, clears `decoded_from`.
- `glTexStorage2D` and `glTexStorage3D` take all ten formats for 2D, cube map
  and 2D array textures (`immutable_format`) and lay out the storage
  `glCompressedTexImage*` makes: blocks for the native ones
  (`compressed_tex_storage`), the decode class for the six, with
  `decoded_from` set. `glCompressedTexSubImage*` fills it. A format the back
  end does not store is `GL_INVALID_ENUM`, as in `glCompressedTexImage*`;
  `report-es2` and ETC1 have no such storage
  (`tests/es3_texstorage_compressed.rs`).
- `TEXTURE_3D` stays `GL_INVALID_OPERATION`, in `glTexStorage3D` too (ES 3.0.6
  3.8.4 and 3.8.6; it is allowed only with extensions). 2D arrays decode each layer. Cube faces and levels decode per
  call. A PBO source needs nothing extra: the upload reads the bytes from the
  buffer as for the native formats and decodes them.
- Partial edge blocks (width or height not a multiple of 4) decode a whole
  block and keep the texels inside the level.

## 5. Format counts

`GL_NUM_COMPRESSED_TEXTURE_FORMATS` and `GL_COMPRESSED_TEXTURE_FORMATS` list
what the build stores (`stored_compressed_formats`):

- PowerVR and GC under ES 3.0: 11 (ETC1 plus the ten).
- The V3D: 11, since `V3D_SAMPLED_TEXFMTS` (`src/core/backend.rs`) holds the
  linear and sRGB ETC2 classes (before it a linear ETC2 upload was stored and
  its draw refused as "a texel format the V3D does not sample", and the sRGB
  pair was not stored).
- `report-es2`: 3 on every build (ETC1, `RGB8_ETC2`, `RGBA8_ETC2_EAC`),
  unchanged.
- Mali: the six are refused, so its count is what its mask allows.

The pins that move are in `src/gl/state.rs`, `tests/es3_caps.rs`,
`tests/gltest_case20_formats.rs`, `tests/vivante_imx8mp_limits.rs` and
`tests/es3_limits_v3d.rs`; they change in the commit that adds the names.

## 6. Native later (not done)

All three GPUs decode all ten in hardware. Going native replaces the decode
per back end and gives back the 4x/8x memory. These are follow-up issues:

- V3D: `etc2_row` (`src/v3d/texture.rs`, over the rows of
  `driver/src/v3d/v3d_tex.c`) already has all ten TMU rows, pinned by
  `tools/v3d/tex_check.c`; Mesa `v3dx_format_table.c:159-168`, so the rows
  of 333a19f7 can take the EAC and punch-through classes as they are. The
  four block classes the GL core has are in the mask and sampled natively.
  The other six need `GLES_TEXFMT_*` constants for R11, signed R11, RG11,
  signed RG11 and the sRGB punch-through (class 3, `ETC2_RGB_PT`, exists),
  their `etc2_of` arms, mask bits, and `compressed_format_info` entries
  (which would then leave `decoded_format`); the layout code
  (`layout_compressed`) is format-blind.
- PowerVR: Mesa `pvr_arch_formats.c:158-167`; `src/pvr/csbgen.rs` has the
  texstate constants 70-74 (`ROGUE_TEXSTATE_FORMAT_COMPRESSED_*`). The
  punch-through class needs only a mask bit.
- GC: Mesa `etnaviv_format.c:244-250`; `src/vivante/regs.rs`
  `GC_TEX_FORMAT_EXT_*` has the words. Punch-through needs a mask bit (the
  sRGB one through `SAMP_CTRL1.SRGB`); EAC needs new `gc_texfmt` arms.
- `GLES_TEXFMT_ETC2_RGB_PT` (class 3) is mapped by all three back ends
  (`etc2_of`, `src/vivante/texture.rs`, `src/pvr/backend.rs`) but is in no
  mask and has never run on a board.

## 7. The host dEQP, before and after (HOST-ONLY)

`tools/cts/host-deqp-run.sh --gpu=<gpu> --module=gles3` over the pinned
VK-GL-CTS `93bca01`, every filter run twice against one deqp build: **before** =
main tip `4ecefc7b`, **after** = this branch, the second call's `--compare`
against the first. Four filters: `etc2` and `eac` (each 216 `texture.wrap.*`
rows and 24 `texture.format.compressed.*` rows), `compressed` (the 350 rows whose
name carries `compressed` outside those: the 266 ASTC rows of
`texture.compressed.astc.*`, 44 `texture.format.compressed.*`, 34
`negative_api.texture`, 4 `state_query.integers.compressed_texture_formats_*`
and 2 `implementation_limits.*compressed_texture_formats*`), and
`texture.shadow` (432). `etc2`/`eac` overlap `compressed` in the
`texture.format.compressed.*` rows. `--gpu=vivante` is the GC7000UL library; its
two arms agree with PowerVR's status for status in every filter, so one row
covers both (the `texture.shadow` messages differ, below).

| GPU | filter | cases | before | after | moved |
|---|---|---:|---|---|---|
| V3D | `etc2` | 240 | Fail 80, NotSupported 160 | Fail 240 | 160 NotSupported→ran |
| V3D | `eac` | 240 | Fail 40, NotSupported 200 | Fail 240 | 200 NotSupported→ran |
| V3D | `compressed` | 350 | Pass 35, Fail 17, NotSupported 298 | Pass 40, Fail 44, NotSupported 266 | 32 NotSupported→ran, 5 Fail→Pass |
| V3D | `texture.shadow` | 432 | Fail 432 | Fail 432 | none |
| PowerVR, Vivante | `etc2` | 240 | Fail 160, NotSupported 80 | Fail 240 | 80 NotSupported→ran |
| PowerVR, Vivante | `eac` | 240 | Fail 80, NotSupported 160 | Fail 240 | 160 NotSupported→ran |
| PowerVR, Vivante | `compressed` | 350 | Pass 35, Fail 25, NotSupported 290 | Pass 40, Fail 44, NotSupported 266 | 24 NotSupported→ran, 5 Fail→Pass |
| PowerVR, Vivante | `texture.shadow` | 432 | Fail 432 | Fail 432 | none |

All 24 runs began every case the filter selected (`X of Y cases began` with
`X = Y`), every run's `aborted.txt` is empty (no chunk stopped early), no group
reported a crash or a case not executed, `cts-refusals.py` found no named
refusal on either arm, and no case moved Pass→Fail anywhere. The numbers come
from `summary.txt` and `failures.tsv` in the run directories under
`build/host-deqp/` and the `4ecefc7b` checkout's own `build/` tree (scratch,
never committed).

What the host shows:

- **A name that was in the list and a name that was not.** `glu::Texture2D`
  consults the context's compressed-format list before it issues any GL command
  (`framework/opengl/gluTexture.cpp:141`,
  `ContextInfo::isCompressedTextureFormatSupported`): a name missing from
  `GL_COMPRESSED_TEXTURE_FORMATS` makes the case dEQP `NotSupported` and it
  never reaches the draw. Before, the ETC2/EAC names in that list were
  `ETC2_RGB8` and `ETC2_RGBA8` on the V3D and those two plus `ETC2_SRGB8` and
  `ETC2_SRGB8_ALPHA8` on PowerVR and GC — which is the whole difference between
  the before arms' 80/40 and 160/80. After, all ten run on all three:
  160+200 skipped-to-run on the V3D, 80+160 on PowerVR and GC, summed over the
  two filters (they overlap, so read those as per-filter counts).
- **The V3D's list and its upload no longer disagree.** On the old V3D build the
  cases of exactly those two names failed with a pending `GL_INVALID_OPERATION`
  surfaced at the wrap test's state check (`es3fTextureWrapTests.cpp:371`,
  `GLU_EXPECT_NO_ERROR(gl.getError(), "Set texturing state")`) — 72 distinct
  wrap cases, 36 per name — and 4 at `es3fTextureFormatTests.cpp:1070`, while the
  same names' cases on PowerVR and GC failed only as picture verdicts. The list
  promised ETC2 to the V3D and its upload path refused it; with
  `V3D_SAMPLED_TEXFMTS` holding the four ETC2 classes neither signature appears
  in any after arm of any GPU (`failures.tsv` there carries no `glGetError()`
  line at all).
- **The count and the queries it feeds.** In `compressed`, the two
  `implementation_limits` rows and the four `state_query.integers` rows went from
  5 Fail and 1 Pass to 6 Pass on all three libraries. The old failures were `Got
  invalid integer value` ×2, `Got invalid float value` ×1 and `Requirement not
  satisfied` ×2: the list, its count and the queries did not agree. Those rows
  compare a query value rather than a picture, so on the host they are a real
  pass. The 34 `negative_api.texture` rows were 34 Pass in every arm of every
  GPU: the new names did not disturb the existing error paths.

What the host cannot show:

- **Whether a decoded texel is right.** Once a format is accepted, every failure
  left is a picture verdict: `Image verification failed` (dEQP's own blank-target
  check, 216 of the 240 in each after `etc2`/`eac` arm) or `Image comparison failed`
  (the 44 that remain in `compressed`). A black `glReadPixels` fails that check
  on the old build and the new one alike, so a `Fail` count going 40→240 says the
  case ran, not that the decode is wrong, and the `Pass` count of `etc2`/`eac`
  stays 0 on both arms. Nothing here separates a correct R16F decode from a wrong
  one — that is `tests/es3_etc2_eac.rs` against Mesa's outputs, and the boards.
- **The shadow compare.** `texture.shadow` is 432 cases, Fail in both arms of
  all three, 0 cases moved (`Image verification failed` on the V3D and
  PowerVR; on the GC7000UL library the cases never reach a draw, `Failed to
  compile shader program`: its selector refuses the shadow look-up,
  `src/shaderc/online/select.rs` "an ES 3.00 texture look-up (a shadow
  sampler, ...) is not selected yet", `docs/notes/gc-shadow-compare.md`). Packing a compare function
  into the V3D sampler record changes what the TMU does with a depth texture; on
  the host no TMU runs, so this is the clearest change in the commit the host
  cannot see at all. #320 (Pi 4) is its measurement.
- The cost of the CPU decode (the 4x/8x memory, the upload time), and anything
  about the PowerVR TPU or the GC TMU.

## What is not measured

No board has sampled a decoded texture. The host shows the decoder against
Mesa's outputs, the GL core's rules and the draw path on the interpreter or
the back end's host tests; whether the PowerVR TPU, the V3D TMU and the GC
sample R16F, RGBA16F and SRGB8_A8 at the tolerances above on silicon is the
boards' to show (#313 AM62P, #320 Pi 4, #316 i.MX8MP).

The host dEQP before/after runs (2026-11-14, `docs/es3/texture-host-repro.md`
7.1, HOST-ONLY) show the API side on the three GPUs: the 216 `texture.wrap`
and 24 `texture.format.compressed` cases of the six decoded formats (288 and
32 on the V3D, whose sRGB block pair was not stored before) move from
NotSupported to the black read-back's Fail, the V3D's 72 refused ETC2 draws
are gone, and the five `implementation_limits` and `state_query`
compressed-format cases pass. No picture verdict is in them.
