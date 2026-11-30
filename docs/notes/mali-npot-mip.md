<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: the mip chain of a non-power-of-two image (D-NPOTMIP)

glmark2's refract scene builds its colour texture at twice the canvas
(1600x1200 at the default 800x600: both sides NPOT) with
`GL_LINEAR_MIPMAP_LINEAR` and `glGenerateMipmap`. On the Mali the GL core lays
no chain out for it, so the texture keeps one level and is sampled without a
mip filter (`tests/mali_npot_mip_gl.rs` pins that). panfrost gives it the full
chain of 11 levels (floor rule: 1600, 800, 400, 200, 100, 50, 25, 12, 6, 3, 1
wide). It is a picture difference only: no GL error, no refusal.

The fix has two halves. The back end's half is in; the GL core's half is a
separate item.

## The back end (done)

- `level_at` (`src/mali/backend.rs`) already finds level l of a single image by
  the floor rule: `max(w >> l, 1)` x `max(h >> l, 1)`, every level on level 0's
  row pitch (`stride_texels`), each starting on the next `MIP_LEVEL_ALIGN` (64)
  bytes after the rows of the one before. Nothing in it needs a power of two.
- `texture_of` therefore refuses an NPOT chain only for stacked layers (a cube
  map or a 2D array): `NOT_BUILT_TEXTURE_NPOT_CHAIN`, "a mip chain of a
  non-power-of-two cube map or 2D array". Their stacked faces would need the
  core to lay each level's `layers` faces out by the floor rule too, and the
  core keeps one level for them on this back end.
- `src/mali/npot_mip_tests.rs` describes such bindings: refract's 1600x1200
  with 11 levels, chains that reach 1 on one side first (24x40, 40x24, 3x5),
  the power-of-two control, and the refusal of an NPOT array's and cube's
  chain. The expected offsets come from the rule above, not from `level_at`.
- No Mesa 26.2.1 / drm-shim reference descriptor of an NPOT chain is recorded
  yet; the descriptor's per-level planes are built as for a power-of-two chain,
  which `frame_tex_tests.rs` compares with the board's trilinear trace.

## The GL core (open, a separate item)

`npot_mip_chains(layers)` in `src/gl/texture.rs` is
`native_layered_textures() || (mip_level_align() == 0 && layers <= 1)`, false
for the Mali (`mip_level_align` 64, not layered). The change that makes the
core hand the back end the chain:

- `npot_mip_chains`: `native_layered_textures() || layers <= 1`. The V3D and
  GC7000 (layered) and the PowerVR (`mip_level_align` 0) answer as before.
- `chain_layout_npot`: `multi` also for `npot_chain && pot_stack && lvl_align
  != 0`, so the chain is laid out by the power-of-two rules on level 0's pitch
  (the PowerVR's `pot_chain_layout` path, `lvl_align == 0`, is untouched).
- `tests/mali_npot_mip_gl.rs`: the "level 0 only today" pin goes and the
  ignored panfrost test runs.

It is kept out of this change because `src/gl/texture.rs` is plan #360's while
#360 runs, and a change there reaches every row of the CI gate. An earlier
attempt of plan #367 carried both halves and a GL-level test of the draw
(`tests/mali_refract_draw.rs`, not committed); its pull request ran past the
CI's time limit. That test is to be written again with the core half.

On the board refract also needs its shader compile refusals cleared before a
run shows the chain.
