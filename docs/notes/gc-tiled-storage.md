<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000: tiled-only texture storage instead of the tiled twin (design)

Plan #583, item tiled-design (issue #24, ROADMAP stage 4). Design only: no
code was changed and no board was run. It maps every place the GL core
writes or reads a texture's texels to a GC7000 texture that is one TILED (4x4 tiles, 16x4 padding)
resource with no linear copy, as Mesa's etnaviv keeps it, so that
`src/vivante/tiled_copy.rs` (the derived tiled twin, its 16 MiB budget, its
16-entry table and its LRU eviction) can be deleted. The later items of the
plan (gl-texel-hooks, tiled-alloc-upload, tiled-render, tiled-mipmap,
tiled-readback, tiled-vs2d, retire-twin, units-test) are the pull requests
of the last section.

Sources: the files named in each section at the tip this note was written
on; Mesa 26.2.1 etnaviv (`src/gallium/drivers/etnaviv/`, the tarball under
the dependency cache, not vendored in `third_party/`):
`etnaviv_resource.c` (`setup_miptree` :311-345, `etna_layout_multiple`
:352-404, `etna_resource_alloc` :460, `etna_resource_create` :553-606),
`etnaviv_texture.c` (`etna_resource_sampler_compatible` :209,
`etna_texture_handle_incompatible` :242-268), `etnaviv_transfer.c`
(`etna_texture_unmap` :200-290, `etna_texture_map` :293-520),
`etnaviv_tiling.c` (`etna_texture_tile` :67, `etna_texture_untile` :85, the
`_rgba32f` pair :137-158), `etnaviv_resource.h:91-94`
(`etna_resource_level_second_plane_offset`).

## What exists today

