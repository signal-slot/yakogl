<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# dEQP-GLES3 `texture.filtering.*` and `texture.swizzle.*`: host reproduction, causes, GL-core fixes

Plan #19, item `int-rt-pvr`. The two groups run on the host against the
three GPU libraries (the in-process compiler, the Linux OSAL that executes
nothing), every failing case put to a cause with its code site, the GL-core
causes fixed (`src/core/backend.rs`, `src/gl/draw.rs`, `src/gl/es3.rs`; the
tests in `tests/es3_tex_filtering.rs`), the rest listed for the items that
own them. Integration tip `70142d35`, VK-GL-CTS `93bca01`, 2026-10-22.
**Refreshed at `26d1c4a2` (2026-11-15, section 1), and at `e72ae815`
(2026-11-20, plan #388 item `inv-sglr`, section 7's
`sglrGLContext.cpp:863` rows; the swizzle rows of sections 3, 5 and 7 at
`2df189df`); sections 1a and 3's V3D rows are the state at `70142d35`.**

## 0. What the host can show, and what it cannot

`tools/cts/host-deqp-run.sh` links a library whose kicks are never
executed: every `glReadPixels` reads black. So a **render verdict from the
host is meaningless** (the script says so in its header) and only these are
real: whether a case begins, its compile and link outcome, any GL error it
hits, a crash or a lost chunk, and the `NotSupported` verdicts dEQP gives
before it draws. Both groups here are picture comparisons, so the host can
rule causes *out* (no refusal, no API error, no crash on any GPU) but cannot
show a wrong picture turning right. What it does show after the fix is the
binding the back end receives, which `tests/es3_tex_filtering.rs` pins.

Per-case board data: the AM62P (PowerVR) run of build `ad2b5ed`
(2026-10-13/14, `381b0f09e:docs/es3/am62p-gles3-notpass.tsv`). The Pi 4 list
(`381b0f09e:docs/es3/pi4-gles3-fails.tsv`) holds images A1, D1 and FB1-FB3 only, none
of the texture group; the i.MX8MP has no dEQP-GLES3 run. So the GC7000 and
V3D rows below come from reading the back ends, not from a board.

## 1. The host runs at 26d1c4a2 (HOST-ONLY)

Plan #364, item `texture-repro`. A detached worktree of `26d1c4a2`;
VK-GL-CTS `93bca01` with `tools/cts/cts-yakogl-target.patch`; one run per
group and GPU, `MODULE=gles3 GPU=<gpu> tools/cts/host-deqp-run.sh
dEQP-GLES3.functional.texture.filtering.` (and `.swizzle.`). Every case began
on every GPU (540 of 540, 83 of 83), no crash, no lost chunk. **HOST-ONLY:
the read-back is black, so a picture verdict is not a result.** Only the API,
compile and refusal outcomes count.

| GPU | group | cases | began | Fail "Image verification/comparison failed" | Pass (black = black) | NotSupported | compile refused | upload refused | draw refused / OOM | crash |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| PowerVR | filtering | 540 | 540 | 492 | 0 | 48 | 0 | 0 | 0 | 0 |
| PowerVR | swizzle | 83 | 83 | 70 | 13 | 0 | 0 | 0 | 0 | 0 |
| GC7000 (vivante) | filtering | 540 | 540 | 492 | 0 | 48 | 0 | 0 | 0 | 0 |
| GC7000 (vivante) | swizzle | 83 | 83 | 70 | 13 | 0 | 0 | 0 | 0 | 0 |
| V3D | filtering | 540 | 540 | 492 | 0 | 48 | 0 | 0 | 0 | 0 |
| V3D | swizzle | 83 | 83 | 70 | 13 | 0 | 0 | 0 | 0 | 0 |

The three GPUs give the same table, case for case. Per subgroup
(`Fail` / `NotSupported`, all three GPUs): filtering.2d.combinations 23 / 0,
2d.formats 66 / 12, 2d.sizes 28 / 0, 2d_array.combinations 36 / 0,
2d_array.formats 60 / 12, 2d_array.sizes 26 / 0, 3d.combinations 56 / 0,
3d.formats 59 / 12, 3d.sizes 26 / 0, cube.combinations 18 / 0,
cube.formats 66 / 12, cube.no_edges_visible 2 / 0, cube.sizes 26 / 0;
swizzle.single_channel 20 fail, swizzle.multi_channel 50 fail and 13
"pass" (the same 13 cases as before: the `*_all_zero`
of the seven formats, `alpha_all_{red,green,blue}`, `red_all_{green,blue}`,
`rg_all_blue`, black equals the black reference, not passes of the swizzle).

The 48 `NotSupported` are `GL_EXT_texture_sRGB_R8` (24) and `_RG8` (24), the
optional extensions the library does not advertise (the same as on the AM62P;
not a failure). Every other row is `Image verification failed` (filtering) or
`Image comparison failed` (swizzle): the host's normal answer.

