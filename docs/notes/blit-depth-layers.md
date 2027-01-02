<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# glBlitFramebuffer depth: cube faces, array layers and stencil in a texture

`docs/notes/blit-depth-window.md` lists what `src/gl/blit.rs` refuses. This
note covers the depth of a cube face or a 2D array layer of a depth texture,
and stencil copied into or out of a texture: how `glBlitFramebuffer` reaches
them, and how the GL core keeps the one plane a back end has for such a
texture. Read from the code; nothing here is a board measurement.

**Today.** Depth is read from and written into a cube face or an array layer
of a depth texture. Where the GL core holds the texels, `depth_texels` finds
the image with `texture::image_off`; where the library owns the storage (the
GC7000UL), `owned_depth` reaches it through the texel hooks. A side of the
blit that is a renderbuffer or the window has its own conditions
(`blit-depth-window.md`). Stencil of an owned image goes through the same
hooks, whatever its face, layer or level. Elsewhere the only texture stencil
copied is that of level 0 of a 2D depth-stencil texture, through the plane the
back end keeps (`texture_plane_id`).

## (a) One depth buffer per face/layer, or one per texture?

**One per texture, on every back end that keeps a plane.** The id the GL core
gives a back end names only the object, so `depth_resolve`, `stencil_resolve`
and `ds_write` cannot name a face or a layer. The GC7000UL keeps no plane:
each image of its depth textures is drawn and read in place.

### The GL core: the id has no face, layer or level

- `context::ds_object_id` builds the id from the object's serial, marked for a
  texture. `ds_identity` (`src/gl/draw.rs`) gives a texture attachment that id
  with the size of the attached level; `ds_pair_id`, the `GlesDraw::ds_id` of
  an FBO, is built from the two attachments' names. `GlesDraw` has no field
  for the layer of the depth attachment.
- Which image the plane holds is the GL core's record:
  `framebuffer::stamp_depth_target` keeps the level (`DepthTarget`) and
  `texture::stamp_depth_layer` the face or layer (`DEPTH_LAYER`).
- The texels of a cube or array depth texture are stacked inside each level;
  `texture::image_off` gives the offset of one image.

### PowerVR (`src/pvr/backend.rs`)

A buffer's key is `DsKey`, which has no layer (`zs_keys`).
`pvr_backend_depth_resolve`, `pvr_backend_stencil_resolve` and
`pvr_backend_ds_write` find the buffer by its owner id (`ds_plane_buf`). The
plane of a texture is reached the same way as a renderbuffer's.

### V3D (`src/v3d`)

The 4.2 back end keys its buffers by `GlesDraw::ds_id` (`target_zs_bufs`,
`zs_keys`, `zs_buf`), again without a layer. `v3d_depth_resolve` finds the
depth by owner id, and `v3d_stencil_resolve` and `v3d_ds_write` find either
plane (`zs_plane_buf`). An image of another size under the same id gets a new
buffer. The 7.1 back end keeps its planes per object id too and has
`v3d71_depth_resolve` only.

### GC7000UL (`src/vivante`)

Its table has no `depth_resolve`, `stencil_resolve` or `ds_write`. Every depth
and stencil image is its GL object's own storage
(`docs/notes/gc-tiled-storage.md`), and the blit copies it through the texel
hooks.

### Mali (`src/mali/backend.rs`)

`mali_depth_resolve`, `mali_stencil_resolve` and `mali_ds_write` find the
plane by object id and aspect, with no layer.

### What this means today (pre-existing, not blit)

For the back ends that keep a plane. The tests cite these by number.

1. A draw into face or layer B after A: handled. `texture::depth_image_switch`
   resolves A into its own image first, and the draw is seeded from B's
   texels (`texture::depth_seed`).
2. A CPU read (a settle, a blit, a copy): handled. `texture::resolve_depth`
   writes the plane into the image it holds, not into face 0.
3. Sampling a cube or array depth texture after drawing into it does not
   resolve. `resolve_sampled_depth` (`src/gl/draw.rs`) skips those samplers,
   so as the code reads the sampler gets texels that are out of date.
4. A draw into another level: handled as 1, before the V3D replaces the
   buffer of the old size.

## (b) The GL-core design

**The back end's plane is a cache of one image.** The GL core records which
(level, layer) the plane of a depth texture holds. When a draw names another
image, `texture::depth_image_switch` resolves the plane into the old image's
texels and marks the texels newer, so that the draw hands the new image to the
back end (`GlesDraw::depth_texels`). A draw that clears the whole plane needs
no seed. The resolve waits for the kick that drew the old image. The back ends
take the seeded texels into their plane as they do for any CPU write of a
depth texture, so the design needs no entry or field of its own in
`src/core/backend.rs`.

Rejected: one id per face or layer. The id has no free bits, a new `GlesDraw`
field would touch every back end's keying, and a cube would take six of the
retained depth/stencil slots. A different `depth_gen` per layer is no better:
the resolve entries look a plane up by owner id alone.

For a blit:

- Depth: `depth_texels` takes a cube map or a 2D array like a 2D texture.
  `copy_depth` calls `resolve_depth` before it reads or writes a texture's
  texels, and the resolve writes the image the plane holds.
- Stencil: `texture_plane_id` answers only for level 0 of a 2D depth-stencil
  texture whose plane holds level 0. Any other texture stencil that is not in
  owned storage is `REFUSED_STENCIL`.

Limits:

- **A switch carries depth only.** The GL core keeps no stencil texels, so on
  a cube or array depth-stencil texture with a plane the next image does not
  get its own stencil back. A GL-core stencil store, resolved and seeded at
  the switch, would be the fix.
- The cost is one resolve and one seed per image switch.

## (c) Host tests

`tests/es3_blit_ds_layers.rs` holds the GL core's half over a stand-in back
end; `tests/es3_blit_ds_layers_pvr.rs`, `_v3d.rs`, `_gc.rs` and `_mali.rs`
repeat it over the real tables. The switch between faces, layers and levels is
`tests/es3_depth_image_switch.rs` and its `_pvr.rs`, `_v3d.rs`, `_gc.rs` and
`_mali.rs`. Each file's header says how to run it.
