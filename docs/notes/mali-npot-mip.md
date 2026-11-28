# Mali: the mip chain of a non-power-of-two image (D-NPOTMIP)

glmark2's refract scene builds its colour texture at twice the canvas
(1600x1200 at the default 800x600: both sides NPOT) with
`GL_LINEAR_MIPMAP_LINEAR` and `glGenerateMipmap`. panfrost gives it the full
chain of 11 levels (floor rule: 1600, 800, 400, 200, 100, 50, 25, 12, 6, 3, 1
wide). On the Mali today the texture keeps one level and is sampled without a
mip filter: a picture difference, never a GL error
(`docs/notes/mali-glmark2-forecast.md`, "Not reached on the host").

The fix has two halves. They land separately because they are in different
owners' files.

## Part B: the back end (landed)

The Mali samples a 2D chain in place, one plane per level, with `level_at`
(`src/mali/backend.rs`): level l is `max(w >> l, 1)` x `max(h >> l, 1)` on
level 0's pitch (`stride_texels`), and every level starts on the next
`MIP_LEVEL_ALIGN` (64) bytes after the one before. Nothing in that path needs
a power-of-two size. `texture_of` therefore refuses a non-power-of-two chain
only for stacked layers, a cube map or a 2D array
(`NOT_BUILT_TEXTURE_NPOT_CHAIN`, "cube map or 2D array"): the GL core keeps
one level for them on this back end, and their faces have no per-level
arithmetic here.

Tests (`src/mali/backend_tests.rs`, the `mali::` lib row):

- `each_refusal_is_the_exact_line_of_its_cause`: a 12x16 two-level 2D chain is
  built; the same chain as a 2D array of two layers is refused by name;
- `an_npot_2d_chain_is_described_in_place_level_by_level`: refract's 1600x1200
  (11 levels), a tall 24x40 (6 levels, on a 128-byte pitch) and the
  power-of-two control 1024x512 are described trilinear, every level at the
  offset the GL core's `chain_layout_npot` gives it, on level 0's pitch.

No behaviour changes on its own: the GL core gives the Mali no NPOT chain yet.

## Part A: the GL core (a separate item, after plan #360)

`src/gl/texture.rs` is plan #360's file, so this half is its own small change
rebased after it. What it changes (measured on the host with part B in place:
`tests/mali_npot_mip_gl.rs`'s ignored test then passes and refract's binding
carries 11 levels and the trilinear filter):

- `npot_mip_chains(layers)`: `native_layered_textures() || layers <= 1`, i.e.
  a single image keeps its chain on every back end. The V3D and GC7000
  (layered) and the PowerVR (`mip_level_align` 0) answer as before; only the
  Mali (`mip_level_align` 64, not layered) changes.
- `chain_layout_npot`: `multi` also holds for `npot_chain && pot_stack &&
  lvl_align != 0`, so such a chain is laid out by the power-of-two rules
  (level l `max(w >> l, 1)` x `max(h >> l, 1)`, level 0's pitch, 64-byte
  aligned), which is what `level_at` reads. The PowerVR's `pot_chain_layout`
  path (`lvl_align` 0) is untouched.
- `tests/mali_npot_mip_gl.rs`: the "level 0 only today" pin goes and the
  ignored panfrost test runs.

Part A must not land without part B: the core's chain alone would make the
Mali refuse refract's texture.

On the board refract still needs its shader compile refusals cleared before a
run shows the chain.
