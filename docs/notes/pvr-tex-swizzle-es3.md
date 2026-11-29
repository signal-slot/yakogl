<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

# PowerVR texture swizzle: the 80 AM62P `texture.swizzle` fails are fixed

Cause T-SWIZZLE of `tools/cts/am62p-notpass-causes.py`. The ad2b5ed
whole-tree run (2026-10-14) left 80 Fail lines under
`dEQP-GLES3.functional.texture.swizzle.*`, and the cause was marked 'open'
("sampler swizzle state; not format-bound").

**Verdict: fixed by 2df189df ("pvr: texture swizzle composed into the
texture state", 2026-11-11). All 83 mustpass cases pass on the board at
b25997e4 and on the host at origin/main 1b6ee0fb. No cause is left.**

At ad2b5ed the swizzle never reached the texture state. The GL core did
not hand it to the back end. It does now: `GlesTextureBind::swizzle`,
docs/es3-cts-failures.md RC18. The PowerVR did not apply it either. Since
2df189df, `compose_tex_swizzle` in `src/pvr/backend.rs` composes
`GL_TEXTURE_SWIZZLE_*` with the format's own swizzle into
TEXSTATE_IMAGE_WORD0 swiz0..3.

## 1. What the cases do (dEQP source)

The source is `modules/gles3/functional/es3fTextureSwizzleTests.cpp` in
VK-GL-CTS at 93bca01, fetched as tools/cts/README.md describes.

- Each case builds a 2D texture of up to 128x128 with level 0 only. The
  level holds a component gradient. The texture uses NEAREST and
  CLAMP_TO_EDGE and sets `GL_TEXTURE_SWIZZLE_{R,G,B,A}`. The case draws
  one `texture()` quad in GLSL ES 3.00 and reads it back with
  `glReadPixels`.
- The reference is `sampleTexture` into RGBA8, which gives the
  base-format vector of ES 3.0.6 table 3.24. For example, GL_ALPHA gives
  (0,0,0,A) and GL_LUMINANCE gives (L,L,L,1). The reference then applies
  the swizzle, with GL_ZERO = 0 and GL_ONE = 255.
- `single_channel` (20 cases) uses GL_RGBA8. For each channel r, g, b and
  a, it tests each of red, green, blue, alpha, zero and one, except the
  channel's own default.
- `multi_channel` (63 cases) is 7 formats x 9 swizzle sets. The formats
  are alpha, luminance and luminance_alpha (unsized, GL_UNSIGNED_BYTE), and
  red (R8), rg (RG8), rgb (RGB8) and rgba (RGBA8). The swizzle sets are
  all_red, all_green, all_blue, all_alpha, all_zero, all_one, bgra, abgr
  and one_one_red_green.

## 2. Groups and results

| group | mustpass | AM62P Fail at ad2b5ed | AM62P at b25997e4 | host at 1b6ee0fb |
|---|---:|---:|---|---|
| single_channel.{r,g,b,a}_* | 20 | 20 | pass | pass |
| multi_channel.alpha_* | 9 | 8 (bgra passed) | pass | pass |
| multi_channel.luminance_* | 9 | 8 (bgra passed) | pass | pass |
| multi_channel.luminance_alpha_* | 9 | 8 (bgra passed) | pass | pass |
| multi_channel.{red,rg,rgb,rgba}_* | 36 | 36 | pass | pass |
| **total** | **83** | **80** | **83 pass** | **83 pass** |

At ad2b5ed three cases passed: the `*_bgra` cases of alpha, luminance and
luminance_alpha. In those three the swizzle does not change the picture.

## 3. Evidence

### 3.1 Board

Tree row 40 of `tools/cts/am62p-gles3-tree.txt` (img41: texture
specification, swizzle, units and vertex) was run on 2026-11-28 from
images built at b25997e4, which contains 2df189df. That run was commit
0ddd88e3d, "cts: am62p dEQP-GLES3 rows 39-45 on b25997e4". Its move list
gives "Fail -> Pass ... texture.swizzle 80 (multi 60, single 20)".
`docs/es3/am62p-gles3-notpass.tsv` now has no `texture.swizzle` line.

That image stopped early, on a ResourceError in
`texture.units.all_units.only_cube.1`. The swizzle cases come before
`texture.units` in the image, so they all ran. The 174 NoResult lines of
that row are all `texture.vertex.*`.

### 3.2 Host at origin/main 1b6ee0fb

```text
cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online \
  --test es3_pvr_swizzle --test es3_tex_filtering
```

- `tests/es3_pvr_swizzle.rs`: 5 passed. It covers the descriptor's
  swiz0..3 for the identity, a permutation, ZERO and ONE, and the A8 and
  L8 composition with the format's own swizzle.
- `tests/es3_tex_filtering.rs`: 7 passed. It checks that the GL core's bind
  carries `GL_TEXTURE_SWIZZLE_*` for every 8-bit format. The values come
  from the texture and not from a sampler object, and they also reach the
  upload hook.

On 2026-11-28 a scratch host test (not committed) ran dEQP's GL calls for
all 83 cases at 630fcdfac. It joined the GL core's recorded
`GlesTextureBind` to `yakogl::pvr::backend::texture_descriptor`, decoded
the TEXSTATE_IMAGE_WORD0 texformat and swiz0..3, and evaluated them on the
stored texel against dEQP's reference. Result: 83 passed, 0 failed. Nothing
under `src/pvr/`, `src/gl/` or `driver/src/pvr/` changed between 630fcdfac
and 1b6ee0fb. The paths it showed:

| dEQP format | GL core store | TPU texformat | format swizzle (the bind's is applied on top) |
|---|---|---|---|
| alpha | A8 | U8 | ZERO, ZERO, ZERO, R |
| luminance | L8 | U8 | R, R, R, ONE |
| luminance_alpha | LA8 | U8U8 | R, R, R, G |
| red, rg, rgb, rgba | RGBA8 (missing channels 0, alpha 0xff) | U8U8U8U8 | identity |

## 4. If a swizzle Fail comes back

Look first at these places:

- `compose_tex_swizzle` and its call in `build_tex_desc_lod`
  (src/pvr/backend.rs), and `TEXF_A8` / `TEXF_L8` / `TEXF_LA8`.
- The native cube and native 3D branches after that call, which must not
  overwrite `fmt.swiz`.
- The GL core's `GlesTextureBind::swizzle` fill (src/gl, RC18).

## 5. Rule row for `tools/cts/am62p-notpass-causes.py`

The row matches no line of the current TSV. If the row is kept, its state
becomes known:

```python
    ("T-SWIZZLE", {F}, r"^texture\.swizzle\.", None, "known",
     "docs/notes/pvr-tex-swizzle-es3.md", "swizzle not in the texture state at ad2b5ed; fixed by 2df189df (board 83/83 at b25997e4)"),
```
