<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000: terrain's vertex maps, from a per-frame tiled copy to tiled storage

glmark2's terrain samples two 2D textures in its vertex shader. The GC7000
vertex stage reads no linear texture, so today each is tiled into a derived
copy (`tiled_copy.rs`) whenever its content changed, which for terrain is
every frame. With owned storage (`docs/notes/gc-tiled-storage.md`, section
1 step B) each map is one TILED resource that both stages sample in place,
written only when its content changes. Issue #24; item 3 of
`imx8mp-glmark2-cpu.md`.

## The textures

| texture | size, format | vertex shader sampler | written |
|---|---|---|---|
| height map | 256x256 RGBA8, 1 level, 2D | `tDisplacement` (`terrain.vert:40`) | rendered into every frame |
| normal map | 256x256 RGBA8, 1 level, 2D | `tNormal` (`terrain.vert:45`) | rendered into every frame |

glmark2 (`SceneTerrain::update`) moves `uvOffset` of the height map's
program every frame and renders the height map and then the normal map into
their FBO textures again, before the draw whose vertex stage samples them.

## Before owned storage: the tiled twin

This section is history: `tiled_copy.rs` and the switch that chose between
the twin and owned storage are deleted (issue #24, retire-twin).

`tiled_copy::prepare` -> `wanted_vs` tiled every plain 2D texture the vertex
stage samples. The copy is keyed by the storage's `content_gen` (a CPU
write) and `target_kick` (a render into it), so it is kept while the
texture is unchanged and made again after a write. Terrain renders into both
maps every frame, so its key moves every frame and the copy is remade every
frame: the copy is not redundant, the twin is. After a render the resolve
engine makes the copy in the stream (`rs_fits`, `emit_pending`), with no
`finish()`; otherwise the CPU tiles it (`refresh`, its tile-row runs in
`tile_layer`), with a zero fill of the destination, a `cache_invd` of the
source and a `cache_flush` of the copy.

`tests/gc_tiled_copy_reuse.rs` pinned that behaviour; it went with the twin,
and `tests/gc_tiled_storage_reuse.rs` holds its checks for owned storage.

## With owned storage: no copy

`owned::layout_of` answers for every uncompressed colour 2D texture (Mesa's
rule: every sampler resource TILED from its creation, `etna_resource_create`),
except a GL_R32F one, the class the GL core stores depth textures in. Then,
for each map:

- glTexImage2D allocates the layout (16x4 padding, HALIGN SIXTEEN, the
  GL core's chain of levels) and tiles the texels in through `write_texels`;
  glTexSubImage2D tiles its rectangle into the same storage. Those are the
  only CPU writes, one per content change.
- A render into the map (terrain's FBO pass) draws into the TILED level in
  place (`GlesDraw::target_tiled`, `owned_rt`, SINGLE_BUFFER(2)). The first
  render swaps its R and B bytes once for the texture's life (the GL core's
  `take_pe_order`); after that nothing on the CPU touches the map.
- The vertex stage and the fragment stage both sample the storage itself:
  the descriptor is `owned_desc`'s (TILED, HALIGN SIXTEEN, LINEAR_STRIDE the
  16-padded row, level 0 at the storage's base). `wanted_vs` makes no copy
  for an owned binding, so no RS copy, no CPU tiling and no allocation is
  made per frame; the draw after the renders is in the same kick.
- glReadPixels, blits and CopyTex* from a map untile through `read_texels`
  (`gc-tiled-storage.md` section 2, rows 6, 11, 12).
- An EGLImage of a map is refused (EGL_BAD_PARAMETER) until the image can
  carry the layout (section 2 row 16).

`tests/gc_tiled_storage_vs2d.rs` checks this on the host: two frames of the
terrain draw with unchanged maps, a glTexSubImage2D between frames, the
terrain frame with its renders into the maps, and the EGLImage refusal. The
host OSAL runs no GPU, so whether the texture unit reads the tiles right is
the Armadillo-X2's to show (plan #583's terrain session).

Owned storage is the only storage of these textures: the twin and the
`owned::enabled` switch are deleted (`gc-tiled-storage.md` section 5,
retire-twin).

## Not done

- A 2D GL_R32F texture the vertex stage samples still gets the twin; it
  becomes owned once the owned-layout question can tell colour from depth.
- Board: terrain's picture and ms a frame with owned storage (#16).
