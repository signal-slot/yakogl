<!-- SPDX-License-Identifier: Apache-2.0 -->
# GC7000 texture descriptor: base level, level range and the sampler's LOD clamp

> Removed code: `src/vivante/tiled_copy.rs`, the derived tiled twin, is deleted
> (issue #24). What this note says of it, `tiled_copy::` names included, is
> history: a binding it calls sampled from its tiled copy is sampled from its own
> owned storage (`vivante::owned_desc`; `gc-tiled-storage.md` section 6).

The GC7000UL (i.MX8MP, measured on the Armadillo-X2) texture descriptor
names the levels a sampler may read in one word, BASELOD: the base level
(bits 0-3) and the last level (bits 8-11). This note says how
`src/vivante/texture.rs` `build_descriptor` fills it and the words that go
with it, and why. Section 4 covers the sampler's own LOD clamp,
SAMP_LOD_MINMAX. Citations are to Mesa 26.2.1
(`third_party/mesa-26.2.1/UPSTREAM`); the etnaviv sources are not vendored,
they are read from the release tarball's `src/gallium/drivers/etnaviv/`.

## 1. What Mesa does

`etna_texture_desc_fill` (`etnaviv_texture_desc.c:140-207`):

- `:198-199`: `BASELOD(first_level) | MAXLOD(MIN2(last_level, res->base.last_level))`,
  where `first_level` and `last_level` are the sampler view's, which the GL
  state tracker sets from GL_TEXTURE_BASE_LEVEL and GL_TEXTURE_MAX_LEVEL.
- `:155-158`: "GC7000 needs the size of the BASELOD level": SIZE,
  LOG_SIZE_EXT, and VOLUME / 3D_CONFIG's depth are `u_minify(.., first_level)`
  (a 2D array's depth stays its layer count, `:170-172`).
- `:190`, `:192`: LINEAR_STRIDE and SLICE stay level 0's
  (`res->levels[0]`).
- `:204-205`: every level's address, level 0 first, whatever the base
  level.

The level LOD the sampler computes is then relative to the base level; the
sampler's own LOD clamp (SAMP_LOD_MINMAX, GL_TEXTURE_MIN_LOD / MAX_LOD) is
a separate register (`:117-123`; section 4).

## 2. What we do

- The GL core hands the base level in `GlesTextureBind::base_level`
  (`gl::draw::bind_base_level`: an immutable texture clamps it to its last
  level, a mutable one with no image there binds 0, the texture being
  incomplete) and the chain from level 0 in `mip_levels`, already cut at
  GL_TEXTURE_MAX_LEVEL (`gl::draw::sampling_fields`).
- `texture::base_lod` makes BASELOD's base that level and its max
  `mip_levels - 1`, never below the base. GL_TEXTURE_MAX_LEVEL below the base
  level leaves a mipmap filter no level (the texture is incomplete and
  samples the black texel); a filter without mipmaps reads the base level
  alone, so the range is that one level.
- SIZE, LOG_SIZE_EXT, VOLUME and 3D_CONFIG are the base level's extent, as
  Mesa's; LINEAR_STRIDE and SLICE stay level 0's.
- The sixteen level addresses stay level 0's chain, placed as before; they
  run through the base level too where GL_TEXTURE_MAX_LEVEL cut the chain
  below it.

## 3. Where it does not apply

- `mipmap::tiled_sample` (a level draw of an owned mip chain) takes only a
  one-level binding (`mip_levels <= 1`), so its BASELOD base stays 0.
- History: a binding sampled from its tiled copy (`tiled_copy::lookup`: a
  vertex-stage or 64-bit-texel texture) had only `mip_levels` levels in the
  copy. With GL_TEXTURE_MAX_LEVEL below the base level the copy had no base
  level, and the base level's address was the copy's start (level 0). The copy
  is deleted: such a binding is sampled from its owned storage, and
  `fill_descriptor` (`src/vivante/texture.rs`) lays out at least
  `base_level + 1` levels, so the base level has its own address.
- The sampler's LOD range (SAMP_LOD_MINMAX) is not part of the descriptor;
  section 4 says how it is written.

## 4. The sampler's LOD clamp: SAMP_LOD_MINMAX

GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD go to the per-slot register
SAMP_LOD_MINMAX, beside SAMP_CTRL0/1, in `texture::write_sampler`. The word
is built by `samp_lod_minmax_word` as Mesa's etnaviv builds it
(`etnaviv_texture_desc.c:86-123`, `etna_lod_to_fixp58`).

- **Format.** Two 16-bit fields, the maximum in bits 0-15 (`samp_lod_max`)
  and the minimum in bits 16-31 (`samp_lod_min`), each an unsigned 5.8 fixed
  point value: 1/256 of a level per step. The largest value is 0xfff
  (`GC_SAMP_LOD_FP58_MAX`, 15 + 255/256 levels). The GL core already holds a
  bind's range in 1/256 of a level (`GlesTextureBind::LOD_ONE`, rounded
  down), so no further scaling is needed; Mesa truncates toward zero, which
  differs only for a negative maximum's last 1/256.
- **Clamping.** Each value is clamped to [-16, 15 + 255/256] levels, and
  only its low 16 bits enter the field. GL's default MAX_LOD of 1000
  therefore saturates to 0xfff. The minimum is never below 0: Mesa's GL core
  stores `MAX2(min_lod, 0)` ("Gallium doesn't allow negative numbers"), so
  GL's default -1000 and every negative MIN_LOD write 0. A negative maximum
  keeps its two's-complement low 16 bits.
- **Filter floor.** When the minification and magnification filters differ,
  the maximum is at least 4 (1/64 of a level), compared as an unsigned
  value as Mesa's `MAX2` does. This keeps the hardware from treating a
  mixed-filter sampler as magnification only.
- **Relative to the base level.** The range is relative to
  GL_TEXTURE_BASE_LEVEL, as GL's lambda is (ES 3.0.6 3.8.10.1). The word is
  written unchanged next to the descriptor's BASELOD (section 2), so a
  changed base level does not alter it, and GL_TEXTURE_MAX_LEVEL acts only
  through BASELOD's last level and `mip_levels`. The LOD clamp and the
  level range are two separate clamps; the sampler register does not name
  the last level (an earlier version put `(levels - 1) << 8` here, which
  clamped the same limit a second time and cut off the last level of a
  minified draw).
- **Which state wins.** `gl::draw` fills the bind with
  `es3::sampler_lod(unit)`, the sampler object's range when one is bound to
  the unit, else the texture's own (ES 3.0.6 3.8.2), and calls
  `GlesTextureBind::set_lod_range`, which sets `lod_set`. The back end sees
  only the resulting values; it does not know which object they came from.
- **No range given.** A bind with `lod_set == 0` (every ES 2.0 draw, which
  cannot set either value, and the back end's own draws from
  `GlesTextureBind::ZERO`) writes GL's defaults, min 0 and max 0xfff, the
  word this register held before it carried the range. GL's defaults
  written through `set_lod_range` give the same word.
- **128-bit bindings.** The companion slot takes the same word as its
  binding's slot, as Mesa writes it (`etnaviv_texture_desc.c:499-513`).

The PowerVR back end does not read the range (`pvr::texture`); this note is
about the vivante one only.
