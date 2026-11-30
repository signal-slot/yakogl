<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: the mip chain of a non-power-of-two image (D-NPOTMIP)

glmark2's refract scene builds its colour texture at twice the canvas
(1600x1200 at the default 800x600: both sides NPOT) with
`GL_LINEAR_MIPMAP_LINEAR` and `glGenerateMipmap`. The GL core used to lay no
chain out for the Mali, so the texture kept one level and was sampled without
a mip filter; panfrost gives it the full chain of 11 levels (floor rule: 1600,
800, 400, 200, 100, 50, 25, 12, 6, 3, 1 wide). It was a picture difference
only: no GL error, no refusal. The fix has two halves, both in.

## What code relies on

### The GL core (`src/gl/texture.rs`)

- `npot_mip_chains(layers)` is `native_layered_textures() || layers <= 1`:
  true for a single image on every back end, and for stacked layers only where
  the back end walks them. The V3D and GC7000 (layered) and the PowerVR
  (`mip_level_align` 0) answer as before; only the Mali (`mip_level_align` 64,
  not layered) changes.
- `chain_layout_npot`: `multi` also holds for `npot_chain && pot_stack &&
  lvl_align != 0`, so such a chain is laid out as a power-of-two chain is:
  level l is `max(w >> l, 1)` x `max(h >> l, 1)`, every level on level 0's
  pitch and on a 64-byte boundary. The PowerVR's `pot_chain_layout` path
  (`lvl_align == 0`) is untouched.

### The back end (`src/mali/backend.rs`)

- `level_at` finds level l of a single image by the same floor rule: every
  level on level 0's row pitch (`stride_texels`), each starting on the next
  `MIP_LEVEL_ALIGN` (64) bytes after the rows of the one before. Nothing in it
  needs a power of two.
- `texture_of` therefore refuses an NPOT chain only for stacked layers (a cube
  map or a 2D array): `NOT_BUILT_TEXTURE_NPOT_CHAIN`, "a mip chain of a
  non-power-of-two cube map or 2D array". Their stacked faces would need the
  core to lay each level's `layers` faces out by the floor rule too, and the
  core keeps one level for them on this back end.
- The halves depend on each other: the core's chain without the back end's
  would have made the Mali refuse refract's texture.
- No Mesa 26.2.1 / drm-shim reference descriptor of an NPOT chain is recorded
  yet; the descriptor's per-level planes are built as for a power-of-two chain,
  which `frame_tex_tests.rs` compares with the board's trilinear trace.

## Tests

- `src/mali/npot_mip_tests.rs` describes bindings made by hand: refract's
  1600x1200 with 11 levels, chains that reach 1 on one side first (24x40,
  40x24, 3x5), the power-of-two control, and the refusal of an NPOT array's
  and cube's chain. The expected offsets come from the rule above, not from
  `level_at`.
- `tests/mali_npot_mip.rs` drives the GL API and describes the draw's binding
  with `yakogl::mali::backend::host_texture_of` (host-test only; `mali_draw`
  returns `-ENODEV` on the host before it builds a texture).
- `tests/mali_npot_mip_gl.rs` pins what reaches the back end: 11 levels and the
  trilinear filter for 1600x1200.

On the board refract still needs its shader compile refusals cleared before a
run shows the chain.
