<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: the 80 dEQP-GLES3 `texture.swizzle` fails (cause T-SWIZZLE)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`, `ad2b5ed`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

The AM62P `texture.swizzle` fails (T-SWIZZLE): the 80 lines of `ad2b5ed` are
fixed at the tip; 83 of 83 cases are expected to pass.

Plan #400, item `cause-swizzle`. Investigation only: no file under `src/`,
`tests/` or `tools/` changed, and nothing ran on a board. Checked at
origin/main `e382b06b35cc` (2026-11-29); the 83-case host run of section 4.1
was made at `7183f6713b44` (2026-11-28), and no file under `src/gl/`,
`src/pvr/` or `src/core/backend.rs` differs between the two commits.

**Verdict: fixed.** All 83 mustpass cases of
`dEQP-GLES3.functional.texture.swizzle.*` are expected to pass at the tip.
No group has a remaining cause, so this note proposes no fix.

## 1. The cases

`es3fTextureSwizzleTests.cpp` at VK-GL-CTS `93bca01` (the commit
`tools/cts/deps.toml` pins). One case class, `Texture2DSwizzleCase`
(`:83-241`): a 2D texture of at most 128x128, one level, filled with
`fillWithComponentGradients`, NEAREST, CLAMP_TO_EDGE,
`GL_TEXTURE_SWIZZLE_R/G/B/A` set with `glTexParameteri`, one quad drawn with
a `sampler2D` program and read back. The reference is tcu's sample of the
texture into an RGBA8 surface, then the swizzle applied per pixel (`:35-81`,
ONE is 255, ZERO is 0), compared with the target's colour threshold plus 1.

| group | cases | texture | swizzles |
|---|---:|---|---|
| `single_channel.{r,g,b,a}_*` | 20 | GL_RGBA8 | one of R, G, B, A set to each of red, green, blue, alpha, zero, one except its own (4 x 5); the other three stay default |
| `multi_channel.alpha_*` | 9 | GL_ALPHA / UNSIGNED_BYTE | all_red, all_green, all_blue, all_alpha, all_zero, all_one, bgra, abgr, one_one_red_green |
| `multi_channel.luminance_*` | 9 | GL_LUMINANCE | the same nine |
| `multi_channel.luminance_alpha_*` | 9 | GL_LUMINANCE_ALPHA | the same nine |
| `multi_channel.red_*` | 9 | GL_R8 | the same nine |
| `multi_channel.rg_*` | 9 | GL_RG8 | the same nine |
| `multi_channel.rgb_*` | 9 | GL_RGB8 | the same nine |
| `multi_channel.rgba_*` | 9 | GL_RGBA8 | the same nine |
| **total** | **83** | | |

(`tools/cts/gles3-mustpass.txt` has 115 names containing `texture.swizzle`;
the other 32 are `state_query.texture.*_texture_swizzle_*`, not this group.)

## 2. What failed at ad2b5ed, and why

The whole-tree run of `ad2b5ed` (2026-10-13/14) gave 80 Fail ("Image
comparison failed") and 3 Pass. The three that passed were
`multi_channel.alpha_bgra`, `multi_channel.luminance_bgra` and
`multi_channel.luminance_alpha_bgra`.

That split is exactly "the swizzle is ignored": applying dEQP's reference
rule (section 1) to each of the 83 cases, the swizzled reference equals the
unswizzled one in those three cases and in no other (bgra swaps red and
blue, which are equal in (0,0,0,A), (L,L,L,1) and (L,L,L,A); recomputed
at `e382b06b35cc`, and none of the three names is among the 80 Fail lines of
the TSV before `0ddd88e3`). So the one
cause of all 80 was that `GL_TEXTURE_SWIZZLE_*` did not reach the PowerVR
texture state: `build_tex_desc` packed `TEXSTATE_IMAGE_WORD0.swiz0..3` from
the texel format alone. The cause is not format-bound, as
`docs/es3/texture-failure-map.md` 2.1 already said.

## 3. The fix that landed

`2df189df` ("pvr: texture swizzle composed into the texture state",
2026-11-11), not an ancestor of the ad2b5ed run, an ancestor of `b25997e4`
and of the tip:

- `src/gl/draw.rs` `bind_swizzle` (`:858`) turns the texture's
  `GL_TEXTURE_SWIZZLE_*` into `GlesTextureBind::swizzle`
  (`GLES_SWIZZLE_SAME` for a component that reads its own channel); both
  bind builders fill it (`:847`, `:5239`). The swizzle is the texture's, not
  a sampler object's (ES 3.0.6 3.8.2).
- `src/pvr/backend.rs` `compose_tex_swizzle` (`:6860`), called once for
  every format arm of `build_tex_desc_lod` (`:7009`): component k of the
  descriptor's `swiz` is the format's own `swiz` entry of the channel the
  bind names (`backend::swizzle_source`, `src/core/backend.rs:1164`), or the
  TPU's `SRC_ZERO` / `SRC_ONE`. This is how Mesa composes a view's swizzle
  with the format's (`pvr_get_hw_swizzle`).
- The formats of section 1 on the PowerVR: GL_RGBA8, GL_RGB8, GL_RG8 and
  GL_R8 are stored as RGBA8 texels with absent channels written (0, 0, 1) by
  the GL core (`TEXF_RGBA8`, identity swizzle); GL_LUMINANCE, GL_ALPHA and
  GL_LUMINANCE_ALPHA are the narrow `TEXF_L8` (R,R,R,ONE), `TEXF_A8`
  (ZERO,ZERO,ZERO,R) and `TEXF_LA8` (R,R,R,G) (`src/pvr/backend.rs:1382-1384`).
  Composing through the format's swizzle is what makes, for example,
  `alpha_all_alpha` read texel channel 0 four times and `luminance_all_alpha`
  read ONE four times.

## 4. Evidence at the tip

### 4.1 Host, origin/main `e382b06b35cc` and `7183f6713b44`

HOST-ONLY. The host does not execute the TPU; these check the state words
the PowerVR draw binds and model the NEAREST fetch from them.

- `tests/es3_pvr_swizzle.rs` (feature set
  `host-test,gpu-powervr,shaderc-online`) at `e382b06b35cc`: 5 passed, 0
  failed. It pins the
  identity, a permutation, ZERO/ONE and the composition for A8 and L8 on
  `pvr::backend::texture_descriptor`.
- A scratch test (not committed; built on the stand-in back end of
  `tests/pvr_texsize_base_level.rs`), run at `7183f6713b44` and not run
  again at `e382b06b35cc` (the code it goes through, `src/gl/`, `src/pvr/`
  and `src/core/backend.rs`, is byte-identical at both), ran each of the 83 cases
  through the GL API: `glTexImage2D` with the case's internal format, format and type on an
  8x8 texture whose four source channels differ in every texel and are never
  0 or 255, the case's filters, wraps and four swizzle parameters, one quad
  with a `sampler2D` program. From the bind the draw handed the back end it
  built `texture_descriptor`, checked the bind's texel format (RGBA8, L8, A8,
  LA8) and `TEXTYPE` STRIDE, and for every texel read the texture's own
  memory at the descriptor's `texaddr` and stride, applied `swiz0..3`
  (channel n is byte n of the texel, `SRC_ONE` 255, `SRC_ZERO` 0; a `swiz`
  naming a channel the texel does not have is an error) and compared with
  dEQP's reference rule, exactly.

| group | cases | host verdict at `7183f6713b44` |
|---|---:|---|
| `single_channel.*` (RGBA8) | 20 | 20 pass |
| `multi_channel.alpha_*` | 9 | 9 pass |
| `multi_channel.luminance_*` | 9 | 9 pass |
| `multi_channel.luminance_alpha_*` | 9 | 9 pass |
| `multi_channel.red_*` | 9 | 9 pass |
| `multi_channel.rg_*` | 9 | 9 pass |
| `multi_channel.rgb_*` | 9 | 9 pass |
| `multi_channel.rgba_*` | 9 | 9 pass |
| **total** | **83** | **83 pass, 0 fail** |

What the host model does not prove: that the TPU reads `swiz0..3` and the
U8 / U8U8 channel order as `texstate.xml` says. The board result below does.

### 4.2 Board, build `b25997e4`

`2116aee8e:docs/es3/am62p-gles3-notpass.tsv` has no `texture.swizzle` line.
The group is in row 40 of `tools/cts/am62p-gles3-tree.txt`
(`texture.specification.*,texture.swizzle.*,texture.units.*,texture.vertex.*`),
which the session of 2026-11-28 ran on the Verdin AM62P from a `b25997e4`
build (commit `0ddd88e3`, "cts: am62p dEQP-GLES3 rows 39-45 on b25997e4").
That commit removed all 80 swizzle Fail lines; no NoResult line replaced
them (the row's 174 cases without a result begin at
`texture.units.all_units.only_cube.1`, after the swizzle group). So the 83
cases passed on the board at `b25997e4`.

Between `b25997e4` and the tip, no commit changes `compose_tex_swizzle`,
its call or `bind_swizzle` (`git diff b25997e4 e382b06b35cc` shows none of
the three); `tests/es3_pvr_swizzle.rs` of 4.1 was run at the tip.

## 5. Remaining cause and proposed fix

None for this group. Follow-ups outside this note's files:

- `tools/cts/am62p-notpass-causes.py`: the T-SWIZZLE rule matches no line of
  the current TSV. It is now `known` with the document
  `docs/notes/pvr-tex-swizzle-es3.md (fixed by 2df189df)`, as K2's rule is,
  so a regression would be sorted under a documented cause.
  `docs/es3/texture-failure-map.md` points its swizzle row and open item 6
  here.
- Not covered by dEQP's group and not checked here: a swizzle on the other
  PowerVR texture kinds (cube, 2D array, 3D slice grid and native 3D,
  integer and float classes, a depth texture). `compose_tex_swizzle` runs
  for every format arm before the kind-specific words are packed, so the
  same composition applies; only the 2D arm has a GL-level check.
