<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000: 128-bit render targets as Mesa etnaviv handles them

> Removed code: `src/vivante/tiled_copy.rs`, the derived tiled twin, is deleted
> (issue #24). What this note says of it, `tiled_copy::` names included, is
> history: `second_plane_offset` is `vivante::owned::Layout`'s, and `tile_planes`
> is `vivante::tiled_texels::tile_rect_planes`.

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `da14d65e4499e66468094be52bff9ea0915a695e`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

What Mesa's etnaviv does with RGBA32I, RGBA32UI and RGBA32F colour
buffers on a HALTI5 GC7000, and what it means for `src/vivante/**`.
Read from Mesa 26.2.1 (tag `mesa-26.2.1`, commit
`da14d65e4499e66468094be52bff9ea0915a695e`, checked out whole; only
`third_party/mesa-26.2.1/UPSTREAM` is vendored). Paths are
`src/gallium/drivers/etnaviv/` unless they start with `src/etnaviv/`. The
core is the GC7000UL, model 0x7000, revision 0x6204
(`src/etnaviv/hwdb/nxp/gc_feature_database.h:18841-18842`, row
`gc7000ULN_v123`). Its row has `HalfFloatPipe` 1 (`:19026`) and Halti0 to
Halti5 all 1 (`:19038`, `:19058`, `:19127`, `:19152`, `:19157`, `:19172`).
Nothing here was run: it is Mesa's source, not a measurement of the
i.MX8MP.

yakogl draws RGBA32I and RGBA32UI targets the same way (section 4 and
"Implementation sequence"). The pixel engine has no 128-bit format, but that
does not stop the target from being drawn: it is two 64-bit planes.
`docs/es3/int-rt-gc.md` section 2 still describes the refusal that came
before; on that point it is out of date.

## (1) Does Mesa offer RGBA32I/UI/F as render targets here? Yes

`gpu_supports_render_format` takes the 128-bit formats before the generic
pure-integer and float test:

```
if (format_is_128bit(format))
   return VIV_FEATURE(screen, ETNA_FEATURE_HALF_FLOAT);   /* etnaviv_screen.c:501-503 */
```

It first needs `translate_pe_format(format) != ETNA_NO_MATCH`
(`etnaviv_screen.c:474-477`), which holds because the three formats have a
PE column, `G32R32F` (`etnaviv_format.c:229-230,233`). On this core
`HALF_FLOAT` is 1 (`gc_feature_database.h:19026`), so
`etna_screen_is_format_supported` with `PIPE_BIND_RENDER_TARGET` allows
all three (`etnaviv_screen.c:574-575`). The same format is also a sampler
view on HALTI5 (`:424-430`, integers need HALTI5, floats HALF_FLOAT).
`format_is_128bit` names exactly `R32G32B32A32_FLOAT`, `_SINT` and
`_UINT` (`etnaviv_format.h:86-96`).

The cost is half the render targets. The core has 8 (`num_rts`, HALTI2 or
later: `etnaviv_screen.c:774-777`) and the screen reports
`max_render_targets = num_rts / 2` = 4 whenever the core is HALTI2
(`etnaviv_screen.c:299-304`), "to reserve half of the available render
targets for emulation". The comment names float formats; the same
reserve serves the integers, since they use the same machinery.

## (2) How: two G32R32 planes, written as two MRT slots

There is no 128-bit PE format. The PE columns of the three rows are the
64-bit `G32R32F` for float and for both integer classes
(`etnaviv_format.c:229-230,233`, "emulated format"), PE enum value 0x15
(`src/etnaviv/hw/state_3d.xml.h:101`; ours `driver/src/vivante/hw/state_3d.xml.h:102`).
The integer classes also render as `G32R32F`, the same as
`R32G32_SINT/UINT` and `R32_SINT/UINT` do (`etnaviv_format.c:136-137,209-210`),
with the shader's bits stored raw. Mesa sets `COLOR_OUTPUT_MODE_UIF32`
for every 32-bit-component target (`etnaviv_translate.h:417-424`; enum
`state_3d.xml.h:131` in Mesa, 0x2, "UI or F32"), so an integer value goes
through the pipeline as its bit pattern.

**Resource layout.** The same two stacked planes as the 128-bit texture
(`docs/notes/gc-128bit-texture-sampling.md`). `setup_miptree` takes the
stride and layer stride of the 64-bit twin
(`translate_format_128bit_to_64bit`, `etnaviv_format.h:70-83`) and doubles
the level size (`etnaviv_resource.c:315-338`). Plane 1 (B,A) starts
half-way into the level, `size * depth / 2`
(`etna_resource_level_second_plane_offset`, `etnaviv_resource.h:91-94`).
The resource is always `ETNA_LAYOUT_TILED` (`etnaviv_resource.c:592-594`)
and never has tile status (`:165-167`).

**Framebuffer: one GL attachment becomes two hardware targets.**
`etna_fb_expand_128bit` (`etnaviv_state.c:135-165`) runs first in
`etna_set_framebuffer_state` (`:229`). For each 128-bit colour
buffer `i` it appends a copy of the same surface in the next free slot
(`:156-160`, `fb->cbufs[next_slot] = fb->cbufs[i]`, same resource, same
format), and records:

- `rt_offset[next_slot]` = the plane-1 offset (`:158`), added to the
  slot's PE address for both pixel pipes (`:277-278`);
- `rt_companion[i]` = `max_render_targets + k` (`:141,153`), the shader
  output index of the B,A half (4, 5, ... on this core);
- `rt_output[next_slot]` = that same index (`:159`); and
  `companion_src[next_slot] = i` (`:154`).

Each hardware slot is then programmed like any render target:

- PE format: slot 0 in `PE_COLOR_FORMAT` as an extended format
  (`fmt >= PE_FORMAT_R16F`, `:281-284`), slots 1 and up in
  `PE_RT_CONFIG[rt-1]` (`:329-331`), both `G32R32F`. Stride is the
  64-bit twin's (`:302`, `level->stride`). Super-tiled bits only if the
  layout is (`:288-296,332-336`); the 128-bit layout is plain TILED.
- Output mode: `translate_output_mode(surf->format, halti5) << (4*rt)` into
  `PS_CONTROL_EXT` (`:377`) = UIF32 for both planes
  (`etnaviv_translate.h:419-424`). Saturation is off (not unorm, `:364-366`).
- `RT_COUNT(rt - 1)` counts the planes (`:389-391`).
- `ps_output_remap[rt] = rt_output[i]` (`:383`): the shader's output index
  for the slot. `etna_link_shaders` turns it into `PS_OUTPUT_REG`,
  `fs->ps_color_out_reg[remap[i]]` (`etnaviv_shader.c:205-221`).
- TS: no tile status for either plane (`etnaviv_resource.c:165-167`;
  `etna_fb_rt_ts_mask`, `etnaviv_state.c:168-195`, skips a level without
  `ts_size`). `COLOR_TS_MODE` stays off for them.
- Single buffer: `PE_LOGIC_OP.SINGLE_BUFFER` is 2 for a tiled target on a
  SINGLE_BUFFER core, "one switch ... not a separate one per color
  buffer" (`:532-539`). So every target of the draw, the planes too,
  is tiled.
- Colour mask and blend: the companion has no blend state of its own.
  `etnaviv_blend.c:153-163` shifts the user's mask down, `(mask >> 2) & 3`,
  so the B,A bits mask the plane's R,G. Slot 0 takes the user's R,G mask
  from `rt[0]` as usual.

**Shader output.** `etna_nir_lower_128bit`
(`etnaviv_nir_lower_128bit.c:173-212`, run from
`etnaviv_compiler_nir.c:1300` after `etna_nir_lower_texture`) rewrites a
store to the 128-bit colour output `FRAG_RESULT_DATA0 + i`:
`lower_128bit_output` (`:44-87`) splits the vec4 into `vec4(r, g, 0, 0)`
stored to the original output (type forced to vec4 of the same base) and
`vec4(b, a, 0, 0)` stored to a new `etna_128bit_companion` output at
`FRAG_RESULT_DATA0 + rt_companion[i]` (`:21-42`), honouring the
write mask. The bits are kept: no int-to-float conversion
(integers keep their own base type). The shader is a variant: the key
carries `has_128bit_rt`, `rt_is_128bit` and `rt_companion[]`
(`etnaviv_shader.h:65,77-78`), set from the framebuffer
(`etnaviv_context.c:399-402`), and the key compare takes the slow path
when either is set (`etnaviv_shader.h:85-91`). A vertex-stage or
fragment-stage sampler of a 128-bit texture is the same family: the
companion look-up joined into a vec4 (`:90-170`; yakogl has this half,
`src/shaderc/online/vivante/wide128.rs`, `docs/notes/gc-128bit-texture-sampling.md`).

**Clear.** Not by one operation. Without tile status the RS clears plane
0 with `(g << 32 | r)` and plane 1 with `(a << 32 | b)`, a
`VIVS_GL_FLUSH_CACHE` and a PE-to-RA stall between the two
(`etnaviv_rs.c:399-419`, plane offset `:414-416`). On a BLT core, two
`emit_blt_clearimage`, the second at the plane offset
(`etnaviv_blt.c:452-465`). The GC7000UL's BLT use is not read here:
`wide_target.rs` records no BLT engine on this core.

**Blit and copy.** The BLT path maps the format to its 64-bit twin and
copies twice (`etnaviv_blt.c:783-784,954-960`). The RS blit has no plane
code (`etnaviv_rs.c` names `format_is_128bit` only in the clear).

**CPU access.** A mapped 128-bit resource is tiled and untiled by
`etna_texture_tile_rgba32f` / `etna_texture_untile_rgba32f`, two 8-byte
planes in one pass (`etnaviv_tiling.c:136-158`, from
`etnaviv_transfer.c:235-243,489-496`).

## (3) The gate that refuses it

None, for this core. The only refusals are `HALF_FLOAT` missing
(`etnaviv_screen.c:501-503`), a missing PE format
(`etnaviv_screen.c:474-477`), and the attachment count: a 128-bit
colour buffer takes two of the eight slots, `etna_fb_expand_128bit` has
`assert(next_slot < PIPE_MAX_COLOR_BUFS)` (`etnaviv_state.c:150`) and
the screen reports 4 GL attachments (`etnaviv_screen.c:299-304`), so a
framebuffer of four attachments, all 128-bit, fills the eight slots. The
assert is the only driver check: the cap of four attachments is what keeps
a framebuffer within it.

## (4) What this means for yakogl

RGBA32I and RGBA32UI colour attachments are drawn, cleared and read back as
two `G32R32F` planes, at any draw buffer, alone or beside other targets.
RGBA32F is not drawn (ES 3.0 does not require it as colour-renderable
without `EXT_color_buffer_float`; `is_128bpp_target` in
`src/vivante/backend.rs` takes the integer surfaces only).

The planes use words the back end already had: `PE_FORMAT_G32R32F`
(`GC_PE_FORMAT_G32R32F`, as for RG32I/UI), `COLOR_OUTPUT_MODE_UIF32`, the
8-RT bank (`pe_rt_addr_8_pipe`, `pe_rt_config_8`) and the tiled shadow. The
texture-plane layout of `gc-128bit-texture-sampling.md` is the render layout
too. Our `PE_*` constants equal Mesa's for every `PE_FORMAT_*`,
`COLOR_OUTPUT_MODE_*` and `TEXTURE_FORMAT_EXT_*` name (compared against
`src/etnaviv/hw/` of 26.2.1).

What the design asks of yakogl, and why:

1. **Two hardware targets per attachment.** Up to four GL attachments give up
   to eight targets, the whole 8-RT bank.
2. **Every target of the draw is tiled.** The PE writes 64-bit pixels into a
   LINEAR surface at the wrong places (gl_test case 44,
   `src/vivante/wide_target.rs`), and `PE_LOGIC_OP.SINGLE_BUFFER` is one
   switch for every target of a draw (`etnaviv_state.c:532-539`). So a draw
   with a 128-bit target beside a 32-bit one needs every target tiled, and a
   linear storage of 16-byte pixels is split into the two 8-byte plane halves
   (R,G and B,A) before the draw and joined back after it.
3. **The fragment shader stores twice**, `(r,g)` to the output and `(b,a)`
   to a companion output, the analogue of `lower_128bit_output`.
4. **The colour mask is split**: plane 1's mask is `(mask >> 2) & 3`
   (`etnaviv_blend.c:153-163`).
5. **A clear is two plane clears**, and `glReadPixels` needs the 16-byte join.

## One variant for both keys

A fragment shader can need both 128-bit splits at once: it samples an
RGBA32F/I/UI texture (its look-up split into two `G32R32` plane look-ups,
the sampler plane key, `wide128::set_compile_planes`;
docs/notes/gc-128bit-texture-sampling.md) and it writes an RGBA32F/I/UI
target (its colour output split into two plane stores, the render-target
key, `wide128_rt::set_compile_rt_planes`; docs/notes/gc-128bit-rt-shader.md).
dEQP-GLES3's `shaders.derivate.*.texture.float_*.*_highp` cases are such
shaders: an RGBA32F texture drawn into dEQP's RGBA32UI "float" surface.
History: before `wide128_rt_variant` each key had only its own compiler entry
(`wide128_variant`, `rt_planes_variant` in `src/shaderc/online/backend.rs`),
so the GL core refused the draw by name, with no GL error, and the case read
back its clear.

`wide128_rt_variant` is the entry of both keys. It sets both keys around
one `variant_keyed` compile and puts both back after it, panic or not. Its
record key is `record_key` chained first as `wide128_variant` chains it
(`"wide128-planes"` and the plane key, then `"wide128-swizzle"` and the
lane sources when a keyed unit is not the identity) and then as
`rt_planes_variant` chains it (`"wide128-rt"` and the target mask), so a
record of both keys is never one of either single entry. An empty target
key is `wide128_variant` exactly and an empty plane key `rt_planes_variant`
exactly, record keys and bytes: no existing record moves. The two splits
do not meet in the code generator: one rewrites the look-ups, the other
the colour-output stores.

The GL core (`w128_variant_for`, `src/gl/draw.rs`) compiles every keyed
fragment stage through this entry, so a draw keyed by both is one slot of
the program's plane variant cache holding both keys. The vertex stage has
no render-target key and still takes `wide128_variant`. A blend variant
keeps neither key (it is compiled from the source and the facts alone), so
a draw that needs a front-facing twin and either key is still refused by
name.

## Implementation sequence

All the host steps are done. The numbers are kept because code and other
notes cite them. `docs/notes/gc-derivate-float-surface.md` describes the
drawn path and says what only a board shows.

0. **Board probe**: built as gl_test case 255 (below).
1. **Back end** (`src/vivante/backend.rs`). `GC_INTEGER_RT_FORMATS` holds
   RGBA32I/UI and `GC_INT_RT_PLANES` names them as the ones drawn as planes
   (both defined in `src/core/gpu/vivante.rs`); `pe_color_format` gives
   `G32R32F`. `hw_target_list` lists an attachment's R,G plane in its own
   place and its B,A plane after every ordinary target, up to
   `GC_MAX_HW_TARGETS` (8). `wide_targets_of` makes one
   `wide_target::Target` per GL attachment, with the CPU view and pitch of
   `attachment_view`; the draw makes them current with `prepare_targets`
   before it records anything and binds them with `bind_targets`.
   `hw_target_bound` gives a B,A plane its attachment's entry at
   `Bound::plane1`. A level in the back end's owned tiled layout is rendered
   in place instead, the second plane at
   `owned::Layout::second_plane_offset` (`owned_mrt`).
2. **Shadow** (`src/vivante/wide_target.rs`, pure helpers in
   `src/vivante/pe_target.rs`). A 128-bit entry is `planes_bytes` of the
   padded size, the second plane at `plane_offset`; tiling in calls
   `split_planes` and `retire` calls `join_planes` (Mesa's
   `etna_texture_tile_rgba32f` / untile, `etnaviv_tiling.c:136-158`). Other
   targets of the draw are tiled 4x4 at their own pixel size.
   `prepare_targets` never evicts a shadow of the same draw for another.
3. **Shader split** (`src/shaderc/online/vivante/wide128_rt.rs`,
   docs/notes/gc-128bit-rt-shader.md): a store to output `n` becomes `(r,g)`
   to output `n` and `(b,a)` to output `4 + k`. The draw key is
   `rt_planes_key` in `src/gl/draw.rs` and the variant is compiled at draw
   time, in a build with `shaderc-online` ("One variant for both keys",
   above). `PS_OUTPUT_REG` follows the remap (`HwTargets::output`).
4. **Colour mask**: `hw_target_mask`, through `plane_masks`.
5. **Clear and read-back**: `emit_clear` clears the planes with two passes of
   the clear quad, `(R,G,B,A)` into all but the B,A planes and then
   `(B,A,B,A)` into the B,A planes alone (`GcDraw::clear_planes`);
   `plane_clears` (`g << 32 | r`, `a << 32 | b`) is Mesa's clear words and
   the back end does not call it. For a linear storage, `glReadPixels` reads
   what `retire` joined.
6. **GL core**: `rt_format_drawable` (`src/core/backend.rs`) answers yes on
   the GC7000 through `INTEGER_RT_FORMATS`, so `refuse_undrawable_targets`
   (`src/gl/draw.rs`) lets the targets through.
7. **Tests**: `tests/es3_rgba32_int_rt_gc.rs`,
   `tests/gc_derivate_float_surface.rs`, `tests/es3_int_rt_gc.rs` and the
   unit tests of `wide_target.rs`.

### What is still refused

Each of these sets no pixel:

- A draw whose fragment shader needs a front-facing twin (it reads
  `gl_FrontFacing`, and the target's flip and `glFrontFace` call for the
  other sense) and also has a 128-bit sampler plane key or render-target
  key: `wide128_select` (`src/gl/draw.rs`).
- A draw with a 128-bit target that cannot render tiled, as for a 64-bit
  integer one (`draw_one`): a linear attachment without a CPU view, two
  targets that are one storage, a draw through the 4x scratch or bottom-up.
- A draw whose plane variant cannot be had (it does not compile, or there is
  no memory for it): `w128_variant_for`.

### The board probe: gl_test case 255

`driver/tools/pvrlab/gl_test_es3_rt128probe.inc` (`rt128probe`) draws one
16x4 RGBA32UI renderbuffer through the library's default GL path (the
render-target plane key, `hw_target_list`, the two-plane shadow), not a raw
command stream, and needs no knob. It draws a constant colour with values
above 2^24 and "negative" ones, a second colour, and a masked redraw
(`glColorMask` R and B only, so G and A must keep the first colour's words),
reads each back with `glReadPixels` and compares all 64 pixels bit for bit.
It prints one verdict line,
`gl_test: rt128probe: PASS|FAIL .../192 pixels bit-exact`, with the expected
and actual words of each plane. A failure is the finding: which word changed,
at which pixel. Pixels moved in 16-byte pairs is gl_test 44's PE fault (the
slot did not honour the tiling); `01000001` read as `01000000` is a 24-bit
path (UIF32 not raw on an MRT plane). The build and run commands are in the
file's header.
