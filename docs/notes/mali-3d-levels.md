<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): 3D texture levels 1 and up, case 206 es3levels

Issue #32, plan #336 item `frame-3dlevels`. gl_test case 206 (`es3levels`)
FAILs on the NanoPC-T6, `first bad check 2 got 0x04602020 want 0x04602090`
(`tools/cts/log/2026-11-07-t6-step4a/README.md`): its 16x16x4 3D texture is
drawn right at level 0 and reads level 0's red (0x20) where levels 1 and 2
hold 0x90 and 0xf0. This note says how the levels reach the texture unit, and
how the descriptors differ from Mesa 26.2.1's.

## 1. The layout

`native_layered_textures` is false for this backend, so
`texture_alloc_storage_3d` (src/gl/texture.rs) makes the "grid" layout, for
this backend (`mip_level_align` 64) with one column, which is a stack:

- level 0 is `depth` slices of `w` x `h`, one under the other, at
  `chain_pitch` (rows of a multiple of 64 bytes);
- level l >= 1 starts on the next 64 bytes after level l-1 and has
  `max(depth >> l, 1)` slices of `max(w >> l, 1)` x `max(h >> l, 1)` on the
  same pitch.

`level_at` (src/mali/backend.rs) is that rule, and the texture unit reads
every level in place. Case 206's 16x16x4: pitch 64 bytes, level 0 at 0
(0x1000 bytes), level 1 (8x8x2) at 0x1000 (0x400), level 2 (4x4x1) at 0x1400.
`a_gl_volume_chain_is_read_in_place` (src/mali/backend_tests.rs) checks it
against the GL core's own `level_off` and the texels glTexImage3D was given.

A grid of several columns, the PowerVR's layout, does not fit this GPU: the
texture unit steps from a slice to the next by one stride, so every draw that
sampled a 3D texture copied it, and a slice begins part of the way into a row
of the grid, at no multiple of 64 bytes when it is narrow, where a render
target has to start on one (tools/mali/panfrost/tests/jm_volume_slice.rs;
issue #37636).

## 2. What the draw is given

`GlTexture::levels` stays 1 for a 3D texture of this layout, so
`sampling_fields` (src/gl/draw.rs) gives one level. The draw then gives this
backend, and only it, the levels a mipmap filter walks
(`native_vol::sampled_levels`: defined, held, capped by
GL_TEXTURE_MAX_LEVEL) and the filter's mip mode (tests/mali_3d_levels.rs).

## 3. The descriptors against Mesa 26.2.1

Mesa (`pan_sampled_texture_emit`, `emit_generic_plane`,
`M:panfrost/lib/pan_texture.c:410-416`; the shim's `texmore_206_vol`,
`tools/mali/testdata/texmore_206_vol.trace:353-404`) writes `Dimension 3D`,
`Depth 4`, `Levels 3`, LOD 0 to 2 and one plane a level. Its image is
U-interleaved 16x16 tiles; ours is linear, each level's slices one under the
other on 64-byte rows, the levels back to back on 64 bytes.

| Plane | Field | Mesa | Ours | Cause |
| --- | --- | --- | --- | --- |
| 1, 2 | Clump ordering | Tiled U-Interleaved | Linear | Mesa's tiles, our linear rows |
| 1, 2 | Row stride | 0x400 | 0x40 | a row of 16x16 tiles; one linear row |
| 1 | Slice stride | 0x400 | 0x200 | one tile row a slice; 8 rows of 64 bytes |
| 2 | Slice stride | 0x400 | 0x100 | the same; 4 rows of 64 bytes |
| 1 | Size | 0x800 | 0x400 | 2 slices of a tile row; 2 of 8 rows |
| 2 | Size | 0x400 | 0x100 | 1 slice of a tile row; 4 rows |
| 1 | Pointer | base + 0x1000 | base + 0x1000 | equal: level 0 is 0x1000 in both |
| 2 | Pointer | base + 0x1800 | base + 0x1400 | follows level 1's 0x800 tiled bytes; its 0x400 linear |
| 1, 2 | Width, Height, Clump format, Plane type | 8x8 / 4x4, RAW32, Generic | the same | |

Every other plane byte is equal. `a_volume_chain_s_levels_1_and_2_are_the_shim_s`
(src/mali/frame_tex_tests.rs) pins these per level (the texture descriptor's
`Levels`, `Depth` and maximum LOD too); `a_volume_chain_is_the_shim_s` keeps
pinning the whole table (sampler byte-equal, every plane).
