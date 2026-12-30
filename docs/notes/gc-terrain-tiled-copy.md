<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000: terrain's vertex maps, from a per-frame tiled copy to tiled storage

> Removed code: the derived tiled twin (`src/vivante/tiled_copy.rs`) and the
> knobs `gc_tiled_sample` (W10) and `gc_tiled_chain` (W11) are deleted
> (issue #24). Each uncompressed texture and single-sampled renderbuffer is
> one owned TILED resource, depth ones SUPER_TILED, with no linear copy
> ([`gc-tiled-storage.md`](gc-tiled-storage.md) section 6).
> What this note says of the deleted parts and their tests is history: see
> "Before owned storage" below.

glmark2's terrain samples two 2D textures in its vertex shader, and the
GC7000 vertex stage reads no linear texture. Each map is one owned TILED
resource (`docs/notes/gc-tiled-storage.md`, section 1 step B) that both
stages sample in place, written only when its content changes. Issue #24;
item 3 of `imx8mp-glmark2-cpu.md`.

## The textures

| texture | size, format | vertex shader sampler | written |
|---|---|---|---|
| height map | 256x256 RGBA8, 1 level, 2D | `tDisplacement` (`terrain.vert:40`) | rendered into every frame |
| normal map | 256x256 RGBA8, 1 level, 2D | `tNormal` (`terrain.vert:45`) | rendered into every frame |

glmark2 (`SceneTerrain::update`) moves `uvOffset` of the height map's
program every frame and renders the height map and then the normal map into
their FBO textures again, before the draw whose vertex stage samples them.

## Before owned storage: the tiled twin (removed)

This section is history: `src/vivante/tiled_copy.rs` (removed) tiled every
plain 2D texture the vertex stage sampled into a derived copy, keyed by the
storage's `content_gen` (a CPU write) and `target_kick` (a render into it).
Terrain renders into both maps every frame, so the key moved and the copy was
remade every frame, by the resolve engine in the stream after a render and by
the CPU otherwise.

## With owned storage: no copy

`owned::layout_of` answers for every uncompressed colour 2D texture (Mesa's
rule: every sampler resource TILED from its creation,
`etna_resource_create`). For each map:

- glTexImage2D allocates the layout (16x4 padding, HALIGN SIXTEEN) and tiles
  the texels in through `write_texels`; glTexSubImage2D tiles its rectangle
  into the same storage. Those are the only CPU writes, one per content
  change.
- A render into the map (terrain's FBO pass) draws into the TILED level in
  place (`GlesDraw::target_tiled`, SINGLE_BUFFER(2)). The first render swaps
  its R and B bytes once for the texture's life (the GL core's
  `take_pe_order`).
- The vertex stage and the fragment stage both sample the storage itself:
  the descriptor is `owned_desc`'s (TILED, HALIGN SIXTEEN, LINEAR_STRIDE the
  16-padded row, level 0 at the storage's base). No RS copy, no CPU tiling
  and no allocation is made per frame, and the draw after the renders is in
  the same kick.
- glReadPixels, blits and CopyTex* from a map untile through `read_texels`.
- An EGLImage of a map shares its tiles, layout and all.

`tests/gc_tiled_storage_terrain.rs` checks the maps on the host over a run of
frames: the descriptors stay on the textures' own storage and nothing tiles,
copies or allocates after the upload. `tests/gc_tiled_storage_vs2d.rs` checks
the descriptor words, a glTexSubImage2D between frames, the frame with its
renders into the maps and the EGLImage. The host OSAL runs no GPU, so whether
the texture unit reads the tiles right is the Armadillo-X2's to show.

## Not done

- Board: terrain's picture and ms a frame with owned storage (#16, #24).
