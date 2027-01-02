<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000: tiled-only texture storage

On the GC7000 an uncompressed texture, a colour renderbuffer that stores one
sample a pixel, a depth or stencil renderbuffer and the depth of a window are
each one resource the back end lays out, with no linear copy, as Mesa's
etnaviv keeps a resource: TILED for colour, SUPER_TILED for depth and
stencil, except a single-sampled window's or pbuffer's depth and stencil,
whose words are row-linear (`owned::window_depth_offset`; section 6 has the
exact list). This note is the design
(sections 1 to 5, issue #24, ROADMAP stage 4) and the code that carries it
(section 6).

Sections 1 to 5 were written before the code. They are kept for their
reasons and Mesa citations; their "today", their `file:line` numbers of this
tree and their list of pull requests are of that day. Section 6 is what the
tree does, and it holds where they differ.

> Removed code, named in sections 1 to 5 as it was then: the tiled twin
> `src/vivante/tiled_copy.rs`, the tiled shadows of colour targets
> `src/vivante/wide_target.rs` and `src/vivante/tiled_rt.rs` (with its knob
> `gc_tiled_rt`), the depth/stencil table `src/vivante/ds_cache.rs` and the
> depth view `src/vivante/depth_sample.rs` are all deleted (issue #24). What
> those sections say of them, their `tests/` files included, is history.

Sources: Mesa 26.2.1 etnaviv (`src/gallium/drivers/etnaviv/`, the tarball
under the dependency cache, not vendored in `third_party/`):
`etnaviv_resource.c` (`setup_miptree` :311-345, `etna_layout_multiple`
:352-404, `etna_resource_alloc` :460, `etna_resource_create` :553-606),
`etnaviv_texture.c` (`etna_resource_sampler_compatible` :209,
`etna_texture_handle_incompatible` :242-268), `etnaviv_transfer.c`
(`etna_texture_unmap` :200-290, `etna_texture_map` :293-520),
`etnaviv_tiling.c` (`etna_texture_tile` :67, `etna_texture_untile` :85, the
`_rgba32f` pair :137-158), `etnaviv_resource.h:91-94`
(`etna_resource_level_second_plane_offset`).

## What existed before (removed)

This section is history. The GL core kept every texture linear, and
`src/vivante/tiled_copy.rs` (removed) made a 4x4-tiled twin before each draw
of the layered, the 64/128-bit and the vertex-sampled 2D textures, the only
ones the texture unit could not read linear. The twin was a second, derived
copy: it had a 16 MiB budget, a 16-entry table and LRU eviction, it refused a
draw that wanted more entries (`gc-units-cube-mixed` and the other
`texture.units` cube cases), it was re-tiled every frame for terrain's vertex
maps (`gc-terrain-tiled-copy.md`), and its short-lived allocations broke up
the 128 MiB pool (`gc-pool-oom-cube4`).

## What Mesa does

Mesa starts a resource as TILED (`etna_resource_create`,
`etnaviv_resource.c:556`: `layout = ETNA_LAYOUT_TILED`) and, on a core that
can super-tile, makes depth and stencil (:572-576) and, where the texture
unit samples super-tiled, every format the resolve engine can tile
(:577-580, `etna_resource_hw_tileable`) SUPER_TILED; a 128-bit format stays
TILED (:593-594), and LINEAR is only for `PIPE_BIND_LINEAR`/scanout and
compressed formats (:596-600). This back end uses TILED for colour. A TILED
resource is laid out once (`setup_miptree`):
`padded_width = align(w_l, paddingX)`, `padded_height = align(h_l, 4)`,
`stride = padded_width * bpp`, `layer_stride = stride * padded_height`,
`size = array_size * layer_stride` (twice that for 128-bit), and the next
level starts `align(size, 64) * depth_l` on. `paddingX` is 16 with
`rs_align`, which holds for every resource of a core without the BLT engine
that has TEXTURE_HALIGN (the GC7000UL, `layout.rs` `padding`), and then the
sampler's HALIGN is SIXTEEN (:385-387). There is no linear copy: a CPU
write maps the level, writes into a staging buffer and tiles it in on unmap
(`etna_texture_unmap`, :233-253, `etna_texture_tile` or the `_rgba32f`
pair), or, for an RS-compatible format with HALIGN SIXTEEN, blits through
a linear temporary resource (:350-406 on map, :224-232 on unmap). A read
untiles the same way (:456-519). A render target that is not
render-compatible gets a `render` resource and is copied into the texture
before sampling (`etna_update_sampler_source`, `etnaviv_texture.c:162-180`);
on this core TILED is render-compatible, so the PE renders into the texture
itself.

## 1. Which textures become tiled-only

**Decision: every uncompressed colour texture is TILED (Mesa too lays none
of them out linear, but super-tiles those the resolve engine can tile),
reached in two steps; the class list is only the order of the steps.**

The class predicate of today depends on state that changes under a
texture's feet: `mip_levels` (a later glTexImage of level 1 makes a
one-level cube a chain), `incomplete`, and whether the vertex stage samples
it (known per draw, never at allocation). A storage layout has to be chosen
when the storage is allocated and kept until it is released, so the
predicate may read only what fixes the allocation: the target, the format
and the size. With that restriction the class list becomes

- step A: every cube, 2D array and 3D texture of an uncompressed colour
  format, whatever its level count (a one-level POT cube costs the same
  tiled as linear, `align4` and `align16` of a POT width >= 16 being the
  width), and every texture of 64-bit or 128-bit texels, whatever its type;
- step B: every other uncompressed colour 2D texture.

Step B is the vertex-sampled 2D class: no predicate fixed at allocation can
tell which 2D texture a vertex shader will sample, and the alternatives are
worse. A twin for it is what this design removes; moving a texture from
linear to tiled at its first vertex-stage sampling changes `base_gpu` behind
the GL core and needs every reader to cope with a texture whose layout
changes mid-life. After step A, every path a 2D texture would take is
already built for a tiled resource (CPU tile and untile of a rectangle, the
PE rendering into a TILED level, the tiled GPU mip chain), so step B adds no
mechanism, only the predicate. The two-step order keeps the change that
fixes today's wrong results (the layered and wide classes) apart from the
one that touches every ES 2.0 texture.

Why the whole rule and not the class list alone: the class list keeps two
layouts forever, so every write and read path of the table below carries
both arms anyway; the hooks are the same either way. Mesa's TILED descriptor
is then this back end's for every texture (one descriptor shape, the one the
`tools/vivante` golden streams hold), and a 2D
render target is TILED, which is the precondition of early depth and of
the colour TS that `docs/notes/gc-tiled-wire.md` W3-W9 builds through a
shadow: the shadow becomes the texture.

Left linear, as in Mesa or because another plan owns them:

- compressed formats (ETC1/ETC2/EAC): their block grid is already the
  texture unit's padded step;