The GL core keeps every texture linear (`src/gl/texture.rs`
`chain_layout_npot` :2101): one row pitch for the whole chain, level 0's
(`chain_pitch`, `mip_level_align` 64 on this back end,
`src/vivante/backend.rs:5537`), each level on 64 bytes, a level holding all
its layers (a 3D texture keeps level 0's depth of slots at every level).
The binding the back end sees (`GlesTextureBind`, `src/core/backend.rs:1106`)
carries that storage: `base_gpu`, `stride_texels`, `bytes`, the CPU view
`cpu` (:1187) and the stamps `content_gen` (:1170, a CPU write) and
`target_kick` (:1175, a render into it).

`tiled_copy.rs` makes a 4x4-tiled twin of three classes before each draw
(`prepare`, called from `backend.rs:4804`):

- `wanted` (:141): a cube, 2D array or 3D texture with more than one level,
  or whose linear layer is not the tile-padded one (an NPOT face); the
  texture unit steps a layer by `align4(w) * align4(h) * bpp` at every level
  (`src/vivante/VIVANTE_NOTES.md`, "A mipmapped cube cannot be linear
  here"), which no linear chain with one pitch can hold;
- `wide_texels` (:167): every 64-bit-texel texture (the texture unit misreads
  a LINEAR one off a page boundary) and every 128-bit one sampled as two
  G32R32 planes (`docs/notes/gc-128bit-texture-sampling.md`);
- `wanted_vs` (:200): every plain 2D texture the vertex stage samples (the
  vertex stage reads no linear texture, `tools/vivante` golden mode 26).

The twin is rebuilt when the key (`base_gpu`, `content_gen`, `target_kick`,
size, format) changes, by the CPU (`refresh` :520, which finishes a render
still in flight first) or by an RS blit in the stream (`rs_fits` :455,
`emit_pending` :491, `backend.rs:4989`); `mipmap.rs:633`
(`storage_rewritten`) makes it stale after a GPU-made chain; `texture.rs`
reads it (`lookup` at :469, `copy_bpp` :566, `second_plane_offset` :613,
the two-plane check :730). Everything a twin costs follows from it being a
second, derived copy: the budget (`BUDGET` :60), the table (`ENTRIES` :49),
`held`/`victim`/`lru_idle` (:661-698), the per-draw refusal when sixteen
cubes and a vertex texture want more than sixteen entries, the per-frame
re-tile of terrain's two vertex maps (`docs/notes/gc-terrain-tiled-copy.md`),
the short-lived allocations in the 128 MiB pool between the long-lived
ones (`gc-pool-oom-cube4`), and the draws whose twins pushed each other out
(`gc-units-cube-mixed`, `gc-units-cube-residual`).

Next to it, four mechanisms already hold texels tiled for one purpose each,
and each makes the linear storage current before a CPU reader:
`wide_target.rs` (64-bit render targets, a TILED shadow the PE renders into,
untiled by the CPU at `retire`), `tiled_rt.rs` (W3-W5, a 32-bit TILED shadow,
RS `tile_in`/`untile`; knob `gc_tiled_rt`, off), `mipmap.rs` W11
(`gc_tiled_chain`, a tiled GPU-made chain, `tiled_to_linear` :465; knob off)
and `storage.rs` (the `storage_current` hook's Vivante arm, W10).

## What Mesa does

Every non-compressed sampler resource on this core is TILED (or
SUPER_TILED) from its creation (`etna_resource_create`,
`etnaviv_resource.c:556`: `layout = ETNA_LAYOUT_TILED`; LINEAR only for
`PIPE_BIND_LINEAR`/scanout and compressed formats, :597-602; a 128-bit
format always TILED, :594). It is laid out once (`setup_miptree`):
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

**Decision: Mesa's rule, every uncompressed colour texture is TILED,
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
both arms anyway; the hooks are the same either way. Mesa's descriptors are
then this back end's for every texture (one descriptor shape, the one the
`tools/vivante` golden streams hold), and a 2D
render target is TILED, which is the precondition of early depth and of
the colour TS that `docs/notes/gc-tiled-wire.md` W3-W9 builds through a
shadow: the shadow becomes the texture.

Left linear, as in Mesa or because another plan owns them:

- compressed formats (ETC1/ETC2/EAC): their block grid is already the
  texture unit's padded step (`tiled_copy.rs:124-128`);
- depth and depth-stencil textures: their storage and their sampling are
  `ds_cache.rs`, `depth_sample.rs` and `depth_format.rs` (plan #304 still
  changes those files); `GLES_TEXFMT_DEPTH_COPY` stays as it is;
- EGLImage-backed and external textures (`GlTexture::external`): their
  storage is shared with something that reads it linear;
- the window surface and renderbuffers: not textures.

The layout is Mesa's TILED with `rs_align`: 16x4 padding, HALIGN SIXTEEN, at
every level of every class. One layout for CPU-tiled, RS-tiled and
PE-rendered levels, so no level ever needs re-laying when a texture first
becomes a render target. Today's twin uses 4x4 padding and HALIGN FOUR
(`tiled_layout` :236); today HALIGN SIXTEEN is used only for one-level 2D
twins the RS makes (`lookup` :726) and for W11's 2D chains (knob off), and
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
| 8 | glGenerateMipmap, CPU | `texture.rs:5224-5385` (settle :5224, `bytes_mut` :5232, invalidate :5269, box filter on `level_off[l]` / `level_pitch_at(l)` :5279-5283, flush :5378); 3D: `generate_mipmap_3d` :5396 (filter on `texel_offset_3d` :5428-5466) | Per level and layer: `read_texels` of level `l - 1` into a linear scratch, the same filter, `write_texels` of level `l`. The scratch is one level of one layer, freed after the call. | The filter's own arithmetic stays linear, on the scratch. |
| 9 | Render to texture: attach | `glFramebufferTexture2D` `framebuffer.rs:2496` (layer = face :2557, `chain_back` :2562, `widen_for_render` :2564 = `texture.rs:1583`), `glFramebufferTextureLayer` :2609 (`set_attachment` :2666); address `attachment_storage` :540 (stacked: `level_off[l] + layer * lh * pitch * bpp` :703; 3D grid `grid_slice_target` :680, `texture.rs:2038`) | For an owned texture the address is `level_off[l] + layer * layer_stride[l]` and the pitch `level_pitch[l]` from the layout (a 3D slice is a layer of its level), and the target is marked TILED (`GlesDrawTarget::tiled`, section 3). `widen_for_render` (narrow L/A/LA to RGBA8, a CPU copy of the whole storage) re-lays the owned texture through `read_texels`/`write_texels`. | `attachment_storage`'s `storage_holds_at` bound check uses the layout's level size, not `pitch * rows`. |
| 10 | Render to texture: draw, glClear, glClearBuffer* | `attachment_loc` `framebuffer.rs:1596`, `fb_target_pitched_n` :1689, `fb_target_n` :1709, `fb_target_cpu_n` :1775, `draw::resolve_target` `draw.rs:3052` (`target_gpu`/`target_cpu` :3058-3062), `restamp_draw` :784; clears `state.rs:203`, `es3.rs:1437`, `emit_pending_clear` `draw.rs:3707` | The PE renders into the TILED level in place, under SINGLE_BUFFER(2), with the words `wide_target.rs` uses for its 64-bit shadow today and `tiled_rt.rs` for its 32-bit one (PE_COLOR_STRIDE the padded row, `tiled_rt::stride`; a super-tiled depth surface beside it): the shadow becomes the resource, so no tile-in and no copy back. A clear is a draw (the clear quad) or an RS fill with a TILED destination. A draw that mixes an owned target with a linear one gives the linear ones a tiled shadow, as `wide_targets` does for a 64-bit one today, until step B makes every colour texture owned. | `target_cpu` (`draw.rs:3058-3062`) is a linear CPU view of the target for the CPU fallbacks; for an owned target it is null and those fallbacks refuse. `take_pe_order` (`texture.rs:1253`, the R/B swap of the whole storage before a render, :1282) swaps bytes inside each 4-byte texel and is layout-blind: it stays. |
| 11 | glReadPixels from a texture FBO (and PBO pack) | `glReadPixels` `framebuffer.rs:3506`, `read_pixels_sync` :3627, `gpu_idle_for_cpu` :3686 (`storage_back` :3705), `read_pixels` :3730 (invalidate :3645, row copies :3876/:3922, `gpu_read` :3925), PBO pack :3588/:3606 | `read_texels` of the rectangle at the attachment's (level, layer): a CPU untile after the kicks are waited for (`gpu_idle_for_cpu`, as today). An RS untile through a linear temporary (Mesa's map path, `etnaviv_transfer.c:350-406`) is the speed-up for large 4-byte reads. | The wait is the GL core's, unchanged; the invalidate moves into the hook (it knows which bytes it reads). |
| 12 | glBlitFramebuffer, colour | `blit.rs` `attachment_image` :169, `blit_framebuffer` :1304, `gpu_idle_for_cpu` :1498, `blit_colour` :857 (invalidate :871/:883, per-pixel `load` :565 / `store` :588 at `pixel_off` :558, `write_back` :885, `note_blit_written` :887 = `texture.rs:1054`) | An owned source level is untiled into a linear scratch of the source rectangle (`read_texels`), an owned destination is read the same way, blitted on the scratch, and tiled back (`write_texels`). | `pixel_off` stays linear, on the scratch. |
| 13 | glBlitFramebuffer, depth | `copy_depth` `blit.rs:1149` (`resolve_depth` :1183/:1188, texels :1190/:1213, `ensure_storage_at` :1458) | Not owned (depth textures stay linear, section 1). | Unchanged. |
| 14 | CPU sampling in transform-feedback capture | `tf_capture.rs` `resolve_sampler` :1276 (settle :1328, invalidate :1337), `bound_of` :1347 (`level_off`/pitch :1389-1429), texel fetch :813/:825; `settle_for_read` :1479 (`storage_back` :1500) | The levels it fetches from are untiled into scratch first (`read_texels`), then fetched linear. | `settle_for_read` calls `storage_back` but not `chain_back` (a GPU chain could be pending there, today too); the owned path needs `chain_back` there, since `return_mipmap_chain` is its wait. |
| 15 | Re-layout keeping levels | `relayout_keeping_levels` `texture.rs:1678` (:1730/:1752), `relayout_3d_keeping_levels` :1912 (:1953/:1976), `grow_npot_chain` :1536 | Old levels read with `read_texels` from the old layout, written with `write_texels` into the new storage, level by level. | The copies are in `level_off` terms; the owned arm swaps the row loops for the two hooks. |
| 16 | EGLImage of a texture, texture of an EGLImage | `image_of_texture` `egl.rs:2727` (face offset :2756-2766), `texture_attach_external_pitched` `texture.rs:5815` | Step A: an owned texture (layered or wide) as an EGLImage source is refused (`EGL_BAD_MATCH`); the importer reads it linear. Step B (2D owned) has to carry the layout in the image so the importing texture is owned with the same layout. External (imported) storage is never owned. | The image's consumer reads rows with a pitch. |
| 17 | `storage_back` / `storage_current` | hook `src/gl/hooks.rs:140`; only caller `storage_back` `texture.rs:1007` (2D only, :1009); its callers `settle_texture` :1040, `gpu_idle_for_cpu` `framebuffer.rs:3705`, `settle_for_read` `tf_capture.rs:1500` | Nothing to write back for an owned texture: the resource is the only copy. W10's `RsNewer` shadows and W11's chains disappear with it (their arms in `storage.rs:52-63` go in the retirement pull request). | `storage_back` stays for the V3D's lazy raster store. |
| 18 | Debug dumps | `dump_cube_atlas` `draw.rs:4594` (:4665), `dump_bound_texture` :4727 | `read_texels` into the dump's buffer. | Debug only. |
| 19 | Sampling (back end) | `build_common` `draw.rs:4874` (`base_gpu` :5634, `content_gen` :5636, `target_kick` :5637, `cpu` :5641, `stride_texels` :5645); `src/vivante/texture.rs` `fill_descriptor` :465 | The descriptor of an owned binding is built from the layout: TILED, HALIGN SIXTEEN, LINEAR_STRIDE the padded row, SLICE level 0's layer stride, each level's address `base_gpu + level_off[l]` (plane 1 at `+ size_l * depth_l / 2` for 128-bit). `tiled_copy::lookup` is no longer asked. | `stride_texels` is not used by an owned descriptor. |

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
  frame's own target, is a level of an owned texture, rendered TILED, its
  `target_cpu` null; row 10). It is a field of `GlesDraw`, not of
  `GlesDrawTarget` as first written.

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
levels; twin: `tiled_copy::copy_layout`; owned: Mesa's `setup_miptree` with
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
  allocated again, between the long-lived textures of the session; the
  pool merges a freed block with one neighbour only and gives back to the
  bump only the newest allocation (`driver/src/vivante/gc_render_pool.h`,
  the reuse defect `gc-pool-oom-cube4` names). An owned texture is one
  allocation from glTexImage/glTexStorage to its release, as in Mesa.