**What changed since `70142d35` (section 1a):** the V3D library no longer
refuses anything in these groups. The 227 compile refusals (`sampler2DArray`
and `sampler3D`), the 72 upload refusals (`r11f_g11f_b10f`, `rgb9_e5`,
`rgba8_snorm`) and the 24 `GL_OUT_OF_MEMORY` draws (`rgba16f_*`, and the
`srgb8_alpha8_*` `v3d_tex_pack_state` refusal) are all gone. **The V3D
out-of-memory rows do not appear at `26d1c4a2`** (0 of 24), so there is no new
unowned V3D out-of-memory cause from these groups; the earlier ones were the
`formats-v3d` and v3d-qpu-array-3d items' to fix and are fixed. The host
cannot say the pictures are right.

Classes and owners at `26d1c4a2` (every class the host shows has a cause):

| class | count per GPU | cause or owner |
|---|---|---|
| NotSupported `GL_EXT_texture_sRGB_R8/RG8` | 48 (filtering) | an optional extension, not claimed; not a failure (`src/gl/state.rs` extension string) |
| API error, compile, link, upload, draw refusal, crash, out of memory | 0 | none to own: nothing refused |
| picture Fail, filtering | 492 | black read-back, not a result; the board's to judge. The causes recorded in section 3 (PowerVR 2D array and 3D, RC6 and RC15, board data) are board-only and unchanged by this run |
| picture Fail, swizzle | 70 | black read-back; the GL core delivers `GlesTextureBind::swizzle` (section 4, `tests/es3_tex_filtering.rs`); the V3D and, since `2df189df`, the PowerVR apply it (section 5); whether the pictures are right is the board's to show |
| swizzle black-on-black "Pass" | 13 | not passes (section 2's three board passes are the only real ones) |

`tests/es3_tex_filtering.rs`, run unchanged at this checkout with
`cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online
--test es3_tex_filtering`: 7 passed, 0 failed.

## 1a. The host runs at 70142d35, before and after (superseded by section 1)


Six runs per tree: `texture.filtering.` (540 cases) and `texture.swizzle.`
(83) on each GPU's library. "Before" is a clean copy of `70142d35` (the
working tree with this branch's files put back from HEAD), "after" is this
branch. Every case began on every GPU; no crash. HOST-ONLY throughout.

| GPU | group | cases | began | picture Fail | "Pass" | NotSupported | compile refused | upload refused | draw refused (ResourceError) | before = after |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| PowerVR | filtering | 540 | 540 | 492 | 0 | 48 | 0 | 0 | 0 | yes |
| PowerVR | swizzle | 83 | 83 | 70 | 13 | 0 | 0 | 0 | 0 | yes |
| GC7000 | filtering | 540 | 540 | 492 | 0 | 48 | 0 | 0 | 0 | yes |
| GC7000 | swizzle | 83 | 83 | 70 | 13 | 0 | 0 | 0 | 0 | yes |
| V3D | filtering | 540 | 540 | 169 | 0 | 48 | 227 | 72 | 24 | yes |
| V3D | swizzle | 83 | 83 | 70 | 13 | 0 | 0 | 0 | 0 | yes |

"Picture Fail" is "Image verification failed" / "Image comparison failed"
against a black picture: not a verdict, and the same before and after, which
is the expected answer of a harness that renders nothing. The 48
`NotSupported` are the 12 `srgb_r8_*` and `srgb_rg8_*` cases of each of
the four `formats` subgroups: `GL_EXT_texture_sRGB_R8` / `_RG8` are not
advertised (the AM62P says the same, 24 of them in the mustpass). The 13
swizzle "passes" are the cases whose reference picture is black too
(`*_all_zero` of the seven formats, `alpha_all_{red,green,blue}`,
`red_all_{green,blue}`, `rg_all_blue`): a black result equals a black
reference. They are not passes of the swizzle.

The V3D library is the one GPU where the host shows real causes in
`filtering`, all three in `formats` or in the array and 3D targets:

- 227 "Failed to compile shader program": the V3D code generator refuses
  `Program(NotYet("a texture look-up other than 2D or cube"))` for every
  `sampler2DArray` and `sampler3D` program -- all of `2d_array` (104: 36
  combinations, 42 formats, 26 sizes) and `3d` (123: 56, 41, 26). (Since
  item v3d-qpu-array-3d the compiler selects both; the shadow, `textureGrad`,
  `texelFetch` and offset refusals went with items v3d-qpu-fetch-offset,
  v3d-qpu-grad and pi4-results. The figures above are the state at
  `70142d35`; the Pi 4 rerun measures the new state.)
- 72 "Texture upload failed: GL_INVALID_OPERATION": `r11f_g11f_b10f`,
  `rgb9_e5` and `rgba8_snorm`, six filters each, on all four targets. The
  GL core refuses a sized format none of whose storage classes the back end
  samples (`src/gl/es3_formats.rs` `storage_in`, the sized-formats design);
  the V3D samples RGBA8, SRGB8_ALPHA8, L8, A8, LA8 and R32F only.
- 24 `ResourceError` (`GL_OUT_OF_MEMORY` at the draw, which ends dEQP's
  process; the chunk went on in a second one): `rgba16f_*` (6 of `2d`, 6 of
  `cube`: "draw refused: a texture format other than RGBA8, SRGB8_ALPHA8,
  L8, A8, LA8 and R32F (RGB565, half float, ETC2) is not sampled yet") and
  `srgb8_alpha8_*` (6 + 6: "draw refused: the texture state does not fit
  its record (v3d_tex_pack_state refused a field)" -- a 64x64 sRGB chain
  the V3D back end says it samples but whose texture shader state its
  packer refuses; a V3D defect worth a look before the Pi 4 rerun).

Host figures per subgroup on the PowerVR and GC7000 libraries, either tree
(`Fail` / `NotSupported`): filtering.2d 117 / 12, 2d_array 122 / 12, 3d
141 / 12, cube 124 / 12 (combinations 23, 36, 56, 18; formats 66, 60, 59,
66; sizes 28, 26, 26, 26; cube.no_edges_visible 2); swizzle.single_channel
20 / 0, multi_channel 50 / 0 (13 "pass"). On the V3D library the same
totals split as above (2d: 54 picture, 18 upload, 12 draw; cube: the same;
2d_array: 60 compile, 18 upload; 3d: 123 compile, 18 upload).

## 2. The board figures these cases have (AM62P `ad2b5ed`)

From `381b0f09e:docs/es3/am62p-gles3-notpass.tsv` against
`tools/cts/gles3-mustpass.txt`; "pass" is a mustpass case absent from the
not-pass list.

| subgroup | cases | pass | fail | NoResult | NotSupported |
|---|---:|---:|---:|---:|---:|
| filtering.2d (formats, sizes, combinations) | 129 | 117 | 0 | 0 | 12 |
| filtering.cube (formats, sizes, combinations, no_edges_visible) | 124 | 112 | 0 | 0 | 12 |
| filtering.2d_array.combinations | 36 | 7 | 29 | 0 | 0 |
| filtering.2d_array.formats | 72 | 0 | 60 | 0 | 12 |
| filtering.2d_array.sizes | 26 | 0 | 26 | 0 | 0 |
| filtering.3d.combinations | 56 | 3 | 53 | 0 | 0 |
| filtering.3d.formats | 71 | 0 | 54 | 7 | 10 |
| filtering.3d.sizes | 26 | 0 | 22 | 4 | 0 |
| swizzle.single_channel | 20 | 0 | 20 | 0 | 0 |
| swizzle.multi_channel | 63 | 3 | 60 | 0 | 0 |

The passes tell the cause as much as the failures do. The three 3D
combinations that pass are `linear_linear_`, `linear_nearest_` and
`nearest_linear_clamp_clamp_clamp`: no mipmap and every axis clamped. The
three swizzle passes are `alpha_bgra`, `luminance_bgra`,
`luminance_alpha_bgra`: a swizzle that leaves the picture of (0, 0, 0, a)
or (l, l, l, 1) unchanged, so a swizzle that is never applied passes them.
The eleven `NoResult` are every `*_linear_mipmap_linear` 3D case of its
image after the first two: dEQP's check of a wrong trilinear picture takes
minutes per case and the image's 600 s window runs out
(`docs/notes/pvr-3d-mipmap-hang.md`); they are failures of the same cause.

## 3. Every failing case put to a cause

*Counts and the V3D rows are as of `70142d35`; at `26d1c4a2` the V3D rows'
host refusals are gone (section 1). The board-only causes stand until a board
run.*

Columns: the count is the AM62P figure where there is one (the host figure
is the same on every GPU and says nothing more); "code site" names the line
that decides; "fix or owner" says what this branch did or which item takes
it. The four causes are **GL core** (fixed here), **back end** (sampler
state the hardware has and the back end does not fill in), **shader
compiler** (a look-up the compiler emulates) and **not reproduced** (no
failure on a board, a black picture on the host).

| subgroup | GPU | count | cause | code site | fix or owner |
|---|---|---:|---|---|---|
| swizzle.single_channel, swizzle.multi_channel | all | 83 (AM62P: 80 fail, 3 pass) | **GL core**: `GL_TEXTURE_SWIZZLE_*` is stored and read back but `GlesTextureBind` had no field for it, so no draw ever handed it to a back end | `src/gl/texture.rs` `tex_parameter` (stored, with the comment "stored and read back, not applied"); `src/gl/draw.rs` texture-binding loop and `texture_bind_2d` (bind built without it); `src/core/backend.rs` `GlesTextureBind` | **fixed**: `GlesTextureBind::swizzle` (section 4) |
| swizzle.* | PowerVR | 83 | **back end**: IMAGE_WORD0's `swiz0..3` came from the texel format alone (`TexFormat`), never from the texture state | composed on the host at `2df189df`: `src/pvr/backend.rs` `compose_tex_swizzle` (line 6155, called in `build_tex_desc` at 6268), written by `tex_image_word0` (1324) | **built, host only**: the bind's `GL_TEXTURE_SWIZZLE_*` composed with the format's own table through `swizzle_source` (ZERO and ONE straight to `SWIZ_ZERO` / `SWIZ_ONE`), as Mesa does (`pvr_arch_image.c:189-191` `util_format_compose_swizzles`, `pvr_arch_tex_state.c:40-64` `pvr_get_hw_swizzle`); pinned by `tests/es3_pvr_swizzle.rs`; the 80 board rows wait for the AM62P rerun to be re-measured |
| swizzle.* | GC7000 | 83 (no board run) | **back end**: the descriptor's `TEXDESC_SWIZZLE_{R,G,B,A}` are the format's (luminance, `no_alpha`) only | `src/vivante/texture.rs` lines 202-205 | `formats-gc` (ready) or a GC7000 item: `swizzle_source(k, b.swizzle[k])` through the format's table, as Mesa `etnaviv_format.c:347` `get_texture_swiz` (the view swizzle with the R8-as-L8 and DXT1 fix-ups) |
| swizzle.* | V3D | 83 (no board run) | **back end** (the V3D composes both since `18027de1`; this row is the state before it): the texture shader state's swizzle is `tmu_format`'s (the format's, `depth_luminance`, `bgra`) only | `src/v3d/texture.rs` `tmu_format` (146-183), `state` (229-240) | `formats-v3d` (running) or a V3D item: compose with `b.swizzle` as Mesa `v3dx_state.c:1059-1073` (`v3d_create_sampler_view`, `util_format_compose_swizzles(fmt_swizzle, view_swizzle)`) |
| filtering.3d.* (all three subgroups) | all | 153 | **GL core**: `GL_TEXTURE_WRAP_R` (and a sampler object's) stored and read back, never in the bind: every back end wraps the third axis however it likes | `src/gl/texture.rs` `tex_parameter` (stored); `src/gl/es3.rs` `sampler_state` (S and T only); `src/gl/draw.rs` binding loop | **fixed**: `GlesTextureBind::wrap_r`, `sampler_state` returns wrap R (section 4) |
| filtering.3d.sizes, .combinations, .formats | PowerVR | AM62P 22 + 4 NoResult, 53 (3 pass), 54 + 7 NoResult (10 n/s) | **shader compiler**: a `sampler3D` look-up goes through the slice grid the GL core keeps a 3D texture in: `vol_uv` clamps s and t inside the slice's cell (`Fmax`/`Fmin` of the half-texel bounds, so REPEAT and MIRRORED_REPEAT on S and T never happen), z is clamped to [0, layers - 1] (no wrap R), the two taps mix slices, and an explicit LOD samples level 0 while a mipmap filter has one level to sample. So `sizes.4x8x8_nearest` (REPEAT, coordinates outside [0, 1]) fails on a power-of-two RGBA8 texture, and only the clamp-everything non-mipmap combinations pass. The sampler word's `addrmode_w` is CLAMP_TO_EDGE by construction | `src/shaderc/online/powervr/select.rs` `ir::Op::Tex { dim: D3 }` (about line 1012-1075), `vol_uv` (2785-2820); `src/gl/texture.rs` `texture_alloc_storage_3d` (the grid is one level to the back end, levels 1.. kept after it); `src/pvr/backend.rs` `build_tex_desc` `addrmode_w` (about 4754) | `pvr-3d` (RC15 in `docs/es3-cts-failures.md`): the TPU's own 3D type as Mesa pvr does it (3D twiddled layout, the full chain, `addrmode_w` from `b.wrap_r`). The 11 NoResult are the same cause plus dEQP's verification time (`docs/notes/pvr-3d-mipmap-hang.md`) |
| filtering.3d.* | GC7000 | 153 (no board run) | **back end**: the sampler's W wrap is copied from the S wrap (`samp_wwrap(uwrap)`); the 3D image itself is native (`volume`, the stacked layout) | `src/vivante/texture.rs` line 388 | `formats-gc` or a GC7000 item: `samp_wwrap(gc_wrap(b.wrap_r, depth <= 1))`, as Mesa `etnaviv_texture_desc.c:108` `SAMP_CTRL0_WWRAP(ss->wrap_r)` |
| filtering.3d.combinations, .sizes, .formats (all but the 18 below) | V3D | 123 (host: compile refused) | **shader compiler** (at `70142d35`): the V3D code generator refused every `sampler3D` program, `NotYet("a texture look-up other than 2D or cube")`; behind it the back end refused the binding too ("a 2D array or 3D texture is not sampled yet") and its sampler packet's `wrap_r` was a constant REPEAT. Done since: the 3D look-up, its layout and `wrap_r` (items v3d-qpu-array-3d, v3d-tex-3d-array, v3d-tex-swizzle); no board figure yet | `src/shaderc/online/v3d/` (the look-up selection); `src/v3d/texture.rs` | the Pi 4 rerun |
| filtering.{2d,cube,2d_array,3d}.formats: `r11f_g11f_b10f_*`, `rgb9_e5_*`, `rgba8_snorm_*` | V3D | 72 (host: upload refused, GL_INVALID_OPERATION) | **back end capability** (the GL core refuses by name, as `docs/es3/sized-formats.md` designs it): the V3D samples none of the storage classes of these three formats | `src/gl/es3_formats.rs` `storage_in`; `src/v3d/texture.rs` `refusal_for` (the format list) | `formats-v3d` (running): the TMU's R11F_G11F_B10F, RGB9_E5 and RGBA8_SNORM types (`docs/es3/backend-caps.md` 1.1) |
| filtering.{2d,cube}.formats: `rgba16f_*` | V3D | 12 (host: draw refused, GL_OUT_OF_MEMORY, a ResourceError) | **back end capability**: the upload is taken (RGBA16F is an original-table format) and the draw refused, "a texture format other than RGBA8, SRGB8_ALPHA8, L8, A8, LA8 and R32F ... is not sampled yet" | `src/v3d/texture.rs` `refusal_for` | `formats-v3d` |
| filtering.{2d,cube}.formats: `srgb8_alpha8_*` | V3D | 12 (host: draw refused, GL_OUT_OF_MEMORY) | **back end defect**: "the texture state does not fit its record (v3d_tex_pack_state refused a field)" for a 64x64 SRGB8_ALPHA8 chain, a format the back end lists as sampled | `src/v3d/texture.rs` `state`, `src/v3d/backend.rs` (the `v3d_tex_pack_state` call) | a V3D item (`formats-v3d` is nearest); not in this item |
| filtering.2d.sizes, .combinations; filtering.cube.sizes, .combinations, .no_edges_visible | PowerVR | 97 | **not reproduced**: all pass on the AM62P at `ad2b5ed`; the host picture is black | - | none |
| filtering.2d.formats, filtering.cube.formats | PowerVR | 156 (66 + 66 pass, 12 + 12 n/s) | **not reproduced**: pass on the AM62P; the 24 `NotSupported` are `GL_EXT_texture_sRGB_R8` / `_RG8`, optional extensions the library does not claim | `src/gl/state.rs` extension string | none (an extension, not a failure) |
| filtering.2d.*, filtering.cube.* | GC7000 | 253 (no board run) | **not reproduced on the host**: no refusal, no error; the picture is the board's to judge | - | the i.MX8MP board (`board-imx8mp` when it runs there) |
| filtering.2d.*, filtering.cube.* (the 205 the V3D rows above do not name) | V3D | 205 (no board run) | **not reproduced on the host**: no refusal, no error | - | the Pi 4 rerun |
| filtering.2d_array.* | PowerVR | 115 (AM62P: 29 + 60 + 26 fail, 7 pass, 12 n/s) | **shader compiler**: a 2D array sampled as one tall stacked image, so the TPU filters and wraps across layers (RC6) | `src/shaderc/online/powervr/select.rs` (the array look-up) | `pvr-2darray` (running; `docs/es3/pvr-2darray.md`) -- outside this item |
| filtering.2d_array.* | GC7000 | 134 (no board run) | native layers; nothing found by reading, no host refusal | - | the i.MX8MP board |
| filtering.2d_array.* (104 compile, 18 upload, 12 n/s) | V3D | 134 (no board run) | **shader compiler** (at `70142d35`: `sampler2DArray`, the same `NotYet` as 3D, gone since item v3d-qpu-array-3d) and the three formats above (sampled since `cc1c6ede`) | as the 3D and format rows | the Pi 4 rerun |

Every one of the 623 cases of the two groups is in a row: 83 swizzle, 153
3D, 253 2D and cube, 134 2D-array.

## 4. The GL-core fix

What the GL core could do for these groups is hand the back ends the state
it already kept. `src/core/backend.rs` `GlesTextureBind` grows two fields
(`src/backend.h` mirrors them; the ABI pins `src/abi_layout.rs` and
`src/abi_layout_check.c` are regenerated with `yakogl-tools abi-layout`;
the struct is 72 bytes, from 64):

- `wrap_r: u8` (`GlesWrap`, at the byte that was padding, offset 43): the
  third axis. The bound sampler object's when there is one, else the
  texture's, exactly like `wrap_s` and `wrap_t` (`es3::sampler_state` now
  returns the five values; `tf_capture::bound_of` takes the same tuple, so
  the transform-feedback evaluator applies a sampler object's wrap R too,
  which it did not). Every binding carries it; a 2D one has nothing to
  apply it to. GL's default (REPEAT) is 0.
- `swizzle: [u8; 4]` (`GlesSwizzle`, at offset 64): `GL_TEXTURE_SWIZZLE_R`,
  `_G`, `_B`, `_A`, each as `GLES_SWIZZLE_SAME` (0, "the component's own
  channel"), or `_RED`, `_GREEN`, `_BLUE`, `_ALPHA`, `_ZERO`, `_ONE` (1 to
  6). The identity is all zero, so a zeroed bind (and every bind of a
  `report-es2` build, where the parameter is refused) is the identity.
  Texture state, never a sampler object's (ES 3.0.6 3.8.2). It is in the
  *base format's* terms: a `GL_LUMINANCE` texture's green is L and a
  `GL_RGB` texture's alpha is 1 before the swizzle, whatever the storage
  class holds, so a back end composes it with its format's own channel
  mapping (`no_alpha`, `depth_luminance`, an L8/A8/LA8 storage), as Mesa's
  three drivers compose a view's swizzle with the format's. `backend::
  swizzle_source(k, s)` is the one table for that: the channel (0 to 3) or
  constant (4 zero, 5 one) component `k` reads under code `s`.

`src/gl/draw.rs` fills both in the binding loop and in `texture_bind_2d`
(the bind of the upload hook, `generate_mipmap` and `storage_current`, so
a back end sees one set of values everywhere). `bind_swizzle` maps the GL
enums. Nothing else in the GL core changes: the parameters were already
validated, stored and read back; the ES 2.0 surface still refuses them
(`tests/es2_report_guard.rs` unchanged, and `tests/es3_tex_filtering.rs`
pins the ES 2.0 bind as all-zero).

The C mirror also gains `bool uniforms_host_only` in `struct
yakogl_backend`, which `c4af4917` added to the Rust table without the
header: the ABI tool's probe did not compile until it was there, and the
regenerated pins now cover it (offset 212, the size unchanged).

The tests (`tests/es3_tex_filtering.rs`, a stand-in back end that records
every draw's bindings and the upload hook's bind, the in-process compiler):
the swizzle codes for dEQP's `bgra`, `one_one_red_green`, `all_zero`,
`abgr` and single-channel cases; the same codes for all seven 8-bit formats
with `no_alpha` untouched; a sampler object replacing wrap S but not the
swizzle; wrap R from the texture, from the sampler object, from the texture
again; a `sampler3D` binding of a 4x8x8 texture with all three wraps and a
swizzle; the upload hook's bind; `swizzle_source`; and under `report-es2`
the refused parameters and the all-zero bind.

What this does **not** do: make a board pass. A swizzle or wrap R case
passes only when the back end applies the field (section 3's back-end
rows), and the PowerVR 3D cases need `pvr-3d` besides. The host figures of
section 1 cannot move either way.

## 5. What each back end has to do (for the items that own them)

- **PowerVR** (`src/pvr/backend.rs`): done at `2df189df` --
  `compose_tex_swizzle` (line 6155, applied in `build_tex_desc` at 6268)
  puts the bind's swizzle through `swizzle_source(k, b.swizzle[k])` into
  the format's own table (ZERO and ONE straight to `SWIZ_ZERO` /
  `SWIZ_ONE`), and `addrmode_w` = `tpu_addrmode(b.wrap_r)` for the native
  3D target (CLAMP_TO_EDGE for the others; the stacked grid still wraps z
  itself, RC15). Mesa: `pvr_arch_image.c:166-191`,
  `pvr_arch_tex_state.c:40-64, 199-205`.
- **GC7000** (`src/vivante/texture.rs`): `texdesc_swizzle_*` from the
  composed table (lines 202-205); `samp_wwrap` from `b.wrap_r` (388), with
  the same one-texel clamp rule as U and V. Mesa: `etnaviv_format.c:347`,
  `etnaviv_texture_desc.c:108, 150`.
- **V3D** (`src/v3d/texture.rs`): `tmu_format`'s swizzle composed with
  `b.swizzle` (done in `18027de1`; Mesa puts the composed swizzle in the texture shader state
  for 16-bit returns and in the shader key for 32-bit ones,
  `v3dx_state.c:1059-1063`); `sampler().wrap_r = wrap(b.wrap_r)` (done in `18027de1`); 3D
  sampling itself is left. Mesa: `v3dx_state.c:595, 783, 1031-1034`.
- The transform-feedback evaluator (`src/gl/tf_capture.rs`) already applies
  both from the texture (it reads `GlTexture` directly) and is the
  reference a back end's result can be compared with on the host.

## 6. Reproducing it

```sh
# the host dEQP of one group on one GPU (the deps cache holds the CTS):
tools/cts/host-deqp-run.sh --gpu=powervr --module=gles3 \
    --cts="$CONNECTED_DEPS_DIR/VK-GL-CTS" --out=build/host-deqp/run-pvr-swizzle texture.swizzle.
# per-subgroup figures: the <Result StatusCode="..."> line of each case in
# build/host-deqp/run-*/c_*.qpa (tools/cts/cts-summary.py stops at the
# third level)
# the GL-core tests, ES 3.0 and ES 2.0:
cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_tex_filtering
cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,report-es2 --test es3_tex_filtering
cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,report-es2 --test es2_report_guard
```

The "before" tree was the working tree copied under `build/` with this
branch's files put back from HEAD (`git show HEAD:<file>`), the dEQP binary
shared; `host-deqp-run.sh` names such a run `70142d35-dirty`.

## 7. The AM62P `texture.units`, `texture.swizzle` and `sglrGLContext.cpp:863` rows

**The `sglrGLContext.cpp:863` compile refusals are gone on the host.** The
`ad2b5ed` board run recorded 493 cases of four groups with that message
(`370a28b46:docs/es3/am62p-gles3-notpass.tsv`): `texture.specification` 323,
`texture.units` 103 (`8_units` 40, `4_units` 34, `2_units` 22, `all_units`
7), `fbo.color.texcube`, `fbo.color.tex3d` and `fbo.color.tex2darray` 19
each -- the 19 integer-format attachments of each group's 36 cube-face,
3D-slice and array-layer cases -- and `fbo.depth.depth_test_clamp` and
`fbo.depth.depth_write_clamp` 5 each. The PowerVR host run at `e72ae815`
(`--gpu=powervr --module=gles3`, the filters `texture.specification.`,
`texture.units.`, `fbo.color.` and `fbo.depth.`) compiles and links every
shader of those 493 cases: no compile refusal and no link refusal in any of
the four groups. **HOST-ONLY**, pending the AM62P board run: the host shows
compile and link verdicts only (section 0).

**The selector work closed the family, as RC9 said.** At `be84094b` the run
had the 103 and the 323 refusals as **one** message,
`Usc(Select(Unsupported("a texture fetch with an integer result on a cube,
a 3D texture or an array, gradients, a projective cube or array, or an offset
on a stacked texture, is not selected yet")))` -- the last `ir::Op::Tex` arm
of `src/shaderc/online/powervr/select.rs` (line 1294 then), the shape RC9
put with RC2's integer samplers, RC6 and RC15. Every fetch that arm refused
now selects on the PowerVR: integer return types select in each arm (RC2,
"they select since the stacked arms take the return type"; the native
integer volumes `e179ad48`, the packed integer outputs `5793f172`
`40a649ee`, the integer-target colour masks `fea19063`); texel offsets on
2D arrays and 3D textures are `f9744f26`; gradients on cubes, 3D textures
and stacked arrays `92b93c23` ("the last `ir::Op::Tex` refusal on the
PowerVR", its commit message); the shadow, projective and 3D-bias forms are
RC5's (`919db72b`, `43af85d7`). What is left of the arm is a catch-all no
ES 3.00 shader reaches: "a texture fetch no GLSL ES 3.00 function makes (a
projective cube or array, an offset on a cube), is not selected"
(`select.rs:1977-1979`).

**On the board those cases now reach their image comparison, and a failure
there is one of the causes recorded here.** The host renders nothing, so the
run moves the 493 rows' step, not their verdict: integer-result cube fetches
(`specification`, `units`) into the cube path -- the TPU's native cube
(`pvr_native_cube`, default ON since step C, `src/shaderc/mod.rs:269-282`;
the board config leaves `-1`, its default) or the stacked one; array
fetches into RC6 (the stacked tall image unless the image runs the native
arm, `DEQP_PVR_NATIVE_ARRAY`, `driver/samples/zephyr/deqp/Kconfig:82`); 3D
fetches into RC15 (`pvr_native_3d`, default off) with #1285's trilinear
hang (`docs/notes/pvr-3d-mipmap-hang.md`); the 57 `fbo.color` rows into the
integer cube-face, 3D-slice and array-layer colour attachments, built and
pinned on the host (`17ea6760`, `90452224`, `tests/es3_pvr_int_mixed_gl.rs`);
the ten `fbo.depth.depth_*_clamp` rows into the `gl_FragDepth` clamp with
the DEPTH_FEEDBACK pass (`7bfac242`, `docs/notes/gl-fragdepth.md`,
`tests/es3_pvr_fragdepth.rs`). Until the AM62P run (#313) re-measures them,
the not-pass list still carries the 493 rows as compile refusals.

**The 17 image-failed `texture.units` rows: ten known, seven not.** The ten
`only_2d_array.*` and `only_3d.*` rows compiled (their message is
`Image comparison failed`, not the compile refusal) and sample an array or
a 3D texture, so they fail as `filtering.2d_array` and `filtering.3d` do:
RC6 and RC15. The seven others -- `2_units.mixed.3`, `.5`, `.6`, `.8`,
`4_units.mixed.5`, `.8` and `8_units.only_2d.7` -- are **not yet
explained**: which types the `mixed.*` cases bind per unit, and why
`only_2d.7` fails with only 2D textures, was not established here (no CTS
checkout on this host, and the host renders nothing -- the next step is the
type table of `es3fTextureUnitTests.cpp` on a host that has it, or a board
session).

**`texture.swizzle` is a back-end row, not a compiler one.** The host
refuses nothing in it (section 1: swizzle 0 compile, upload and draw
refusals on the PowerVR); all 80 `ad2b5ed` rows are image failures. The
core delivers the swizzle (`GlesTextureBind::swizzle`, sections 3 and 4)
and the PowerVR back end now reads it: `compose_tex_swizzle` composes the
bind's `GL_TEXTURE_SWIZZLE_*` with the format's own table in
`build_tex_desc` (`src/pvr/backend.rs`, lines 6155 and 6268) for
`tex_image_word0` (1324) to write (`2df189df`, `tests/es3_pvr_swizzle.rs`)
-- HOST-ONLY, so its 80 board rows wait for the rerun. The three "pass"
rows are the black-on-black cases of section 2.

**Owner.** Nothing new to file for this family: the selector refusal is
closed on the host as above, and RC2 (integer samplers), RC6, RC9 and RC15
of `docs/es3-cts-failures.md` carry its facts -- RC9 says of these very
rows "fixed by RC2 (integer samplers), RC6 and RC15; no single item". The
493 rows themselves move with the AM62P run (#313), which folds them into
the not-pass list with their measured cause.

## 8. ETC2/EAC and V3D shadow compare (plan #354)

What the host can show for these changes, and what it cannot. The Linux OSAL
keeps the command stream, so every read-back is black: the `texture.wrap` and
`texture.format.compressed` pictures and the 432 `texture.shadow` pictures
are the boards' verdicts. On the host the evidence is the API outcome (an
upload of each of the ten ETC2/EAC names is accepted, the format list has
eleven entries), the GL core's texels against the decoder
(`tests/es3_etc2_eac.rs`), the draw reaching the V3D job builder with the
ETC2 or class record and no refusal (`tests/es3_etc2_v3d.rs`), the sampler
record's compare function (`src/v3d/backend_tests.rs`,
`tests/es3_etc2_v3d.rs`), and the look-up on the QPU interpreter within
dEQP's thresholds (`tests/es3_decoded_class_v3d.rs`), and the shadow draw's
own check through the real packer (`tests/es3_shadow_v3d_draw.rs`: every 2D
form under each of the eight functions, the record's function run on the
interpreter, a sampler object, a fixed-point depth).

### 8.1 Host dEQP before and after (2026-11-14, HOST-ONLY)

`tools/cts/host-deqp-run.sh` with `MODULE=gles3` and `GPU=v3d`, `powervr`,
`vivante`, VK-GL-CTS `93bca01` with the yakogl target, `deqp-gles3` built on
the host; the library of the main tip with `455c3bb5` ("after", the tree of
this change) against the library of `fa3ecfc8`, its parent ("before"), each
filter its own `OUT=`, the pairs compared with `--compare-only`. Every case
began in every run (396, 44, 432, 49 and 6 cases per filter), no chunk lost
a case, no crash. **HOST-ONLY: every read-back is black, so Fail with "Image
verification failed" or "Image comparison failed" is the host's normal
outcome of a case that reached its draw; only the status moves and the
messages are evidence.**

| filter | GPU | before | after |
|---|---|---|---|
| `texture.wrap.e*` (11 formats x 36: ETC1 and the ten) | v3d | 108 Fail (etc1 "Image verification failed" 36; etc2_rgb8 and etc2_eac_rgba8 "Set texturing state: GL_INVALID_OPERATION at es3fTextureWrapTests.cpp:371" 72, the refused draw), 288 NotSupported (the sRGB pair, the EAC four, the punch-through pair) | 396 Fail, all "Image verification failed" |
| | powervr, vivante | 180 Fail (etc1 and the four block formats, "Image verification failed"), 216 NotSupported (the EAC four and the punch-through pair) | 396 Fail, all "Image verification failed" |
| `texture.format.compressed.*` (11 formats x 4) | v3d | 12 Fail, 32 NotSupported | 44 Fail, all "Image comparison failed" |
| | powervr, vivante | 20 Fail, 24 NotSupported | 44 Fail, all "Image comparison failed" |
| `implementation_limits.{compressed,num_compressed}_texture_formats` | all three | Fail | **Pass** |
| `state_query.integers.compressed_texture_formats_{getinteger,getinteger64,getfloat}` | all three | Fail | **Pass** |
| `texture.shadow.*` (432) | v3d, powervr | 432 Fail "Image verification failed" | the same, 0 changed |
| | vivante | 432 Fail "Failed to compile shader program at glsTextureTestUtil.cpp:411" | the same, 0 changed |

What the moves show: every ETC2/EAC name is accepted by `glCompressedTexImage2D`
(no case ends NotSupported on the format any more), the V3D no longer refuses
the ETC2 draw (the 72 GL_INVALID_OPERATION rows are gone), and the two
compressed-format limits and the three state queries pass on the three GPUs
(the five limit and state cases of RC10). The remaining `implementation_limits`
failures are other limits (`max_color_attachments`, `max_draw_buffers`,
`max_combined_*_uniform_components`, `max_uniform_block_size`,
`max_vertex_output_components`; on the V3D also `max_fragment_input_components`,
`max_varying_components`, `max_varying_vectors`), RC10 and RC14, not this
plan's.

What they cannot show: the pictures. `texture.wrap` and `texture.format`
compare pixels, so their 440 Fail on every GPU are the black read-back, before
and after, and the `texture.shadow` cases on the V3D and PowerVR fail the same
way in both arms: the compare function in the sampler record is in the host
tests above, and whether the TMU compares is the Pi 4's to show (RC2). The
GC7000UL's 432 `texture.shadow` cases never reach a draw: its online compiler
refuses the shadow look-up ("an ES 3.00 texture look-up (a shadow sampler,
...) is not selected yet"), the known item of `docs/notes/gc-shadow-compare.md`,
unchanged by this plan.