- depth and depth-stencil textures: their storage and their sampling are
  `ds_cache.rs`, `depth_sample.rs` and `depth_format.rs` (all three deleted
  since, issue #24); `GLES_TEXFMT_DEPTH_COPY` stays as it is;
- EGLImage-backed and external textures (`GlTexture::external`): their
  storage is shared with something that reads it linear. That is the design's
  answer for all of them; today an image made from an owned texture or
  renderbuffer carries the tiled layout (`EglImage::tiled`), and only external
  storage without one is read linear (section 6);
- the window surface and renderbuffers: not textures.

The layout is Mesa's TILED with `rs_align`: 16x4 padding, HALIGN SIXTEEN, at
every level of every class. One layout for CPU-tiled, RS-tiled and
PE-rendered levels, so no level ever needs re-laying when a texture first
becomes a render target. The twin used 4x4 padding and HALIGN FOUR; HALIGN
SIXTEEN was used only for one-level 2D twins the RS made and for W11's 2D
chains (knob off), and
the layered chains are sampled under FOUR. That is the one layout fact this design takes
from Mesa unmeasured: whether the texture unit steps a layer of level `l` by
`align16(w_l) * align4(h_l) * bpp` under HALIGN SIXTEEN, as it steps
`align4(w_l) * align4(h_l) * bpp` under FOUR. Mesa's descriptor relies on
it (SLICE is level 0's `layer_stride`, the hardware derives the rest). The
tiled-alloc-upload pull request makes the layout one function with the
padding as its only parameter, and the X2 session (plan step 3) checks it
with the texture.mipmap.cube, 2d_array and 3d images; should it fail, the
layered classes fall back to 4x4/HALIGN FOUR and render into a level
through the RS from a 16x4 window, as today's `rs_fits` twin does.

## 2. Every place the GL core writes or reads texels

Every row is a path through `src/gl/` (unless named otherwise) that moves a
texture's texels, with where it reaches a tiled-only ("owned") texture
after the change. "Owned" below means a texture whose storage layout the
back end chose (section 3, `owned_layout`); every other texture, and every
texture on the V3D, the PowerVR and the Mali, keeps today's path unchanged.

The GL core's helpers that every CPU write goes through first:
`settle_texture` (`texture.rs:1014`: `flush_clear_into` :970,
`resolve_depth` :795, `ensure_storage` :885, the wait for pending kicks
:1029-1031, `chain_back` :994, `storage_back` :1007, then `stamp_texels`
:761), and the one CPU writer of texel rectangles, `texture_write_rect`
(`texture.rs:2590`; destination `level_off[l] + ((y + j) * pitch + x) * bpp`
with the pitch of `level_row_pitch` :2573; straight into `t.mem.cpu`, or
the OSAL's `gpu_write` with no CPU view, then `cache_flush` of the rows).
The render stamp is not on the texture: `framebuffer::TARGET_USE`
(`framebuffer.rs:116`, `stamp_target_use` :238, `texture_target_use` :314);
`content_gen` moves only on a CPU write.

| # | Path | Where (file:line) | How it reaches an owned texture | What the GL core still assumes |
|---|---|---|---|---|
| 1 | glTexImage2D, glTexImage3D | `tex_image_2d` `texture.rs:3124` (alloc :3261/:3319, relayout :3256/:3347, settle :3448, write :3454, `note_uploaded` :3459); `tex_image_3d` :6141, `tex_image_3d_level` :5997, alloc :6229, write through `tex_sub_image_3d` :6301 | The allocation asks `owned_layout` (section 3) for bytes, alignment and every level's offset, row pitch and layer stride, and takes those instead of `chain_layout_npot` :2101 / `texture_alloc_storage_3d` :1829. The data goes through `write_texels`: a CPU tile of the rectangle (item tiled-texels' module). A cube face is a layer index, not `face * lh` rows (:3453). | `level_off[]` stays the GL core's table (filled from the layout); nothing indexes rows of an owned level. A fresh upload still skips `settle_texture`. |
| 2 | glTexStorage2D, glTexStorage3D | `texture.rs:7064` (alloc :7123/:7125), :7157 (3D :7209, array :7229) | `owned_layout` as in row 1; the clear of new storage (`context::clear_storage`, a memset of the whole allocation) is layout-blind and stays. | None beyond row 1. |
| 3 | glTexSubImage2D, glTexSubImage3D | `glTexSubImage2D` `texture.rs:3486` (settle :3577, write :3581, face offset :3587); `tex_sub_image_3d` :6311 (settle :6403, per slice `slice_origin` and write :6414-6427) | `write_texels` of the rectangle at (level, layer): CPU tile. The kicks that read or render the texture are waited for by `settle_texture` as today, so a CPU write into the resource in place is safe (Mesa's unmap tiles in place too, `etnaviv_transfer.c:233-253`). | The wait in `settle_texture` covers sampling kicks (`samples_texel_copies` is false on this back end, `backend.rs:5615`): without the twin a sampling kick reads the storage itself, which is what that wait is for. |
| 4 | PBO unpack | `unpack_source` `texture.rs:2497`, `buffer::pixel_buffer_resolve` `buffer.rs:717` (CPU pointer :750) | The PBO is only the source pointer of `write_texels`; unchanged. | The buffer's CPU view is current (no invalidate, no wait), as today. |
| 5 | Compressed TexImage / TexSubImage, ETC decode | `compressed_tex_image` `texture.rs:4424` (alloc :4477, `texture_write_blocks` :4047), `compressed_tex_sub_image` :4762; decode `texture_write_decoded` :4206, `texture_write_etc1` :4645 | Compressed storage is not owned. A format the GL core decodes at upload (ETC2 to RGBA8 and the like) is an uncompressed texture by then and takes row 1/3 (`write_texels`). | Block rows (`compressed_chain_layout` :3992) unchanged. |
| 6 | glCopyTexImage2D, glCopyTexSubImage2D, glCopyTexSubImage3D | `texture.rs:3626` (settle :3733, copy :3741), :3747 (settle :3821, copy :3830), :6604 (settle :6707, `slice_origin` :6717, copy :6721); all through `texture_copy_from_fb` :2897 (`read_pixels_sync` :2932, `framebuffer::read_pixels` :2944, `texture_write_rect` :2990) | Destination: `write_texels` (row 3). Source: when the read framebuffer's colour attachment is owned, `read_pixels` reads through `read_texels` (row 11). An RS copy (tiled or linear source to a tiled destination, 4-byte formats, 16x4 windows) is a later speed-up, not needed for correctness. | The 1024-pixel chunks of the source stay; only the two ends change. |
| 7 | glGenerateMipmap, GPU | `glGenerateMipmap` `texture.rs:5056`, `backend::generate_mipmap` :5206 (`src/core/backend.rs:2000`, `mipmap.rs` `gc_generate_mipmap` :726); `Whole` sets `chain_in_backend` :5209; binding from `draw::texture_bind_2d` `draw.rs:1012` | The binding says owned (section 3, `GlesTextureBind::owned`): `chain_gpu` (`mipmap.rs:611`) draws level `l` into the resource's level `l` as a TILED target (the W11 `LevelSurf`s of `tex_layout::tiled_chain`, which is this layout) sampling level `l - 1` tiled. No tile-in, no `tiled_to_linear`, no `storage_rewritten`. `gc_return_mipmap_chain` :780 is the wait alone. | The GL core runs no `settle_texture` and no `stamp_texels` before it (only `flush_clear_into` :5199); `texture_bind_2d` gives `target_kick` 0 and `bytes` of one layer. The owned arm must not depend on either (it waits for renders of level 0 through the kick order, as the linear arm does). |
| 8 | glGenerateMipmap, CPU | `texture.rs`: `owned_generate_mipmap` (2D, cube, array) and `generate_mipmap_3d` (3D), both through `owned_filter_levels` | Each level is made from the one before, layer (or 3D slice) by layer, a few rows at a time: `read_texels` of the source rows into one heap buffer, the box filter (`mip_box_row`), `write_texels` of the new rows. The buffer holds only those rows, never a whole level, and is freed before the call returns. | The filter's own arithmetic stays linear, on the buffer. |
| 9 | Render to texture: attach | `glFramebufferTexture2D` `framebuffer.rs:2496` (layer = face :2557, `chain_back` :2562, `widen_for_render` :2564 = `texture.rs:1583`), `glFramebufferTextureLayer` :2609 (`set_attachment` :2666); address `attachment_storage` :540 (stacked: `level_off[l] + layer * lh * pitch * bpp` :703; 3D grid `grid_slice_target` :680, `texture.rs:2038`) | For an owned texture the address is `level_off[l] + layer * layer_stride[l]` and the pitch `level_pitch[l]` from the layout (a 3D slice is a layer of its level), and the target is marked TILED (`GlesDrawTarget::tiled`, section 3). `widen_for_render` (narrow L/A/LA to RGBA8, a CPU copy of the whole storage) re-lays the owned texture through `read_texels`/`write_texels`. | `attachment_storage`'s `storage_holds_at` bound check uses the layout's level size, not `pitch * rows`. |
| 10 | Render to texture: draw, glClear, glClearBuffer* | `attachment_loc` `framebuffer.rs:1596`, `fb_target_pitched_n` :1689, `fb_target_n` :1709, `fb_target_cpu_n` :1775, `draw::resolve_target` `draw.rs:3052` (`target_gpu`/`target_cpu` :3058-3062), `restamp_draw` :784; clears `state.rs:203`, `es3.rs:1437`, `emit_pending_clear` `draw.rs:3707` | The PE renders into the TILED level in place, under SINGLE_BUFFER(2), with the words `wide_target.rs` used for its 64-bit shadow and `tiled_rt.rs` for its 32-bit one when this was written (both modules are deleted; PE_COLOR_STRIDE the padded row, `layout::stride`; a super-tiled depth surface beside it): the shadow becomes the resource, so no tile-in and no copy back. A clear is a draw (the clear quad) or an RS fill with a TILED destination. A draw that mixes an owned target with a linear one gives the linear ones a tiled shadow, as `wide_targets` does for a 64-bit one today, until step B makes every colour texture owned. | `target_cpu` (`draw.rs:3058-3062`) is a linear CPU view of the target for the CPU fallbacks; for an owned target it is null and those fallbacks refuse. `take_pe_order` (`texture.rs:1253`, the R/B swap of the whole storage before a render, :1282) swaps bytes inside each 4-byte texel and is layout-blind: it stays. |
| 11 | glReadPixels from a texture FBO (and PBO pack) | `glReadPixels` `framebuffer.rs:3506`, `read_pixels_sync` :3627, `gpu_idle_for_cpu` :3686 (`storage_back` :3705), `read_pixels` :3730 (invalidate :3645, row copies :3876/:3922, `gpu_read` :3925), PBO pack :3588/:3606 | `read_texels` of the rectangle at the attachment's (level, layer): a CPU untile after the kicks are waited for (`gpu_idle_for_cpu`, as today). An RS untile through a linear temporary (Mesa's map path, `etnaviv_transfer.c:350-406`) is the speed-up for large 4-byte reads. | The wait is the GL core's, unchanged; the invalidate moves into the hook (it knows which bytes it reads). |
| 12 | glBlitFramebuffer, colour | `blit.rs` `attachment_image` :169, `blit_framebuffer` :1304, `gpu_idle_for_cpu` :1498, `blit_colour` :857 (invalidate :871/:883, per-pixel `load` :565 / `store` :588 at `pixel_off` :558, `write_back` :885, `note_blit_written` :887 = `texture.rs:1054`) | An owned source level is untiled into a linear scratch of the source rectangle (`read_texels`), an owned destination is read the same way, blitted on the scratch, and tiled back (`write_texels`). | `pixel_off` stays linear, on the scratch. |
| 13 | glBlitFramebuffer, depth | `copy_depth` `blit.rs:1149` (`resolve_depth` :1183/:1188, texels :1190/:1213, `ensure_storage_at` :1458) | Not owned (depth textures stay linear, section 1). | Unchanged. |
| 14 | CPU sampling in transform-feedback capture | `tf_capture.rs` `resolve_sampler` :1276 (settle :1328, invalidate :1337), `bound_of` :1347 (`level_off`/pitch :1389-1429), texel fetch :813/:825; `settle_for_read` :1479 (`storage_back` :1500) | The levels it fetches from are untiled into scratch first (`read_texels`), then fetched linear. | `settle_for_read` calls `storage_back` but not `chain_back` (a GPU chain could be pending there, today too); the owned path needs `chain_back` there, since `return_mipmap_chain` is its wait. |
| 15 | Re-layout keeping levels | `relayout_keeping_levels` `texture.rs:1678` (:1730/:1752), `relayout_3d_keeping_levels` :1912 (:1953/:1976), `grow_npot_chain` :1536 | Old levels read with `read_texels` from the old layout, written with `write_texels` into the new storage, level by level. | The copies are in `level_off` terms; the owned arm swaps the row loops for the two hooks. |
| 16 | EGLImage of a texture, texture of an EGLImage | `image_of_texture` `egl.rs:2727` (face offset :2756-2766), `texture_attach_external_pitched` `texture.rs:5815` | Step A: an owned texture (layered or wide) as an EGLImage source is refused (`EGL_BAD_MATCH`); the importer reads it linear. Step B (2D owned) has to carry the layout in the image so the importing texture is owned with the same layout. External (imported) storage is never owned. | The image's consumer reads rows with a pitch. |
| 17 | `storage_back` / `storage_current` | hook `src/gl/hooks.rs:140`; only caller `storage_back` `texture.rs:1007` (2D only, :1009); its callers `settle_texture` :1040, `gpu_idle_for_cpu` `framebuffer.rs:3705`, `settle_for_read` `tf_capture.rs:1500` | Nothing to write back for an owned texture: the resource is the only copy. W10's `RsNewer` shadows and W11's chains disappear with it (their arms in `storage.rs:52-63` go in the retirement pull request). | `storage_back` stays for the V3D's lazy raster store. |
| 18 | Debug dumps | `dump_cube_atlas` `draw.rs:4594` (:4665), `dump_bound_texture` :4727 | `read_texels` into the dump's buffer. | Debug only. |
| 19 | Sampling (back end) | `build_common` `draw.rs:4874` (`base_gpu` :5634, `content_gen` :5636, `target_kick` :5637, `cpu` :5641, `stride_texels` :5645); `src/vivante/texture.rs` `fill_descriptor` :465 | The descriptor of an owned binding is built from the layout: TILED, HALIGN SIXTEEN, LINEAR_STRIDE the padded row, SLICE level 0's layer stride, each level's address `base_gpu + level_off[l]` (plane 1 at `+ size_l * depth_l / 2` for 128-bit). The twin is not asked. | `stride_texels` is not used by an owned descriptor. |

Not affected: the PowerVR's native cube/array/volume copies
(`native_cube.rs:280-306`, `native_array.rs:271-300`, `native_vol.rs:387-406`;
the GC7000 has `native_layered_textures`, `backend.rs:5547`, and never
reaches them), glInvalidateFramebuffer (touches no texels), and the depth
paths of rows 9-13 (`stamp_depth_target`, `depth_seed` `texture.rs:1082`).

Defects this map found in the code of its day, not part of this design: the
first three have since been closed by item gl-chain-back (`chain_back` is
now called in `settle_for_read` (`tf_capture.rs`), in
`glFramebufferTexture2D` and `glFramebufferTextureLayer` for a level above 0
(`framebuffer.rs`) and in `blit.rs`'s colour destination); `take_pe_order`
still swaps the whole storage without `chain_back`.

## 3. The hooks the GL core needs

Today `src/gl/hooks.rs` has one storage hook, `storage_current`;
`generate_mipmap`, `return_mipmap_chain` and `texture_released` are entries
of the back end's C table (`src/core/backend.rs:2000`, :2009, :1918), and
`storage_back`/`chain_back` are GL-core wrappers (`texture.rs:1007`, :994).
The new entries go into `BackendHooks` (`src/gl/hooks.rs:19`), each with a
wrapper beside the existing ones and a stand-in in `stand_in::HOOKS`. The
V3D, the PowerVR and the Mali (`src/v3d/hooks.rs:17`, `src/pvr/hooks.rs:17`,
`src/mali/hooks.rs:17`) answer "not owned" and nothing else changes for
them.

```rust
/// One level's place in a layout the back end owns: bytes from the
/// storage's base, the row pitch in bytes the PE and RS address it with,
/// and the step from one layer (cube face, array layer, 3D slice) to the
/// next.
pub struct OwnedLevel { pub off: u32, pub pitch: u32, pub layer_stride: u32 }

/// A storage layout the back end owns: the bytes and base alignment the GL
/// core allocates, and every level.
pub struct OwnedLayout { pub bytes: u32, pub align: u32, pub levels: u8,
                         pub level: [OwnedLevel; CAP_MIP_LEVELS] }

/// A rectangle of one layer of one level.
pub struct TexelRect { pub level: u8, pub layer: u32, pub x: u32, pub y: u32,
                       pub w: u32, pub h: u32 }

/// Does the back end own the layout of a texture of this target, format,
/// size and level count? None: the GL core's linear chain, as today.
pub owned_layout: fn(type_: GlesTexType, texfmt: u8, w: u32, h: u32,
                     layers: u32, levels: u8) -> Option<OwnedLayout>,
/// Write `r` of owned texture `b` from `src` (rows `src_pitch` bytes
/// apart, texels of `b.format`): the back end places them in its layout.
pub write_texels: unsafe fn(b: &GlesTextureBind, r: &TexelRect, src: *const u8,
                            src_pitch: u32),
/// Read `r` of owned texture `b` into `dst` (rows `dst_pitch` bytes apart).
/// The GL core has waited for the kicks that write it.
pub read_texels: unsafe fn(b: &GlesTextureBind, r: &TexelRect, dst: *mut u8,
                           dst_pitch: u32),
```

As built (`src/gl/hooks.rs`): the three structs are `OwnedLevel`,
`OwnedLayout` and `TexelRect` (`TexelRect` is re-exported as
`backend::TexelRect`), `OwnedLayout::level` is
`[OwnedLevel; CAP_MIP_LEVELS]`, and the wrappers `hooks::owned_layout`,
`hooks::write_texels` and `hooks::read_texels` carry the entries' names;
the last two are `unsafe fn` (the caller vouches for `src`/`dst`, `r` and
the CPU view in `b`).

Defaults: `owned_layout` answers `None` (`hooks::owns_no_layout`, the
stand-in and the three other back ends); `write_texels`/`read_texels` are
never called for a texture that is not owned, and the other back ends' entries
do nothing.

`owned_layout` is asked where `storage_layout` (`texture.rs:2248`) and
`texture_alloc_storage_3d` (:1829) are, and only with arguments fixed by
the allocation, so the answer is the same for the texture's life. The GL
core keeps no copy of the answer (`GlTexture` has no room, its size is part
of the C ABI): `texture::owned_layout_of` asks again with the texture's
target, format, size, layers and `chain_levels`, and fills `level_off` from
the layout at allocation (`owned_or`). The decision travels in two new
fields, which are not hooks:

- `GlesTextureBind::owned: u8` (`src/core/backend.rs`, offset 7): the back
  end builds an owned binding's descriptor from its own layout (row 19) and
  `generate_mipmap` draws an owned chain tiled (row 7);
- `GlesDraw::target_tiled: u8`, a bit mask (bit `k`: `targets[k]`, bit 0 the
  frame's own target, is rendered TILED in an owned layout: a level of an
  owned texture or a renderbuffer, and for bit 0 also the render resource of
  a linear external image; `target_cpu` null; row 10). It is a field of
  `GlesDraw`, not of `GlesDrawTarget` as first written.

Every struct literal of the two in `tests/` and `src/` needs the field
(`grep -rl 'GlesTextureBind {' tests src`, likewise `GlesDraw {`): most use
`..ZERO`, which gives 0, not owned.

No `owned` hook for the wait: `settle_texture` and `gpu_idle_for_cpu`
already wait for every kick that samples or renders the texture before a
CPU access, and `storage_current` stays what it is for the V3D. The CPU
tile/untile itself is the item tiled-texels' pure module (a rectangle of
one layer of a 4x4-tiled level at any row pitch, the two-plane split of
128-bit texels), which the Vivante arms of `write_texels`/`read_texels`
call.

## 4. Memory

The pool is the 128 MiB carve-out the GL core and the back end allocate
textures, frame arenas and depth surfaces from. Bytes per texture, from the
layouts alone (linear: `chain_layout_npot` with one chain pitch and 64-byte
levels; twin: the removed twin's `copy_layout`; owned: Mesa's `setup_miptree` with
16x4 padding):

| texture | linear storage | twin (today, per draw) | today, both | owned |
|---|---|---|---|---|
| 256x256 cube, 9 levels, RGBA8 | 3.0 MiB | 2.0 MiB | 5.0 MiB | 2.0 MiB |
| 256x256 cube, 9 levels, RGBA16F | 6.0 MiB | 4.0 MiB | 10.0 MiB | 4.0 MiB |
| 256x256 cube, 9 levels, RGBA32UI | 12.0 MiB | 8.0 MiB | 20.0 MiB | 8.0 MiB |
| 512x512 cube, 10 levels, RGBA4444 | 6.0 MiB | 4.0 MiB | 10.0 MiB | 4.0 MiB |
| 32x32x32 3D, 6 levels, RGBA8 | 252 KiB | 146 KiB | 398 KiB | 150 KiB |
| 256x256 2D, 1 level, RGBA8 (a vertex map) | 256 KiB | 256 KiB | 512 KiB | 256 KiB |
| 16x16 cube, 5 levels, RGBA8 | 11.6 KiB | 8.6 KiB | 20.3 KiB | 13.5 KiB |

Two effects, both from the layout:

- **The linear chain is the larger copy, not the twin.** With one pitch for
  the chain (level 0's, `texture.rs:2126-2131`), level `l` costs
  `pitch * h_l` rows of level 0's width, so a POT chain costs twice level 0
  and a 3D chain keeps level 0's depth at every level. The owned chain
  costs level 0 times 4/3 plus the 16x4 padding of the levels under
  16x4. A mipmapped layered texture therefore takes about two thirds of its
  linear storage alone, and about 40 % of what linear plus twin take now;
  only tiny chains (the 16x16 cube) grow over linear, by the padding of
  their last levels, and stay under linear plus twin.
- **No allocation lives shorter than its texture.** Today a twin is
  allocated at a draw, freed at an eviction or when its key moves, and
  allocated again, between the long-lived textures of the session. When
  `gc-pool-oom-cube4` was recorded the pool merged a freed block with one
  neighbour only and gave back to the bump only the newest allocation; it
  now merges with both and gives back every free block that ends at the
  bump (`driver/src/vivante/gc_render_pool.h`). An owned texture is one
  allocation from glTexImage/glTexStorage to its release, as in Mesa.

Why `texture.units.all_units.only_cube.4` then fits: the case's cube that
was refused is the 256x256 9-level RGBA32UI one, 12.0 MiB of linear
storage; owned it is 8.0 MiB, and its draw allocates nothing more (no twin
for any of its cubes, no 16 MiB of twins held over the budget by `held`).
Every cube of the case shrinks the same way, so the case's live texture
bytes are about two thirds of its linear storage and the bytes allocated
per draw drop to zero. The pool's own fragmentation is apart from this:
`driver/src/vivante/gc_render_pool.h` now merges a freed block with both
neighbours, but free blocks between live ones stay apart. The X2 slices under
`tools/cts/log/` run `texture.units.all_units.only_cube.4` to its end with a
Pass.

Alignment cost: a texture of 64-bit or 128-bit texels starts on a page
(`owned_layout`'s `align` 4096, `WIDE_BASE_ALIGN`), and so does super-tiled
depth/stencil storage (`SUPER_BASE_ALIGN`, section 5); TILED colour of texels
below 8 bytes starts on 64 bytes (`BASE_ALIGN`). The GL core's allocation
honours `align`, with no skip inside a larger block as the twin had: at most
4 KiB for each allocation on a page.

## 5. The pull requests, in order

Each is one small issue/24 pull request with its own tests (each new host
test with the header `//! gate: test host-test,gpu-vivante,shaderc-online`),
no edit of `tools/check.sh` or a `check.rows` file, and none of the files
other plans still change (`tests/gc_tiled_rt.rs`, `src/vivante/rs_interp.rs`,
`depth_dump.rs`, `ts_probe.rs`, `depth_sample.rs`,
`src/shaderc/online/vivante/**`, `src/shaderc/online/abi.rs`, `src/pvr`,
`src/v3d` and `src/mali` apart from their one-line hook defaults).

| # | Item | What | Files |
|---|---|---|---|
| 0 | tiled-texels (ready, in parallel) | Pure CPU tile and untile of a rectangle of one layer of a TILED level at any destination pitch, 16x4 or 4x4 padding, 1/2/4/8-byte texels and the 128-bit two-plane split; tested against a texel-by-texel reference. | new `src/vivante/tiled_texels.rs`, `src/vivante/mod.rs`, a new host test |
| 1 | gl-texel-hooks | `owned_layout`, `write_texels`, `read_texels` in `BackendHooks` with their wrappers and stand-ins; `GlesTextureBind::owned`, `GlesDrawTarget::tiled` and the main target's; the GL core asks `owned_layout` at allocation and routes rows 1-3, 6, 8, 9, 11, 12, 14, 15, 16, 18 through the two texel hooks for an owned texture. Every back end answers "not owned", so nothing changes in any stream. | `src/gl/hooks.rs`, `src/gl/texture.rs`, `src/gl/framebuffer.rs`, `src/gl/blit.rs`, `src/gl/tf_capture.rs`, `src/gl/draw.rs`, `src/gl/egl.rs`, `src/gl/context.rs`, `src/core/backend.rs`, the four `hooks.rs`, the struct literals in `tests/` |
| 2 | tiled-alloc-upload | The Vivante `owned_layout` for step A's classes (layered uncompressed, 64/128-bit texels): Mesa's layout, 16x4, HALIGN SIXTEEN, 64-byte levels, 3D depth halving, 128-bit planes, page base for wide texels; `write_texels`/`read_texels` on item 0's module; `fill_descriptor` builds an owned binding's words from the layout. The twin stops being made for an owned binding (`wanted` false for it) but is not deleted yet. | `src/vivante/hooks.rs`, new `src/vivante/owned.rs` (the layout), `src/vivante/texture.rs`, the twin's module (`wanted`), tests: `tests/es3_gc_units_cube.rs`, `tests/es3_tex3d_lod_addr_gc.rs`, `tests/es3_tex3d_wide128_gc.rs` and the `es3_wide128_*_gc.rs` / `es3_formats_gc.rs` / `es3_r32_gc.rs` / `gc_depth_view_golden.rs` tests that call the twin's module rewritten to the owned layout in the same commit |
| 3 | tiled-render | Render into an owned level, face or slice: the PE TILED under SINGLE_BUFFER(2) at the layout's address and pitch, depth super-tiled beside it, clears with a TILED destination; a mixed draw's linear targets take a tiled shadow; CopyTex* keeps its CPU path (row 6) through the hooks. | `src/vivante/backend.rs` (target words, `tiled_rt_spec`'s arm), `src/vivante/wide_target.rs` (its words, not its shadow, for an owned target), `src/vivante/rs_clear.rs` if a clear needs it, a new host test |
| 4 | tiled-mipmap | `gc_generate_mipmap` for an owned binding: levels drawn into the resource tiled (W11's `LevelSurf`s on this layout), no tile-in, no untile, `return_mipmap_chain` a wait; the GL core's CPU filter for an owned texture through scratch (row 8, in item 1). Cubes and arrays get the GPU chain too only if the same draw serves a layer (an extension, not required). | `src/vivante/mipmap.rs`, a new host test |
| 5 | tiled-readback | `read_texels` used by glReadPixels, the blits and transform-feedback capture on an owned texture, after the GL core's wait; host tests that read back each class at every level and layer. | `src/vivante/hooks.rs` arm, a new host test |
| 6 | tiled-vs2d | Step B: `owned_layout` answers for every uncompressed colour 2D texture too (external storage excepted), so a vertex-sampled 2D texture is sampled from its own TILED storage; `wanted_vs` goes; the EGLImage of an owned 2D texture carries its layout (row 16). | `src/vivante/hooks.rs`, `src/vivante/owned.rs`, the twin's module, `src/gl/egl.rs`, the twin's frame-reuse test (rewritten: no copy, the vertex map read in place) and the terrain host tests |
| 7 | retire-twin | Delete the twin's module whole (`BUDGET`, `ENTRIES`, `held`, `victim`, `lru_idle`, `prepare`, `emit_pending`, `recorded`, `storage_rewritten`, `lookup`, `release_all`) and its calls (`backend.rs:4191`, :4804, :4989, :5050; `mipmap.rs:633`; `texture.rs:469`, :566, :613, :730; `tiled_rt.rs:668`; `wide_target.rs:225-229` moves `second_plane_offset` into the layout module); W10's `RsNewer` and W11's chain tables for an owned texture; the tests that pinned twin behaviour (`backend_tests.rs:5807-5820`). | the twin's module (deleted), `src/vivante/backend.rs`, `src/vivante/mipmap.rs`, `src/vivante/texture.rs`, `src/vivante/tiled_rt.rs`, `src/vivante/wide_target.rs`, `src/vivante/storage.rs`, `src/vivante/backend_tests.rs`, `src/vivante/mod.rs` |
| 8 | units-test | A host test of the shapes that failed: sixteen cubes and a vertex texture in one draw (refused today by the 16-entry table), and the pool bytes of `only_cube.4`'s textures owned against linear. | `tests/gc_tiled_storage_units.rs` |

(Section 6 says, path by path, which function carries each row of section 2
today and what is still to come.)

Items 2 to 5 need item 1; 6 needs 2 to 5; 7 needs 6; 8 can follow 2 (its
first half) and 6 (the vertex texture). Then the X2 session (plan step 3,
on the Armadillo-X2 standing in for the Verdin i.MX8MP): the texture.units,
texture.size.cube, texture.mipmap/filtering cube, 2d_array and 3d images,
gl_test and glmark2 terrain, from one origin/main commit with items 1 to 7.

### Hard constraints every item keeps

- **64-byte level alignment.** Every level starts on 64 bytes from the base
  (`GC_TEXDESC_LOD_ALIGN`; Mesa's `ETNA_PE_ALIGNMENT`, which the PE needs to
  render into a level). With 16x4 padding every layer stride is a multiple
  of 64 as well, so a face or slice the PE renders into is aligned too.
- **Page alignment of 64-bit texels.** A texture of 8-byte texels (and the
  128-bit planes) starts on 4096 bytes: the texture unit misread a LINEAR
  RGBA16F texture off a page (gl_test 44's probes); the owned layout
  keeps the base on a page for every wide texture, whatever the layout
  would allow.
- **Page alignment of super-tiled depth/stencil.** Owned SUPER_TILED D24S8
  storage starts on 4096 bytes (`SUPER_BASE_ALIGN`). At a base 64 bytes off a
  128-byte boundary the rasteriser's early depth test and the pixel engine's
  late depth/stencil stage address a pixel at different bytes, so depth one
  of them wrote is read wrongly by the other. 128 bytes was measured on the
  Armadillo-X2 (GC7000UL) to be enough; a page is what Mesa's etnaviv uses.
- **The two-plane 128-bit layout.** A 128-bit level is laid out as its
  G32R32 twin's, twice the size: plane 0 every layer's R,G halves, plane 1
  the B,A halves from `size_l * depth_l / 2` (Mesa's
  `etna_resource_level_second_plane_offset`), the companion descriptor's
  level addresses moved there (`vivante/texture.rs`). The CPU tiles and
  untiles it in halves (`tiled_texels::tile_rect_planes`).
- **HALIGN SIXTEEN for RS-made and PE-made levels.** A level the RS or the
  PE writes is padded to 16x4 and the descriptor says HALIGN SIXTEEN
  (`layout::padding` with `rs_align`). The owned layout
  (`owned::owned_layout` at `owned::PAD_X`) uses it for every level so no
  level is re-laid when a texture becomes a target; the X2 slices under
  `tools/cts/log/` show the layer step under it for layered chains
  (section 1).
- **3D depth halving.** A 3D level `l` holds `max(depth >> l, 1)` slices,
  each `layer_stride_l` on, and the next level starts
  `align(layer_stride_l, 64) * depth_l` on (`setup_miptree`,
  `tiled_texels::volume_tiled_layout`); a cube's faces and a 2D
  array's layers are the same at every level. `3D_CONFIG` and SLICE stay
  level 0's, as today.

## 6. As built: the code and the test of each path

Owned tiled storage is the only path under the GC7000's table. There is no
tiled twin, no budget, no table of copies, no switch and no copy of depth.
Look a name up by grep; rows are those of section 2.

### What is owned

`vivante::owned::layout_of` (`src/vivante/owned.rs`) is the rule, asked by the
GL core through the `owned_layout` hook (`src/vivante/hooks.rs`, which answers
only while the installed `g_backend` table is the GC7000's):

- every uncompressed colour 2D texture, cube, 2D array and 3D texture, R32F
  included: TILED, 16x4 padding, HALIGN SIXTEEN, 64-byte levels; texels of 8
  or 16 bytes on a page, 128-bit in two planes;
- every depth and depth-stencil 2D texture, cube and 2D array: SUPER_TILED
  D24S8, asked as `GLES_TEXFMT_D24S8` (`gl::texture::owned_question`) while
  the GL core's texels stay R32F, the base on a page (as is every owned
  depth/stencil renderbuffer's and window's below);
- a colour renderbuffer that stores one sample a pixel and whose texel is its
  surface's pixel: every multisampled one of a default build, and with
  `msaa-fbo` a half-float one (R16F, RG16F, RGB16F, RGBA16F) or another of 8
  bytes a pixel or more, which the resolve engine cannot average
  (`framebuffer::rb_ms_colour_owned`); and every depth or stencil
  renderbuffer, a 4x one at twice its size each way
  (`framebuffer::rb_owned_layout`);
- with `msaa-fbo`, every other 4x colour renderbuffer
  (`framebuffer::rb_ms_colour_samples`): its storage is the image of its
  samples, one SUPER_TILED level of 2 x 2 samples a pixel on a page
  (`ms_colour::layout_of`, asked as `GLES_TEXTYPE_2D_MS`), and nothing else.
  "4x colour renderbuffers" below says how it is drawn and read;
- the depth and stencil of a window or pbuffer, a 4x one at twice its size
  each way (`framebuffer::window_depth_layout`, allocated by
  `egl::surface_depth`), and of a default surface made by
  `gl_context_create` or lent without EGL (`framebuffer::new_window_depth`,
  `own_window_depth`). A single-sampled one is bound as
  `GLES_TEXBIND_OWNED_WINDOW_DEPTH`: its storage has the size of the
  SUPER_TILED layout, but the pixel engine writes its words row-linear beside
  the window's linear colour (`owned::window_depth_offset`).

That is every depth and stencil image GL has, so the back end keeps no
depth/stencil surface of its own: `src/vivante/ds_cache.rs`, its table of
derived surfaces, is deleted. `backend::draw_one` makes the draw's owned
image current (`owned_depth`), or no surface for a framebuffer with neither
attachment (`no_depth`), and refuses by name (`-ENOTSUP`) a draw that names
a depth or stencil id without owned storage, which no GL path hands it. The
table's `depth_resolve`, `stencil_resolve` and `ds_write` entries are empty:
the GL core reads and writes depth and stencil through `read_texels` /
`write_texels` alone.

Linear stays: compressed textures, the window's and pbuffer's colour,
and storage imported through an EGLImage
that carries no layout. None of them has a tiled copy: the pixel engine
draws a single-sampled linear colour target of 32 bits or fewer LINEAR under
SINGLE_BUFFER(1), alone or beside other linear ones, except an external image
beside a depth or stencil image (below). A 4x surface (a window, a pbuffer, a
surface lent with its context) has an image of its own samples beside its
rows: a draw goes into the samples, and the resolve engine averages them into
the rows where the stream leaves the surface and where the kick ends
(`backend::MsSurface`; `tests/gc_ms_surface.rs`, `tests/gc_ms_surface_draw.rs`).
What it cannot draw
so is refused: a linear target beside an owned one (one SINGLE_BUFFER value
for every target of a draw; the GL core answers
`GL_FRAMEBUFFER_UNSUPPORTED` for an EGLImage there,
`tests/gc_fbo_unsupported.rs`), and a target of 64 bits a pixel or more in
linear storage (the pixel engine misplaces such pixels, gl_test case 44),
which the GL core never makes.

One linear image is not drawn as rows: an EGLImage of an application's or a
native buffer (as a texture or as a renderbuffer) in a framebuffer that has
a depth or stencil image. SINGLE_BUFFER is one switch for the colour and the
depth surface, and with 1 the pixel engine writes the depth in rows too,
whatever `PE_DEPTH_CONFIG` says, while the owned depth image is described,
sampled, blitted and read by the CPU super-tiled. Describing that depth as
linear would break its other users, and SINGLE_BUFFER 2 or 3 with the
image's rows as the target would write the colour as tiles. So the draw goes
through a render resource, as Mesa's etnaviv does by default for a linear
colour buffer (`etna_resource_get_render_compatible`,
`etna_update_render_surface`): the EGLImage's storage record holds one
4x4-tiled RGBA8 level of the image's size (`EglImage::render`, made by the
first such draw in `egl::image_render_resource`, freed with the storage in
`storage_release`); `draw::resolve_target` names it as the target
(`framebuffer::external_render_image`, `GlesDraw::target_tiled` bit 0) and
hands the image's own address and pitch over in
`GlesDraw::target_resolve_gpu` / `target_resolve_pitch`. The back end draws
it as any owned level (SINGLE_BUFFER 2, super-tiled depth) and the resolve
engine makes the two copies (`rs_clear::copy_in`, `rs_clear::swap_resolve`):
the rows into the resource before the first draw of a stream that does not
open with a whole clear (`backend::ext_begin`), and the resource into the
rows where the stream leaves it for another target and where it ends
(`ext_settle`, from `draw_one` and `frame_submit`), with the room of that
copy kept free in the stream. This is not a derived copy of the kind this
note removed: the resource belongs to one image, has no table, budget or
eviction, is the target while it is drawn, and the rows are current after
every kick, so every other reader and writer of the image keeps using the
rows.

The resolve engine copies windows of 16 x 4 pixels, and the image's rows
have no padding to widen one into. An image whose width is not a multiple of
16 or whose height is not a multiple of 4 (`ExtTarget::direct` false) has
both copies go through the padded 4x resolve's linear temporary
(`GcState::ms_pad`), and the CPU moves the image's own rectangle between the
temporary and the rows; the engine never writes the rows. Out:
`frame_submit` waits for the kick it just submitted and copies
(`finish_pad_copy`), before anything else can be recorded, so glFlush,
glFinish, eglSwapBuffers and every reader find current rows. A draw that
leaves such an image therefore ends the kick, and glFlush waits for the GPU.
In: the draw starts a kick, waits for the ones before it and copies the rows
into the temporary (`ext_load`). A frame that opens with a whole clear needs
no copy in. An image of an aligned size keeps its direct copies.

What the two copies cannot serve is `GL_FRAMEBUFFER_UNSUPPORTED`
(`gc_colour_list_ok`, rule 3): such an image beside another colour target,
and linear storage that no EGLImage holds (`gl_texture_attach_external`). An EGLImage without a depth or stencil image
is drawn in its rows under SINGLE_BUFFER(1), as before
(`tests/gc_external_colour_depth.rs`).

#### 4x colour renderbuffers

Mesa's etnaviv keeps a multisampled renderbuffer as one resource that holds
every sample. So does this path in a `msaa-fbo` build. glRenderbufferStorageMultisample
with four samples asks the back end for `GLES_TEXTYPE_2D_MS`
(`framebuffer::rb_owned_layout_of`); the GC7000 answers for the RGBA8888 and
sRGB surfaces (RGBA8, RGB8, RGBA4, RGB5_A1, RGB565, R8, RG8, RGB10_A2 and
SRGB8_ALPHA8 renderbuffers, which are all stored as one of the two), and the
storage is that layout and nothing else: no linear rows, no scratch
and no reload draw. A 4x draw into a colour target that does not hold its own
samples is refused by name (`backend::ms_no_samples_refusal`); no GL path
hands one over.

A 4x half-float renderbuffer (R16F, RG16F, RGB16F, RGBA16F) is not asked as
samples (`framebuffer::rb_ms_colour_owned`): it is one TILED level of one
sample a pixel, drawn single-sampled, as the resolve engine averages no half
float (`msaa_hw::gc::rs_resolve_format_of_surface`).

- **Draw and clear.** The draw names the storage as an owned target
  (`GlesDraw::target_tiled`), and the back end draws into it in place, one
  target or several in one draw (`backend::ms_in_place`, `owned_mrt`). The
  targets may differ in size; the draw is clipped to the area they share
  (`backend::colour_area`). A later draw draws on in the same samples.
- **Read.** The binding is `GLES_TEXBIND_OWNED_MS` with the size in pixels
  (`framebuffer::rb_owned_bind`). `framebuffer::owned_read` hands a colour
  read straight to `read_texels`, and `storage::read_averaged` has the
  resolve engine average the rectangle's window into a temporary and copies
  the rectangle out. The samples are not changed.
- **The one event that averages.** A colour glBlitFramebuffer out of the
  renderbuffer. glReadPixels and glCopyTexImage2D refuse a multisampled read
  framebuffer. The end of a stream, a change of framebuffer,
  glInvalidateFramebuffer and deleting the renderbuffer resolve nothing.
- **Two ways a blit averages.** Straight into the destination's storage,
  with no temporary and no CPU copy (`blit.rs` `resolve_direct`,
  `gl::hooks::resolve_direct`), when both images are RGBA8888 or both
  SRGB8_A8 with every channel 8 bits or absent, in GL's row order and one
  channel order, the destination is an owned texture or renderbuffer that no
  EGLImage shares, and the resolve engine's window writes no pixel of the
  destination level but the blit's (`ms_colour::direct_window`). Every other
  colour blit goes through `framebuffer::owned_read` (`blit.rs`
  `owned_scratch`), as under **Read**.
- **No memory for the temporary.** A blit that needs one and gets none gives
  `GL_OUT_OF_MEMORY` and writes no pixel of its destination.
- **Never written by the CPU.** `framebuffer::owned_write` refuses the
  binding: the order of the texels in a colour super-tile is not measured,
  and no GL call writes pixels into a multisampled image.
- **`GlRenderbuffer::pitch`** is a row of samples for such a renderbuffer,
  not of pixels. Only the back end lays the samples out, from the size.
- **EGLImage.** A multisampled renderbuffer is no EGLImage source:
  `egl::image_of_renderbuffer` refuses any stored sample count but 0 with
  `EGL_BAD_PARAMETER`, which is what EGL_KHR_gl_renderbuffer_image asks for.
- **Refused lists.** The GL core answers `GL_FRAMEBUFFER_UNSUPPORTED`, so
  that draws and clears give `GL_INVALID_FRAMEBUFFER_OPERATION`, for two
  lists (`framebuffer::gc_colour_list_ok`). A multisampled list with a half
  float is drawn only when every target is a half float of one surface and
  there is no depth or stencil image (rule 2). One renderbuffer that holds
  samples must not be on two draw buffers (rule 4, `ms_image_twice`); on one
  draw buffer and on a point that is no draw buffer it is complete and drawn.
  The back end would refuse, at the draw, that image twice and an image that
  holds samples beside one that does not (`backend::ms_in_place_refusal`):
  a guard behind the core's answers.

Tests: `gc_ms_colour_in_place`, `gc_ms_r16f`, `gc_ms_mixed_targets`,
`gc_ms_resolve_direct`, `es3_msaa_gc` and its `es3_msaa_gc_*` files;
the back end alone in `gc_ms_inplace_draw`, `gc_ms_inplace_mrt`,
`gc_ms_inplace_read`.

The HALIGN SIXTEEN layer step of a layered chain is from Mesa (section 1);
the X2 texture slices under `tools/cts/log/` (mipmap and filtering of 2D
arrays, 3D textures and cubes) show it on the board. `owned::PAD_X` is the
one place that chooses the padding.

### The interfaces

- `src/gl/hooks.rs`: `OwnedLevel`, `OwnedLayout`, `TexelRect` (with
  `aspect`: depth or stencil of an owned D24S8 texel) and the wrappers
  `owned_layout`, `write_texels`, `read_texels`, `resolve_direct`. The V3D,
  the PowerVR and the Mali own no layout.
- GL core: `texture::owned_layout_of` asks again what the allocation fixed;
  `owned_bind` builds the binding of the texel hooks; `owned_or` takes level
  offsets and bytes from the layout; `owned_base_ok` refuses storage off the
  layout's alignment. `GlesTextureBind::owned` (`src/core/backend.rs`) is
  `GLES_TEXBIND_LINEAR`, `_OWNED`, `_OWNED_DEPTH`, `_OWNED_WINDOW_DEPTH` (a
  single-sampled default framebuffer's depth and stencil) or `_OWNED_MS` (a
  4x colour image whose storage holds its samples: every 4x colour
  renderbuffer the back end has a sample layout for);
  `GlesDraw::target_tiled` marks the owned colour
  targets; `GlesDraw::depth_owned_gpu` / `depth_owned_pitch` are an owned
  depth image.
- Back end: `owned.rs` (layout, `write_rect`, `read_rect`, and the depth
  forms), `tiled_texels.rs` (the pure tile and untile), `owned_desc.rs` (the
  descriptor words), `hooks.rs` and `storage::gc_read_texels` (the hook arms;
  the read waits for the kicks that write the texture).

### Path by path

Test names are files under `tests/` without `.rs`; all run on the host, whose
OSAL runs no GPU.

| Row | Path | Code | Covering tests |
|---|---|---|---|
| 1 | glTexImage2D/3D | `owned_or`, `texture_write_rect`, `texture_write_rect_owned`, `hooks::write_texels` | `gc_tiled_storage_upload`, `_layered`, `_wide128`, `_array_sizes`, `_r32f`, `_depth_gl`; `es3_depth32f_upload_gc`; `gc_owned_base_align` |
| 2 | glTexStorage2D/3D | `owned_or`, as row 1 | `gc_tiled_storage_texstorage`, `gc_es2ctx_drift_texstore` |
| 3 | glTexSubImage2D/3D | `texture_write_rect_owned` per slice, after `settle_texture` | `gc_tiled_storage_upload`, `_layered`, `_texstorage`, `_vs2d` |
| 4 | PBO unpack | rows 1 and 3, the PBO their source | `gc_tiled_storage_pbo` |
| 5 | compressed, ETC decode | compressed storage is not owned; a decoded format is allocated like an upload (row 1) and its blocks go through `texture_write_decoded_owned` | `gc_tiled_storage_decoded` |
| 6 | glCopyTex(Sub)Image2D, glCopyTexSubImage3D | `texture_copy_from_fb`: `framebuffer::owned_read` from an owned source, `write_texels` into an owned destination | `gc_tiled_storage_copytex`, `_render`; `gc_es2ctx_drift_copytex` |
| 7 | glGenerateMipmap, GPU | for a plain RGBA8 2D texture `backend::generate_mipmap`, `mipmap::gc_generate_mipmap`, `generate_owned`, `chain_owned`, `gc_owned_chain` in place (cube faces and array layers too, for a caller that offers them); `gc_return_mipmap_chain` is the wait; row 8 when the GPU refuses | `gc_tiled_storage_mipmap`, `gc_owned_mipmap_chain`, `gc_es2ctx_more_mipmap` |
| 8 | glGenerateMipmap, CPU | `texture::owned_generate_mipmap` (2D, cube, array) and `generate_mipmap_3d`, through `read_texels` / `write_texels` | `gc_tiled_storage_mip3d` (3D), `gc_es2ctx_more_mipmap` (cube faces, and the 2D luminance and alpha formats); `gc_tiled_storage_mipmap_rgb10a2` (RGB10_A2 on 2D, cube, array and 3D, and every other colour format the filter takes on every target) |
| 9 | render to texture: attach | `framebuffer::owned_attachment_storage`, `attachment_owned_n`, `depth_owned_place`; `chain_back` before a level above 0 is attached; `texture::widen_owned` for R8/RG8 | `gc_tiled_storage_render`, `_depth_rt`, `_widen` |
| 10 | render to texture: draw, clear | `backend::owned_target`, `owned_mrt` (several targets, every one an owned level drawn TILED in place), `owned_depth`; a 128-bit level is two targets; `owned_target_refusal` refuses a linear partner and a bottom-up draw (one image on two draw buffers is drawn); `draw_one` refuses a target of 64 bits or more in linear storage | `gc_tiled_storage_render`, `_clear`, `_mrt`, `_rt128`, `_rt_scratch`; `gc_owned_mrt_earlyz`, `gc_owned_depth_area`, `gc_es2ctx_more_clears` |
| 10 | renderbuffers and window depth | `framebuffer::rb_owned_layout`, `bind_window_depth`, then as row 10 | `gc_owned_rb_colour`, `gc_owned_rb_depth`, `gc_owned_window_depth` |
| 10 | 4x colour renderbuffers (`msaa-fbo`) | `framebuffer::rb_ms_colour_samples`, `backend::ms_in_place`; a colour blit averages straight into its destination (`gl::hooks::resolve_direct`) or through `storage::read_averaged` | `gc_ms_colour_in_place`, `gc_ms_mixed_targets`, `gc_ms_resolve_direct`, `es3_msaa_gc` and its files |
| 11 | glReadPixels, PBO pack | `framebuffer::owned_read`, `hooks::read_texels`, `storage::gc_read_texels` | `gc_tiled_storage_readback`, `_pbo` |
| 12 | glBlitFramebuffer colour | `blit.rs` `owned_scratch` (untile), the blit on the scratch, `owned_write_back`; out of a 4x renderbuffer `resolve_direct` where it can | `gc_tiled_storage_blit`, `gc_ms_resolve_direct` |
| 13 | glBlitFramebuffer depth and stencil | `blit.rs` `copy_depth` with `owned_depth_read` and `TexelRect::aspect`: textures, renderbuffers and the window | `es3_blit_ds_gc`, `es3_blit_ds_layers_gc`, `es3_blit_ds_window_gc` |
| 14 | CPU sampling in transform-feedback capture | `tf_capture.rs` `settle_for_read` (with `chain_back`), `owned_scratch` through `read_texels` | `gc_tiled_storage_tfcapture` |
| 15 | re-layout keeping levels | `relayout_keeping_levels`, `relayout_3d_keeping_levels` through `owned_level_out` / `owned_level_in` | `gc_tiled_storage_relayout`, `_relayout_outchain` |
| 16 | EGLImage | `egl::image_of_texture` shares an owned 2D texture, or a level-0 face of an owned cube, with its layout (`EglImage::tiled`), and `egl::image_of_renderbuffer` a colour renderbuffer that `framebuffer::rb_is_image_source` takes; a sibling attaches through `texture_attach_external_laid_out` or `framebuffer::renderbuffer_attach_external_laid_out`, the latter for an RGBA8888 image only (else `GL_INVALID_VALUE`). What is not a source is under "Open work" | `gc_tiled_storage_eglimage`, `gc_owned_rb_eglimage` (the renderbuffer source), `egl_image_multisampled`, `egl_image_source_rules` (levels and cube faces) |
| 17 | `storage_back` / `storage_current` | owned storage has nothing to write back; `gc_storage_current` is empty (the shadows and chains it wrote back, W10 and W11, are deleted) | none of its own |
| 18 | debug dumps | `dump_cube_atlas`, `dump_bound_texture` through `read_texels` | none |
| 19 | sampling | `fill_descriptor`, `owned_desc::owned_descriptor`; a float depth compare is the shader's | `gc_owned_desc`, `gc_owned_layout`, `gc_tiled_storage_vs2d`, `_depth_sample`, `_cube_mixed`, `_units`, `_terrain`; `es3_tex3d_lod_addr_gc`, `es3_gc_units_cube`, `es3_shadow_state_gc`, `es3_shadow32f_gc`, `es3_depth_image_switch_gc` |

Storage lives and dies with its object: `gc_tiled_storage_free`; it stays in
place across frames: `gc_tiled_storage_reuse`. `gl_owned_layout_default`
shows that a table that owns nothing keeps the linear chain. A separate depth
and stencil image is `GL_FRAMEBUFFER_UNSUPPORTED`
(`gc_es2_separate_ds_unsupported`).

### Open work (issue #24)

- **Tables of derived copies.** `grep -rnE 'const BUDGET|const
  ENTRIES|fn lru_idle|fn victim' src/vivante/` finds nothing: the twin, the
  tiled shadows of colour targets (`wide_target`), the 32-bit tiled shadow
  behind the `gc_tiled_rt` knob with its tile-status tables, and the
  depth/stencil surfaces of `ds_cache.rs` are deleted. So is the store of 4x
  samples: every 4x renderbuffer and surface owns its samples, those of a lent
  context too. Nothing with a slot limit is left.
- **One 4x image on two draw buffers** (`msaa-fbo`): not drawn. The
  framebuffer is `GL_FRAMEBUFFER_UNSUPPORTED`
  (`framebuffer::gc_colour_list_ok`, rule 4; `tests/gc_ms_one_image_twice.rs`).
- **EGLImage sources.** Colour renderbuffers of the formats in
  `framebuffer::rb_is_image_source` (RGBA8, RGB8, RGBA4, RGB5_A1, RGB565 and
  the RGBA of an image's own renderbuffer), tiled 2D textures and each level-0
  face of a tiled cube share their tiles with their siblings. A texture is a
  source when its texels are held as RGBA8 or RGB565 and it is neither
  compressed nor decoded from a compressed format (`egl::image_of_texture`).
  Not sources: renderbuffers of other formats, depth and stencil among them,
  and multisampled ones (`egl::image_of_renderbuffer`); 2D arrays and 3D
  textures. Of a 2D texture or a cube face only level 0 is made: a level above
  0 that the texture has is `EGL_BAD_PARAMETER`, and one it has no image of
  `EGL_BAD_MATCH`. Level 0 is `EGL_BAD_PARAMETER` without an image of it, on
  a cube map without level 0 on all six faces, and on a texture that has other
  levels and is not complete (`egl::texture_level_error`).
- **A linear external image beside depth or stencil** whose width is not a
  multiple of 16 or whose height is not a multiple of 4 costs a CPU copy and
  a wait for the GPU in every kick that draws it.