Why `texture.units.all_units.only_cube.4` then fits: the case's cube that
was refused is the 256x256 9-level RGBA32UI one, 12.0 MiB of linear
storage; owned it is 8.0 MiB, and its draw allocates nothing more (no twin
for any of its cubes, no 16 MiB of twins held over the budget by `held`).
Every cube of the case shrinks the same way, so the case's live texture
bytes are about two thirds of its linear storage and the bytes allocated
per draw drop to zero. What this does not change is the pool's own reuse
defect: blocks freed by earlier cases of a long session are still merged
with one neighbour only. That is its own fix in
`driver/src/vivante/gc_render_pool.h` (coalescing both neighbours), tracked
apart; the X2 session of plan step 3 shows whether the shrink alone lets the
entry run to its end.

Alignment cost: a texture of 64-bit or 128-bit texels starts on a page
(`owned_layout`'s `align` 4096), which the GL core's allocation honours
instead of the twin's `WIDE_BASE_ALIGN` skip inside a larger block
(`tiled_copy.rs:52`, :553-554): at most 4 KiB a texture, as today.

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
| 0 | tiled-texels (ready, in parallel) | Pure CPU tile and untile of a rectangle of one layer of a TILED level at any destination pitch, 16x4 or 4x4 padding, 1/2/4/8-byte texels and the 128-bit two-plane split; tested against the texel-by-texel reference of `tiled_copy.rs:764`. | new `src/vivante/tiled_texels.rs`, `src/vivante/mod.rs`, a new host test |
| 1 | gl-texel-hooks | `owned_layout`, `write_texels`, `read_texels` in `BackendHooks` with their wrappers and stand-ins; `GlesTextureBind::owned`, `GlesDrawTarget::tiled` and the main target's; the GL core asks `owned_layout` at allocation and routes rows 1-3, 6, 8, 9, 11, 12, 14, 15, 16, 18 through the two texel hooks for an owned texture. Every back end answers "not owned", so nothing changes in any stream. | `src/gl/hooks.rs`, `src/gl/texture.rs`, `src/gl/framebuffer.rs`, `src/gl/blit.rs`, `src/gl/tf_capture.rs`, `src/gl/draw.rs`, `src/gl/egl.rs`, `src/gl/context.rs`, `src/core/backend.rs`, the four `hooks.rs`, the struct literals in `tests/` |
| 2 | tiled-alloc-upload | The Vivante `owned_layout` for step A's classes (layered uncompressed, 64/128-bit texels): Mesa's layout, 16x4, HALIGN SIXTEEN, 64-byte levels, 3D depth halving, 128-bit planes, page base for wide texels; `write_texels`/`read_texels` on item 0's module; `fill_descriptor` builds an owned binding's words from the layout. The twin stops being made for an owned binding (`wanted` false for it) but is not deleted yet. | `src/vivante/hooks.rs`, new `src/vivante/owned.rs` (the layout), `src/vivante/texture.rs`, `src/vivante/tiled_copy.rs` (`wanted`), tests: `tests/es3_gc_units_cube.rs`, `tests/es3_tex3d_lod_addr_gc.rs`, `tests/es3_tex3d_wide128_gc.rs` and the `es3_wide128_*_gc.rs` / `es3_formats_gc.rs` / `es3_r32_gc.rs` / `gc_depth_view_golden.rs` tests that call `tiled_copy::` rewritten to the owned layout in the same commit |
| 3 | tiled-render | Render into an owned level, face or slice: the PE TILED under SINGLE_BUFFER(2) at the layout's address and pitch, depth super-tiled beside it, clears with a TILED destination; a mixed draw's linear targets take a tiled shadow; CopyTex* keeps its CPU path (row 6) through the hooks. | `src/vivante/backend.rs` (target words, `tiled_rt_spec`'s arm), `src/vivante/wide_target.rs` (its words, not its shadow, for an owned target), `src/vivante/rs_clear.rs` if a clear needs it, a new host test |
| 4 | tiled-mipmap | `gc_generate_mipmap` for an owned binding: levels drawn into the resource tiled (W11's `LevelSurf`s on this layout), no tile-in, no untile, `return_mipmap_chain` a wait; the GL core's CPU filter for an owned texture through scratch (row 8, in item 1). Cubes and arrays get the GPU chain too only if the same draw serves a layer (an extension, not required). | `src/vivante/mipmap.rs`, a new host test |
| 5 | tiled-readback | `read_texels` used by glReadPixels, the blits and transform-feedback capture on an owned texture, after the GL core's wait; host tests that read back each class at every level and layer. | `src/vivante/hooks.rs` arm, a new host test |
| 6 | tiled-vs2d | Step B: `owned_layout` answers for every uncompressed colour 2D texture too (external storage excepted), so a vertex-sampled 2D texture is sampled from its own TILED storage; `wanted_vs` goes; the EGLImage of an owned 2D texture carries its layout (row 16). | `src/vivante/hooks.rs`, `src/vivante/owned.rs`, `src/vivante/tiled_copy.rs`, `src/gl/egl.rs`, tests `tests/gc_tiled_copy_reuse.rs` (rewritten: no copy, the vertex map read in place) and the terrain host tests |
| 7 | retire-twin | Delete `tiled_copy.rs` whole (`BUDGET`, `ENTRIES`, `held`, `victim`, `lru_idle`, `prepare`, `emit_pending`, `recorded`, `storage_rewritten`, `lookup`, `release_all`) and its calls (`backend.rs:4191`, :4804, :4989, :5050; `mipmap.rs:633`; `texture.rs:469`, :566, :613, :730; `tiled_rt.rs:668`; `wide_target.rs:225-229` moves `second_plane_offset` into the layout module); W10's `RsNewer` and W11's chain tables for an owned texture; the tests that pinned twin behaviour (`backend_tests.rs:5807-5820`). | `src/vivante/tiled_copy.rs` (deleted), `src/vivante/backend.rs`, `src/vivante/mipmap.rs`, `src/vivante/texture.rs`, `src/vivante/tiled_rt.rs`, `src/vivante/wide_target.rs`, `src/vivante/storage.rs`, `src/vivante/backend_tests.rs`, `src/vivante/mod.rs` |
| 8 | units-test | A host test of the shapes that failed: sixteen cubes and a vertex texture in one draw (refused today by the 16-entry table), and the pool bytes of `only_cube.4`'s textures owned against linear. | a new `tests/gc_owned_units.rs` |

(Section 6 says, path by path, which function carries each row of section 2
today and what is still to come.)

Items 2 to 5 need item 1; 6 needs 2 to 5; 7 needs 6; 8 can follow 2 (its
first half) and 6 (the vertex texture). Then the X2 session (plan step 3,
on the Armadillo-X2 standing in for the Verdin i.MX8MP): the texture.units,
texture.size.cube, texture.mipmap/filtering cube, 2d_array and 3d images,
gl_test and glmark2 terrain, from one origin/main commit with items 1 to 7.

### Item 2 as built (tiled-alloc-upload)

`src/vivante/owned.rs` `layout_of` is the class predicate and the layout
(`PAD_X` 16 is the one place that says the padding), `hooks.rs` holds the
three hook arms, `texture.rs` `fill_descriptor` takes `owned_desc`'s words
for a binding with `GlesTextureBind::owned` (offset 7 of the C struct; set
by the GL core in `draw.rs` and `texture::owned_bind`), and `tiled_copy`
makes no twin for such a binding. Three things differed from the rows above
when this item landed (the first is history: retire-twin deleted the switch
and `tiled_copy.rs`, and owned storage is the only path):

- **The answer was behind `owned::enabled`, off by default**
  (`owned::set_enabled`). Only the upload was routed through the hooks at
  that point: the CPU mipmap filter, the re-layout that keeps levels, the
  attachment address, the readback, the blits and transform-feedback
  capture still read an owned texture's storage as a linear chain (rows 6,
  8, 9, 11, 12, 14 and 15). Turning the answer on before items 3 to 5 reach
  those paths would hand them tiled bytes, so the twin stays the default
  until then, and the tests that pin the twin stay as they are; the item
  that routes the last path turns the switch on, deletes it and rewrites
  those tests (section 5 row 2's list) in the same commit.
- **A cube or 2D array of `GLES_TEXFMT_R32F` is not owned.** The GL core
  stores every depth texture in that class, and `owned_layout` is asked
  with the storage format alone, so the hook cannot tell a depth cube from
  a GL_R32F one. Depth texels stay linear (section 1), so both do, with the
  twin, until the question carries the difference (a flag in the hook, or
  the GL core not asking for a depth texture). A 3D texture is never depth
  and takes R32F.
- **The page base of wide texels is not honoured by the allocation.** The
  GL core refuses storage that is off `OwnedLayout::align`
  (`owned_base_ok`) instead of placing it, and the GC7000 OSAL aligns to 64
  bytes: on the board a 64-bit or 128-bit texture would fail to allocate
  unless the pool happens to give a page. The allocation has to place the
  base (over-allocate and skip, as the twin's `base_skip` does, or an
  aligned OSAL allocation) before the switch goes on.

### Hard constraints every item keeps

- **64-byte level alignment.** Every level starts on 64 bytes from the base
  (`GC_TEXDESC_LOD_ALIGN`; Mesa's `ETNA_PE_ALIGNMENT`, which the PE needs to
  render into a level). With 16x4 padding every layer stride is a multiple
  of 64 as well, so a face or slice the PE renders into is aligned too.
- **Page alignment of 64-bit texels.** A texture of 8-byte texels (and the
  128-bit planes) starts on 4096 bytes: the texture unit misread a LINEAR
  RGBA16F texture off a page (`tiled_copy.rs:150-160`); the owned layout
  keeps the base on a page for every wide texture, whatever the layout
  would allow.
- **The two-plane 128-bit layout.** A 128-bit level is laid out as its
  G32R32 twin's, twice the size: plane 0 every layer's R,G halves, plane 1
  the B,A halves from `size_l * depth_l / 2` (Mesa's
  `etna_resource_level_second_plane_offset`), the companion descriptor's
  level addresses moved there (`texture.rs:613`). The CPU tiles and untiles
  it in halves (`tile_planes`, `tiled_copy.rs:371`).
- **HALIGN SIXTEEN for RS-made and PE-made levels.** A level the RS or the
  PE writes is padded to 16x4 and the descriptor says HALIGN SIXTEEN
  (`tiled_copy.rs:726`, `tex_layout::tiled_chain`, `layout::padding` with
  `rs_align`). The owned layout uses it for every level so no level is
  re-laid when a texture becomes a target; the X2 session confirms the
  layer step under it for layered chains (section 1).
- **3D depth halving.** A 3D level `l` holds `max(depth >> l, 1)` slices,
  each `layer_stride_l` on, and the next level starts
  `align(layer_stride_l, 64) * depth_l` on (`setup_miptree`,
  `volume_tiled_layout` `tiled_copy.rs:278`); a cube's faces and a 2D
  array's layers are the same at every level. `3D_CONFIG` and SLICE stay
  level 0's, as today.

## 6. As built: the function that carries each path

The state of the code when this section was written. Rows are those of
section 2; the line numbers there are of the design's day, so look a
function up by name. Everything below was written behind a switch
(`vivante::owned::enabled`, off by default); `retire-twin` deleted the
switch and the twin (`tiled_copy.rs`), so the owned path is what every run
uses.

### The interfaces

- **`crate::gl::hooks`** (`src/gl/hooks.rs`): `OwnedLevel { off, pitch,
  layer_stride }`, `OwnedLayout { bytes, align, levels, level }`,
  `TexelRect { level, layer, x, y, w, h }` and the wrappers `owned_layout(type_,
  texfmt, w, h, layers, levels) -> Option<OwnedLayout>`, `unsafe
  write_texels(b, r, src, src_pitch)`, `unsafe read_texels(b, r, dst,
  dst_pitch)`. `BackendHooks` holds the three entries; `owns_no_layout` is
  the answer of the other back ends.
- **GL core** (`src/gl/texture.rs`): `owned_layout_of(t)` is the one
  question every path asks ("is this texture owned, and with what layout";
  `None` for an external texture, a 3D grid and a 3D texture on a back end
  without `native_layered_textures`); `owned_bind(t)` builds the
  `GlesTextureBind` the two texel hooks are given (`owned = 1`);
  `owned_or` takes level offsets and bytes from the layout at allocation;
  `owned_base_ok` refuses storage off the layout's alignment;
  `chain_back(c, ti)` makes a pending GPU mip chain come back before a CPU
  reader (`return_mipmap_chain` is the wait).
- **`yakogl::vivante::owned`** (`src/vivante/owned.rs`): `Kind`
  (`Tex2D`, `Cube`, `Array2D`, `Tex3D`), `Level`, `Layout`, `PAD_X` (16),
  `layout_of(type_, texfmt, w, h, layers, levels)`
  (the class predicate), `bind_layout(b, levels)` (the layout of a binding),
  `touched(layout, level, x, y, w, h)` (the byte range a rectangle covers,
  for the cache flush and invalidate), `write_rect` and `read_rect` (tile and
  untile a rectangle of one layer, both planes of a 128-bit level), and
  `owned_layout` (the layout function itself, `pad_x` its only knob).
- **`src/vivante/tiled_texels.rs`**: the pure rectangle tile/untile
  (`tile_rect`, `untile_rect`, `tile_rect_planes`, `untile_rect_planes`) and
  the chain formulas (`tiled_layout`, `volume_tiled_layout`) that
  `owned.rs` and `tiled_copy.rs` share.
- **`owned_desc::owned_descriptor(layout, t, base_gpu)`**
  (`src/vivante/owned_desc.rs`): the texture descriptor words of an owned
  binding; `texture.rs` `fill_descriptor` calls it for a binding with
  `owned` set, so `tiled_copy::lookup` is not asked for it.
- **Back-end arms**: `hooks.rs` `hook_owned_layout` and `hook_write_texels`
  (with `owned_rect`, `touched_ranges`, `rows_bytes`), `storage.rs`
  `gc_read_texels` (the `read_texels` entry; waits for the kicks that write
  the texture, invalidates, untiles) and `owned_write_pending`.
- **`mipmap.rs`**: `gc_owned_chain(base, layout, layer, levels)` draws one
  layer's levels 1.. in place into the tiled resource; `chain_owned` calls it
  per layer from `gc_generate_mipmap`, and `owned_cpu_chain` is the in-place
  CPU box filter when the GPU refuses.

### Path by path

| Row | Path | Carried today by | Still to come |
|---|---|---|---|
| 1 | glTexImage2D/3D | `owned_or` (layout and offsets), `texture_write_rect` to `texture_write_rect_owned` to `hooks::write_texels` | none |
| 2 | glTexStorage2D/3D | `owned_or`, as row 1 | a host test (item owned-texstorage-test) |
| 3 | glTexSubImage2D/3D | `texture_write_rect_owned` per slice, after `settle_texture` | none |
| 4 | PBO unpack | the same function; the PBO is its source pointer | a host test (item owned-pbo-test) |
| 5 | compressed, ETC decode | not owned; a decoded format takes rows 1 and 3 | none |
| 6 | glCopyTex(Sub)Image2D, glCopyTexSubImage3D | destination: `texture_copy_from_fb` to `texture_write_rect` to `texture_write_rect_owned`; source: `framebuffer::owned_read` | a host test (item owned-copytex-test); an RS copy is a speed-up only |
| 7 | glGenerateMipmap, GPU | `backend::generate_mipmap` to `mipmap::gc_generate_mipmap`, `chain_owned`, `gc_owned_chain` (RGBA8 2D, cube faces, array layers); `gc_return_mipmap_chain` is the wait | GPU chain of other formats and of 3D (item tiled-mipmap built the RGBA8 one) |
| 8 | glGenerateMipmap, CPU | for an owned 2D, cube or array texture `mipmap::owned_cpu_chain` filters in place (`owned::read_rect`/`write_rect`) when the GPU refuses; the GL core's own filter in `texture.rs` is not routed | a 3D owned texture: both refuse and the GL core filters it as linear (wrong), so the filter has to be routed through `hooks::read_texels`/`write_texels` before `retire-twin` |
| 9 | render to texture: attach, address | `framebuffer::owned_attachment_storage`, `owned_level_pitch`, `attachment_owned_n`; `chain_back` in `glFramebufferTexture2D`/`TextureLayer`; `draw.rs` sets `GlesDraw::target_tiled` | `widen_for_render` (R8/RG8 widened to RGBA8) copies the storage texel by texel with `gpu_read`/`gpu_write` and has no owned arm: an owned R8 or RG8 cube, array or 3D texture attached as a render target is widened through its tiled bytes, which is wrong (not an item yet) |
| 10 | render to texture: draw, clear | back end: `backend.rs` `owned_target`, `owned_stride`, `owned_target_refusal`, `owned_rt` (PE TILED in place, depth super-tiled beside it); refuses an owned level beside other colour targets, a 128-bit one and a draw through the 4x scratch or bottom-up | item tiled-render landed the single-target case; the refused shapes and the clear are not shown here |
| 11 | glReadPixels, PBO pack | `framebuffer::owned_target`, `owned_read` in 1024-texel chunks (`OWNED_CHUNK`) to `hooks::read_texels` to `storage::gc_read_texels` | a host test for the pack path (item owned-pbo-test) |
| 12 | glBlitFramebuffer colour | `blit.rs` `owned_scratch` (untile through `owned_read`), blit on the scratch, `owned_write_back` (`hooks::write_texels`) | a host test (item owned-blit-test) |
| 13 | glBlitFramebuffer depth | not owned | none |
| 14 | CPU sampling in transform-feedback capture | `settle_for_read` now calls `chain_back`; `resolve_sampler`/`bound_of` still read `level_off` as linear rows, so an owned texture is read wrong | route its fetches through `hooks::read_texels` (not yet an item) before `retire-twin` |
| 15 | re-layout keeping levels | `relayout_keeping_levels`, `relayout_3d_keeping_levels` through `owned_level_out`/`owned_level_in` (`hooks::read_texels`/`write_texels`) | an out-of-chain level kept by the GL core (item relayout-outchain) |
| 16 | EGLImage of a texture | not routed; `egl.rs` reads the storage as linear | refuse an owned texture as image source (step A) or carry its layout (step B, item tiled-vs2d) |
| 17 | `storage_back` / `storage_current` | nothing to write back for an owned texture | W10's `RsNewer` and W11's chain arms go in `retire-twin` |
| 18 | debug dumps | `dump_cube_atlas`, `dump_bound_texture` still read linear rows | route through `hooks::read_texels`, debug only |
| 19 | sampling | `fill_descriptor` to `owned_desc::owned_descriptor`; `draw.rs` sets `GlesTextureBind::owned` from `owned_layout_of` | a vertex-sampled plain 2D texture: `tiled-vs2d` (`layout_of` answers `None` for a `Tex2D` of narrower than 8-byte texels today) |

What the twin still does with all of this on: it makes no copy for an owned
binding, but the budget, the 16-entry table, the eviction, `wanted_vs` and the
EGL, dump and transform-feedback readers above are what `retire-twin` and
the items before it remove or route.

Two things the note's text above still describes as the plan and the code
has settled otherwise: the GL core keeps no copy of the layout answer
(section 3), and a cube or 2D array of `GLES_TEXFMT_R32F` is not owned yet
(`r32f-owned`, item 2 as built). The HALIGN SIXTEEN layer step of a layered
chain is unmeasured, from Mesa (section 1); `owned::PAD_X` is the one place
to change to 4 should the board refute it.
