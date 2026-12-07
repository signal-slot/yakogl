<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: the 244 dEQP-GLES3 `texture.filtering` fails (T-FILTER), by sub-cause

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`, `ad2b5ed`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

The AM62P `texture.filtering` fails (T-FILTER): the 244 lines at `ad2b5ed`
by target, size, filter, wrap mode and format (115 `2d_array`, 129 `3d`, no
2D, cube or format-bound line), split into nine sub-causes: 95 fixed at
`02c5c9af` (native arrays), 20 that need the K4 src/gl change, 129 that need
native 3D on (`PVR_NATIVE_3D_DEFAULT` is 0 at the tip); the fix designs,
their host tests and what only a board can say. Design only, nothing run.

Plan #400, item design-tfilter. Cause T-FILTER of
`tools/cts/am62p-notpass-causes.py` takes 244 `Fail` lines of
`8133f9a20:docs/es3/am62p-gles3-notpass.tsv`, all "Image verification failed". This
note splits them into nine sub-causes, says for each whether the origin/main
tip fixes it, and gives the fix design for the rest. It changes no code.

Code references are to main at `1973d640` (the origin/main tip this
workspace holds, 2026-11-29) unless a line says otherwise. dEQP references
are to `es3fTextureFilteringTests.cpp` of VK-GL-CTS `93bca01`.

## Summary

- The 244 are **115 `2d_array` and 129 `3d`**. No `2d` or `cube` case is in
  T-FILTER: those two targets have no `Fail` line in the TSV (their only
  not-pass lines are the 46 `srgb_r8` / `srgb_rg8` NotSupported).
- The format does not split anything. In both targets every one of the ten
  filterable formats fails under every filter, and the same ten formats pass
  as `2d` and `cube`. The cause is how the target is stored and sampled.
- **2D array, 95 of 115: fixed at `02c5c9af`** (native 2D arrays by
  default, `PVR_NATIVE_ARRAY_DEFAULT = 1`). The fails were measured on
  `b25997e4`, which predates it and samples the stacked image.
- **2D array, 20 of 115: need the K4 `src/gl` change** of
  `docs/notes/pvr-npot-array-levels.md` (a mipmapped NPOT array keeps only
  level 0). Not applied at the tip.
- **3D, all 129: not fixed at the tip in a stock image.** The fix exists
  (native 3D textures, `e179ad48` and `e90122b8`) but
  `PVR_NATIVE_3D_DEFAULT` is **0** at the tip (`src/shaderc/mod.rs:342`).
  The fix design is to make it 1 (section 5). It needs no `src/gl` change.
- Nothing here is confirmed on the board. The host renders nothing for the
  PowerVR (the Linux OSAL keeps the command stream), so "fixed" means the
  code path that produced the wrong picture is no longer taken and host
  tests pin the new one. Rows 11-21 at `472630df` (board-b2) and the
  native-3D A/B (board-n3d) are the board checks.

## 1. How the 244 were counted

```sh
python3 -I tools/cts/am62p-notpass-causes.py --list <(git show 8133f9a20:docs/es3/am62p-gles3-notpass.tsv)
```

and the lines under `T-FILTER`. By dEQP group:

| group | cases | texture (dEQP source line) | wrap | measured on |
|---|---:|---|---|---|
| `2d_array.formats` | 60 | 128x128x8, ten formats (`:1639-1641`) | REPEAT, REPEAT | `b25997e4` (row 21) |
| `2d_array.sizes` | 26 | 4x8x8, 32x64x16, 128x32x64, 3x7x5, 63x63x63, RGBA8 | REPEAT, REPEAT | `b25997e4` |
| `2d_array.combinations` | 29 | 123x107x7, RGBA8 (`:1690-1692`) | the case's | `b25997e4` |
| `3d.formats` | 54 | 64x64x64, ten formats (`:1728-1730`) | REPEAT on S, T and R | `ad2b5ed` (old image 20) |
| `3d.sizes` | 22 | 4x8x8, 32x64x16, 128x32x64, 3x7x5, 63x63x63, RGBA8 | REPEAT on S, T and R | `ad2b5ed` (old image 21) |
| `3d.combinations` | 53 | 63x57x67, RGBA8 (`:1783-1785`) | the case's | `b25997e4` (row 21) |
| total | 244 | | | |

The builds are the TSV header's: rows 11-21 `b25997e4` (run 2026-11-27),
rows 22-38 `ad2b5ed` (run 2026-10-13/14). `b25997e4` has `e179ad48`,
`e90122b8` and `2df189df` but not `02c5c9af`. `ad2b5ed` has none of them.
So every 2D-array line was measured on the stacked image, and every 3D line
on the slice grid.

The ten formats are `rgba16f`, `r11f_g11f_b10f`, `rgb9_e5`, `rgba8`,
`rgba8_snorm`, `rgb565`, `rgba4`, `rgb5_a1`, `srgb8_alpha8`, `rgb10_a2`.

What passed in the same groups, which the sub-causes below must also
explain:

- `2d_array.combinations` (7): `linear_linear_{clamp,mirror,repeat}_clamp`,
  `nearest_nearest_{clamp,mirror,repeat}_clamp`, `nearest_linear_clamp_clamp`.
  Every one has wrap T CLAMP_TO_EDGE and no mipmap filter.
- `3d.combinations` (3): `{linear_linear,linear_nearest,nearest_linear}_clamp_clamp_clamp`.

Not in T-FILTER: the 11 `3d` `*_linear_mipmap_linear` NoResult lines
(cause NR-3D-LML, issue #1285, `docs/notes/pvr-3d-mipmap-hang.md`). They
have the same root as B3 below.

## 2. The sub-causes

| id | target | texture | filter | wrap | cases | state at the tip |
|---|---|---|---|---|---:|---|
| A1 | 2d_array | power of two | NEAREST, LINEAR | REPEAT on T | 26 | fixed at `02c5c9af` |
| A2 | 2d_array | power of two | the four mipmap filters | REPEAT on T | 52 | fixed at `02c5c9af` |
| A3 | 2d_array | NPOT | NEAREST, LINEAR (min = mag) | REPEAT or MIRRORED_REPEAT on T | 16 | fixed at `02c5c9af` |
| A4 | 2d_array | NPOT 123x107x7 | min LINEAR, mag NEAREST | CLAMP, CLAMP | 1 | fixed at `02c5c9af` (stacked arm no longer taken; its mechanism is not established) |
| A5 | 2d_array | NPOT | the four mipmap filters | any | 20 | needs `src/gl`: K4, `docs/notes/pvr-npot-array-levels.md` section 4 |
| B1 | 3d | any | no mipmap filter | REPEAT or MIRRORED_REPEAT on at least one axis | 82 | open: design in section 5 (native 3D by default) |
| B2 | 3d | NPOT 63x57x67 | NEAREST, NEAREST | CLAMP on all three | 1 | open: section 5 |
| B3 | 3d | power of two | a mipmap filter | REPEAT on all three | 43 | open: section 5 |
| B4 | 3d | NPOT 3x7x5 | a mipmap filter | REPEAT on all three | 3 | open: section 5 |
| | | | | | **244** | |

By group:

| id | formats | sizes | combinations | total |
|---|---:|---:|---:|---:|
| A1 | 20 | 6 | 0 | 26 |
| A2 | 40 | 12 | 0 | 52 |
| A3 | 0 | 4 | 12 | 16 |
| A4 | 0 | 0 | 1 | 1 |
| A5 | 0 | 4 | 16 | 20 |
| 2d_array | 60 | 26 | 29 | 115 |
| B1 | 20 | 10 | 52 | 82 |
| B2 | 0 | 0 | 1 | 1 |
| B3 | 34 | 9 | 0 | 43 |
| B4 | 0 | 3 | 0 | 3 |
| 3d | 54 | 22 | 53 | 129 |

The rule that sorts a case name (after `texture.filtering.<target>.<group>.`):
"mipmap" is in the name or not; NPOT is `combinations` and the `sizes`
`3x7x5` and `63x63x63`; A4 and B2 are the two names given. `63x63x63` has
only its `_nearest` and `_linear` cases in the mustpass list, so no
mipmapped 63x63x63 case exists in either target.

## 3. The 2D array on the stacked image (A1 to A4), and why `02c5c9af` ends it

Before `02c5c9af` a `sampler2DArray` look-up went through the stacked arm
of the online compiler (`src/shaderc/online/powervr/select.rs:1799`, the
arm after the native one). The array is one tall 2D image, the layers one
above the other, and `array_uv` (`select.rs:4200`) computes

```text
l  = clamp(floor(c.z + 0.5), 0.0, layers - 1.0)
h  = float(textureSize(s, 0).y) / layers
v  = clamp(c.y, 0.5 / h, 1.0 - 0.5 / h)
uv = (c.x, (v + l) / layers)
```

- **u is left to the sampler.** A layer spans the image's whole width, so
  the TPU's own wrap on S is the layer's. That is why wrap S does not
  matter in the pass list of section 1.
- **v is clamped in the shader.** Whatever `GL_TEXTURE_WRAP_T` says, a
  coordinate outside 0..1 reads the layer's edge row. REPEAT and
  MIRRORED_REPEAT on T are lost. **This is A1 and A3**: every `formats` and
  `sizes` case sets REPEAT on T (`:1638`, `:1661`), and the 12
  `combinations` cases of A3 are exactly the non-mipmap ones whose wrap T is
  not CLAMP. The 7 that passed are the ones whose wrap T is CLAMP.
- **The clamp's inset is level 0's half texel.** At level l a half texel is
  2^l times wider, so a LINEAR tap at a smaller level reaches the next
  layer's rows, and the smallest levels of a layer are less than one row
  high (K6 in `docs/es3/texture-failure-map.md` 2.2.1,
  `tests/es3_pvr_2darray.rs`
  `the_stacked_path_cannot_address_the_smallest_levels_of_the_same_array`).
  **This is A2**, on top of the lost REPEAT.
- **A4** (`linear_nearest_clamp_clamp`, min LINEAR and mag NEAREST) fails
  while `linear_linear`, `nearest_nearest` and `nearest_linear` with the
  same wraps pass. The stacked arm gives no reason this note could prove.
  A candidate, not verified: where the layer changes between two pixels the
  stacked v jumps by a whole layer, the TPU sees minification and takes the
  LINEAR filter where the per-layer derivative says magnification and
  NEAREST. Only a case whose two filters differ can show that.

At the tip the look-up is the native arm (`select.rs:1397`,
`native_array_enabled()`): an ordinary 2D `smp` over one layer, the layer
reached by the texture address override (`array_layer_addr`,
`select.rs:4270`). The descriptor is a twiddled 2D image of one layer's
size with the layer count in IMAGE_WORD1 (`src/pvr/backend.rs:7083`), and
the sampler word takes both wraps from the bind
(`addrmode_u: tpu_addrmode(t.wrap_s)`, `addrmode_v: tpu_addrmode(t.wrap_t)`,
`backend.rs:7273-7274`). So:

- The TPU wraps T inside the layer (A1, A3). No shader clamp is left.
- The TPU picks the level and filters inside the layer; each layer has its
  own full chain in the copy (A2). Pinned on the host by
  `tests/es3_pvr_2darray.rs`
  `a_64x32x3_array_of_7_levels_reads_each_lod_from_its_own_level_and_layer`
  and `tests/pvr_array_native_cases.rs` (the `texture.filtering.2d_array`
  shape: the middle layer at a level above 0, native on and off).
- The coordinate the TPU differentiates is the layer's own, so the layer
  change is not a jump in v (A4's candidate cause cannot occur). Whatever
  A4's mechanism was, it belonged to `array_uv`, which a native program does
  not run.
- The layer is `floor(z + 0.5)` clamped to the depth
  (`tests/es3_pvr_2darray.rs`
  `the_layer_is_floor_of_z_plus_half_clamped_to_the_depth_with_a_carry`),
  which is what dEQP's "level rounding" draw (layer range 1.50001 to
  1.49999 in `Texture2DArrayFilteringCase::init`) checks.

NPOT without mipmaps (A3, A4: 3x7x5, 63x63x63, 123x107x7) needs nothing
more: the copy rounds a layer up to its power-of-two extent, level 0 lands
where the descriptor points (`docs/notes/pvr-npot-array-levels.md` section
1), and IMAGE_WORD0 keeps the API size, so REPEAT wraps at the API edge as
it does for an NPOT 2D texture.

The formats (A1 and A2, 60 cases) are the same texel classes the native
cube already samples from a twiddled copy, and `texture.filtering.cube.formats`
has no Fail line on the board with the native cube on.

**What is not proven for A1 to A4.** No AM62P run with the native array on
is in the TSV. The remaining risks are the ones only a picture shows: the
array word keeps `alpha_msb` true for R11F_G11F_B10F and RGB9_E5 (the comment at
`backend.rs:7131` on the 3D word says the cube's and the array's words keep the value
they were verified with), and the TPU's twiddle of an NPOT layer. The
board check is row 21 of `tools/cts/am62p-gles3-tree.txt` at `472630df`
(board-b2), which has `02c5c9af`.

One host test would close the only gap in the pins, and is offered as a
small follow-up (it is a test, not a fix):

- `tests/pvr_array_filter_words.rs` (not in the tree: removed or never committed), features
  `host-test,gpu-powervr,shaderc-online`, modelled on
  `tests/pvr_native3d_sampler_words.rs` (GL API to
  `pvr::backend::texture_descriptor` through a stand-in back end). For a
  123x107x7 RGBA8 array with one level, for each of the nine wrap S x wrap T
  pairs and the four non-mipmap filter pairs: the bind is
  `GLES_TEXTYPE_2D_ARRAY_TWIDDLED`, the sampler word's `addrmode_u` and
  `addrmode_v` are the two wraps (CLAMP_TO_EDGE, REPEAT, FLIP), `minfilter`
  and `magfilter` are the two filters, the level count is 1. The same with
  `pvr_set_native_array(0)`: the bind is `GLES_TEXTYPE_2D_ARRAY`, which
  shows the arm A1 to A4 were measured on.

## 4. A5: a mipmapped NPOT 2D array keeps only level 0 (needs `src/gl`)

20 cases: `sizes.3x7x5_*mipmap*` (4) and the 16 mipmapped `combinations`
(123x107x7).

The native array alone does not fix them. The GL core holds one level of
storage for an NPOT array (`chain_levels` 1). The native copy copies
`min(t.chain_levels, chain)` levels (`src/gl/native_array.rs:230`), the bind
says one level, and the descriptor's
`single = !(t.mip_filter != 0 && t.mip_levels > 1)` (`backend.rs:7111`)
then describes a one-level image. Every LOD reads level 0. dEQP uploads
every level with its own colours (the grid texture's colour depends on the
level, `Texture2DArrayFilteringCase::init`), so the picture is wrong where
the level is above 0.

This is cause K4. **The change is in `src/gl`, named exactly in
`docs/notes/pvr-npot-array-levels.md`** (section 3 in words, section 4 the
patch against `472630df`, section 5 the same after the K3 cube patch):

- `src/gl/texture.rs`: new `packed_npot_array(target, w, h, layers)`;
  `stacked_decoded_array(t)` (`texture.rs:1318`) becomes
  `t.block_bytes == 0 && packed_npot_array(..)`; `texture_alloc_storage_ex`,
  glTexImage3D's level path and glGenerateMipmap then keep the packed chain.
- `src/gl/draw.rs` (`build_common`): a `GLES_TEXTYPE_2D_ARRAY` bind of such
  a texture gets `(mip_filter, mip_levels) = (0, 1)`, so a stacked program
  still samples level 0 alone; the native copy re-lays every level.

The PowerVR back end and the compiler need no change: the copy and the
descriptor already handle a chain of any size. The host test is that note's
section 6 (`tests/pvr_npot_array_chain.rs`; 5 pass and 3 fail on main
without the patch). For this family the applier should add the two dEQP
sizes to it: a 123x107x7 and a 3x7x5 array with a full chain, each level a
marker of its own, sampled at an explicit level 0, 1 and the last, native
on. That note's section 8 does not list the filtering cases; these 20 join
its 76.

Plan #400 may not edit `src/gl/**` (plan #397 holds it), so A5 stays open
until that patch is applied.

## 5. The 3D texture on the slice grid (B1 to B4), and the fix design

### The cause

With `pvr_native_3d` off, a `sampler3D` look-up is the grid arm
(`select.rs:1661`, "A 3D texture, through the grid of slices it is kept
in"). The volume is one 2D image, the slices in a grid, and each look-up
samples the two slices around `c.z * layers - 0.5` through `vol_uv`
(`select.rs:4434`) and mixes them:

```text
st = clamp(uv, 0.5 / sz, 1.0 - 0.5 / sz)        (sz: one slice's size)
z0 = floor(z); z1 = min(z0 + 1, last)
```

- **B1 (82).** u and v are clamped to the slice in the shader and the
  second slice is clamped to the last. REPEAT and MIRRORED_REPEAT are lost
  on all three axes. Every `formats` and `sizes` case sets REPEAT on all
  three (`:1725-1727`, `:1749-1751`), and the 52 `combinations` cases are
  all of the group's non-`clamp_clamp_clamp` names. The descriptor agrees:
  off, `addrmode_w` is CLAMP_TO_EDGE whatever WRAP_R says
  (`backend.rs:7278`; `tests/pvr_native3d_sampler_words.rs`
  `the_default_is_the_grid_of_slices_without_wrap_r_or_a_level_range`).
  `2df189df` delivers WRAP_R to the back end, but the grid cannot use it.
- **B2 (1).** The compiler does not know the sampler's filter, so the grid
  arm always mixes two slices linearly on R. With NEAREST for both filters
  the result must be one slice's texel. `linear_linear`, `linear_nearest`
  and `nearest_linear` with CLAMP on all axes pass (section 1); the
  all-NEAREST one fails.
- **B3 (43).** The grid keeps level 0 only (`select.rs:1663`, "samples
  level 0 whatever level it is given"; the bind is one level). A mipmap
  filter reads level 0's texels where dEQP's reference reads a smaller
  level, and REPEAT is lost as in B1. The 11 NoResult lines of NR-3D-LML
  are the same picture with the slow check of
  `docs/notes/pvr-3d-mipmap-hang.md` section 5.
- **B4 (3).** As B3, for the NPOT 3x7x5 volume. It is listed apart because
  the native path has one more thing to prove for it (below).

### What exists at the tip

Native 3D textures: `e179ad48` (the TPU's own 3D type, NPOT level twiddle,
integer and `textureGrad` volumes) and `e90122b8` (BASE_LEVEL, MAX_LEVEL,
MIN_LOD, MAX_LOD). With the switch on:

- the look-up is one `smp` with `dmn` 3d over the three coordinates
  (`select.rs:1507-1535`); the TPU picks the level, filters across slices by
  the sampler's filter, and wraps each axis;
- the descriptor is a TEXTYPE_3D twiddled image with the depth and the
  level count (`backend.rs:7131`), and `addrmode_w` is
  `tpu_addrmode(t.wrap_r)` (`backend.rs:7278`);
- the GL core keeps every level of a 3D texture whether its sides are power
  of two or not (the chain is not K3/K4's problem), and the copy twiddles an
  NPOT level over its API extent (`tests/es3_pvr_3d_fix.rs`
  `a_npot_level_is_twiddled_over_its_api_extent`).

But `PVR_NATIVE_3D_DEFAULT` is **0** at the tip (`src/shaderc/mod.rs:342`,
"default OFF until a board run says otherwise"). A stock image runs the
grid. Only an image built with `DEQP_PVR_NATIVE_3D=1`
(`CONFIG_DEQP_PVR_NATIVE_3D`, `driver/samples/zephyr/deqp/Kconfig:138`)
takes the native path. So B1 to B4 are **not fixed at the tip**; the code
that fixes them is there and switched off.

### The fix design

One change, in `src/shaderc/mod.rs` (not `src/gl`):

```rust
pub const PVR_NATIVE_3D_DEFAULT: i32 = 1;
```

with the doc comment of `pvr_native_3d` (`mod.rs:328-337`) saying default
ON and that `pvr_set_native_3d(0)` / `DEQP_PVR_NATIVE_3D=0` keeps the grid.
It is the same step `02c5c9af` took for the array, and it moves the same
kinds of things. From that commit's message, the applier must expect:

- pins that state the default: `tests/pvr_native3d_sampler_words.rs`
  (`the_default_is_the_grid_of_slices_without_wrap_r_or_a_level_range` must
  set the switch to 0 itself), `tests/es3_pvr_3d_fix.rs`
  (`the_environment_switch_takes_0_or_1_and_the_default_stays_off`), and
  the off arms of `tests/es3_pvr_3d.rs`;
- tests that model a volume as the grid and must set the switch to 0 under
  their lock, as `tests/usc_limits.rs` does for the array and the cube;
- `tests/fixtures/precompile_counts.txt` and `tools/precompile/prove.sh
  gpu-powervr` if a precompiled program samples a `sampler3D`
  (`src/shaderc/precompiled.rs:165` already makes the table depend on the
  switch standing at its default);
- the compile cache key already covers the switch
  (`tests/pvr_native_switch_cache.rs`).

**Condition.** The flip waits for board-n3d's A/B (rows 22-40 and
`texture.mipmap.3d` with `DEQP_PVR_NATIVE_3D=1`): the on arm must turn the
B rows to Pass and end the #1285 images inside the lifetime with 0 resets.
If the on arm is wrong for B4 only, the open question is the one
`docs/notes/pvr-3d-native.md` ("What is not verified") names: whether the
TPU twiddles an NPOT level over the API extent halved or over the physical
power-of-two extent. `native_vol::twiddle_extent` (`src/gl/native_vol.rs:92`)
is the one place that decides it.

### The host test

New `tests/pvr_3d_filter_cases.rs` (not in the tree: removed or never committed), features
`host-test,gpu-powervr,shaderc-online`, in the manner of
`tests/pvr_array_native_cases.rs` (the byte model of `tests/usc_exec`: a
texture is a marker, a level and a slice a marker of their own) and of
`tests/pvr_native3d_sampler_words.rs` (the descriptor through a stand-in
back end). It reads the switch as it boots, so it fails before the flip and
passes after it. One test per sub-cause:

- **B1** `every_wrap_reaches_its_axis`: a 63x57x67 RGBA8 volume, one level,
  for each of the 27 wrap S x T x R triples: the bind is
  `GLES_TEXTYPE_3D_TWIDDLED` and the sampler word's `addrmode_u`,
  `addrmode_v`, `addrmode_w` are the three wraps. The same for 64x64x64
  with REPEAT on all three (`formats`).
- **B2** `nearest_does_not_mix_slices`: the fragment program of dEQP's
  case (`texture(s, c)` on a `sampler3D`) selects one sample group with
  `SelOp::SampleZ { vol: true }` and no second sample and no mix; the
  sampler word's `minfilter` and `magfilter` are NEAREST.
- **B3** `a_mipmapped_volume_describes_and_reads_its_chain`: 64x64x64,
  4x8x8, 32x64x16 and 128x32x64 with a full chain and each of the four
  mipmap filters: the descriptor's level count is the chain's (7, 4, 7, 8),
  `mipmaps_present` is set, and in the byte model an explicit level 1 and
  the last level each read that level's marker.
- **B4** `a_3x7x5_chain_lands_at_its_twiddle_offsets`: the three levels
  (3x7x5, 1x3x2, 1x1x1) of the copy lie at `native_vol`'s offsets and each
  texel at `twiddle_extent`'s index (the 3x7x5 instance of
  `tests/es3_pvr_3d.rs`
  `an_npot_mipmapped_volume_writes_every_level_at_its_offset`).
- A control: with `pvr_set_native_3d(0)` the bind is `GLES_TEXTYPE_3D`, one
  level, `addrmode_w` CLAMP_TO_EDGE, and the program has two samples and a
  mix. That is the arm the 129 lines were measured on.

Run: `cargo test --no-default-features --features
host-test,gpu-powervr,shaderc-online --test pvr_3d_filter_cases`.

## 6. K3 (NPOT cube levels) and this family

`docs/notes/pvr-npot-cube-levels.md` (K3, a `src/gl` change: a NPOT cube
keeps only its base level) does not attribute any `texture.filtering.cube`
case to itself (its section 7), and no `texture.filtering.cube` or
`texture.filtering.2d` case is a Fail in the TSV. So K3 takes no line of
T-FILTER. Of the two `src/gl` designs only K4 does (A5, 20).

## 7. Expected T-FILTER after each step

| step | 2d_array Fail | 3d Fail | T-FILTER |
|---|---:|---:|---:|
| the TSV now (`b25997e4` / `ad2b5ed`) | 115 | 129 | 244 |
| a stock image of the tip (native array on, native 3D off) | 20 (A5) | 129 | 149 |
| plus K4 in `src/gl` | 0 | 129 | 129 |
| plus `PVR_NATIVE_3D_DEFAULT = 1` | 0 | 0 | 0 |

These are predictions from the code, not measurements. The 3D
`linear_mipmap_linear` lines that are NoResult today (NR-3D-LML, 11) would
also get a result with the last step, and are counted in their own cause.
