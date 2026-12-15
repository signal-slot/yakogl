<!-- SPDX-License-Identifier: Apache-2.0 -->
# GC7000 texture descriptor: base level and level range

The GC7000UL (i.MX8MP, measured on the Armadillo-X2) texture descriptor
names the levels a sampler may read in one word, BASELOD: the base level
(bits 0-3) and the last level (bits 8-11). This note says how
`src/vivante/texture.rs` `build_descriptor` fills it and the words that go
with it, how `samp_lod_minmax` fills the sampler's LOD range
(GL_TEXTURE_MIN_LOD / MAX_LOD, section 4), and why. Citations are to Mesa 26.2.1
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
a separate register (`:117-123`).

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

- The two tiled paths (`mipmap::tiled_sample`, `backend::tiled_rt_sample`)
  only take a binding whose base level is 0, so their BASELOD base stays 0.
- A binding sampled from its tiled copy (`tiled_copy::lookup`: a vertex-stage
  or 64-bit-texel texture) has only `mip_levels` levels in the copy. With
  GL_TEXTURE_MAX_LEVEL below the base level the copy has no base level, and
  the base level's address is the copy's start (level 0), as before this
  change.
- The sampler's LOD range (SAMP_LOD_MINMAX) is section 4's.

## 4. The sampler's LOD range

GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD (the texture's, or the bound
sampler object's) reach the back end in `GlesTextureBind::lod_range`
(`gl::draw`, `set_lod_range`; GL's default (-1000, 1000) when neither was
set). `texture::samp_lod_minmax` packs them into SAMP_LOD_MINMAX as Mesa
does (`etnaviv_texture_desc.c:86-91`, `:117-123`):

- The minimum is first raised to 0, as the GL state tracker stores it
  (`main/samplerobj.c:702`, `main/texparam.c:811`).
- Each value is clamped to [-16, 15 + 255/256] and taken as signed 8.8
  fixed point, truncated toward zero, into its 16-bit half: the maximum in
  bits 0-15, the minimum in bits 16-31. GL's default maximum, 1000, is
  0xfff, the word this wrote for every binding before.
- The maximum is raised to 4/256 when the minification and magnification
  filters differ (Mesa's `max_lod_min`).
- The range is relative to BASELOD's base level (section 1), as GL's is to
  level_base, so it is not re-based.
- SAMP_LOD_BIAS stays 0: GL ES has no texture LOD bias (a shader's bias is
  the look-up's own), so Mesa's bias is always 0 there too.

The companion slot of a 128-bit binding takes the same word, as it takes
the rest of the sampler state.
