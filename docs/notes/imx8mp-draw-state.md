<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# What a draw writes on the GC7000, and where YakoGL's state goes

Status: finished record, moved here from the driver docs on 2026-10-11. A map from Mesa's etnaviv written before the board arrived. The back end it planned is src/vivante/ (regs.rs, state.rs, backend.rs) and src/vivante/VIVANTE_NOTES.md.

Preparation for M6 of `docs/notes/imx8mp-gc-bringup.md`, written from Mesa's etnaviv
driver on this host (`src/gallium/drivers/etnaviv/etnaviv_emit.c`,
`etnaviv_state.c`, `etnaviv_texture_desc.c`) and the register descriptions in
`src/etnaviv/hw/`. It was written before any i.MX8MP was in the lab, and it is
still a map rather than a measurement: what YakoGL resolves per draw (the draw
struct the PowerVR backend consumes) against the registers a Vivante backend has
to write, so that backend could be written from a concrete list rather than
discovered register by register. The board arrived on 2026-09-20 and the backend
built from this map now draws on it, so most of what is described here has been
exercised — but the register meanings below remain Mesa's, not readings taken
from silicon. Where a value has actually been measured, the dated sections of
`imx8mp-gc-bringup.md` say so; that document, not this one, is the record of
what the hardware did.

The shape of the work is different from the PowerVR. There is no firmware and no
tiling: the CPU writes a flat register file through `LOAD_STATE` commands in a
command buffer, the front end fetches it, and a frame is one command stream.
Most GL state that the PowerVR lowers into shader variants is real hardware
state here.

## The command stream

`LOAD_STATE` writes N consecutive registers from the stream
(`cmdstream.xml.h`); Mesa's `etna_set_state()` is one register,
`etna_set_state_reloc()` one register holding an address the kernel patches. A
draw is `DRAW_INSTANCED` (or `DRAW_PRIMITIVES` on older cores), and a submit
ends with an `EVENT` command whose id the interrupt reports, which is the fence.

etnaviv tracks dirty groups (`ETNA_DIRTY_*`) and emits only what changed, in a
fixed order, because the hardware wants some registers written together. A first
backend can emit everything on every draw and optimise later; the order matters
more than the minimality.

## State groups

### Render target (`ETNA_DIRTY_FRAMEBUFFER`)

| what | registers |
| --- | --- |
| colour surface, stride, format | `PE_COLOR_ADDR` (reloc), `PE_COLOR_STRIDE`, `PE_COLOR_FORMAT` |
| depth surface, stride, format | `PE_DEPTH_ADDR` (reloc), `PE_DEPTH_STRIDE`, `PE_DEPTH_CONFIG` |
| depth range | `PE_DEPTH_NEAR`, `PE_DEPTH_FAR`, `PE_DEPTH_NORMALIZE` |
| multi-target config | `PE_RT_CONFIG_4`, `PE_RT_CONFIG_8`, `PE_MEM_CONFIG` |
| tile status (fast clear) | `TS_MEM_CONFIG`, `TS_COLOR_SURFACE_BASE`, `TS_COLOR_STATUS_BASE`, `TS_COLOR_CLEAR_VALUE`, and the depth equivalents |

YakoGL's window surface is linear XRGB8888; etnaviv's tiled layouts and the tile
status buffer are an optimisation to leave out of a first backend.

### Blend and colour mask (`ETNA_DIRTY_BLEND`, `BLEND_COLOR`)

`PE_ALPHA_CONFIG`, `PE_ALPHA_OP`, `PE_ALPHA_BLEND_COLOR`, `PE_COLOR_FORMAT`
(the colour mask is its `COMPONENTS` field), `PE_LOGIC_OP`, `PE_DITHER`, and on
HALTI5 the per-target `PE_HALTI5_RT_ALPHA_CONFIG`, `PE_HALTI5_RT_COLORMASK`.

This is the big difference from the PowerVR backend, where blending and colour
masks are compiled into fragment-shader variants: here they are state, so the
draw struct's blend fields map to registers and the shader table loses a
dimension.

### Depth and stencil (`ETNA_DIRTY_ZSA`)

`PE_DEPTH_CONFIG` (test, write, near and far), `PE_STENCIL_CONFIG`,
`PE_STENCIL_OP`, `PE_STENCIL_CONFIG_EXT`, `PE_STENCIL_CONFIG_EXT2`,
`PE_HDEPTH_CONTROL`. Two-sided stencil is the `EXT` registers.

### Rasteriser (`ETNA_DIRTY_RASTERIZER`)

`PA_CONFIG` (cull face, fill mode, front winding), `PA_LINE_WIDTH`,
`PA_WIDE_LINE_WIDTH0/1`, `PA_POINT_SIZE`, `PA_SYSTEM_MODE`, and
`SE_DEPTH_SCALE` / `SE_DEPTH_BIAS` for polygon offset.

### Viewport and scissor (`ETNA_DIRTY_VIEWPORT`, `SCISSOR_CLIP`)

`PA_VIEWPORT_SCALE_X/Y/Z` and `PA_VIEWPORT_OFFSET_X/Y/Z` (X and Y in fixed
point, `EMIT_STATE_FIXP` in Mesa), `SE_SCISSOR_LEFT/TOP/RIGHT/BOTTOM` and
`SE_CLIP_RIGHT/BOTTOM`. Mesa rounds the scissor outwards and intersects it with
the viewport; the scissor is in the same fixed-point format.

### Vertex input (`ETNA_DIRTY_VERTEX_ELEMENTS`, `VERTEX_BUFFERS`)

`FE_VERTEX_ELEMENT_CONFIG(n)` describes each attribute (format, normalised,
size, stream, offset); `NFE_VERTEX_STREAMS_CONTROL` and
`FE_VERTEX_STREAM_CONTROL` the strides; `NFE_VERTEX_STREAMS_BASE_ADDR` or
`FE_VERTEX_STREAM_BASE_ADDR` (relocs) the buffers;
`NFE_GENERIC_ATTRIB_CONFIG0/1` and `NFE_GENERIC_ATTRIB_SCALE` the constant
attributes. Indices are `FE_INDEX_STREAM_BASE_ADDR` (reloc) plus
`FE_INDEX_STREAM_CONTROL` for the type (`UNSIGNED_CHAR`, `UNSIGNED_SHORT` or
`UNSIGNED_INT`, so 32-bit indices are native here, unlike the PowerVR).

Unlike the PowerVR, non-float attributes are a hardware format here, so
YakoGL's per-draw float conversion of byte and short attributes can go.

#### Vertex streams (gc-vs-outputs-14)

On HALTI5 an element is `NFE_GENERIC_ATTRIB_CONFIG0` (stream, START: its byte
offset in the stream's vertex) and `CONFIG1` (END, NONCONSECUTIVE). Mesa 26.2.1
etnaviv builds them in `etna_vertex_elements_state_create`
(`src/gallium/drivers/etnaviv/etnaviv_state.c:724-772`): elements are taken
in order, a run is a stretch of elements of one stream each starting where the
previous one ends, END is measured from the start of the run, and
NONCONSECUTIVE is set on the run's last element only. START, END and the
stream's stride are 8-bit fields (`end_offset - start_offset < 256` is
asserted there).

Which arrays share a stream is decided above the driver: Mesa's GL front end
merges the arrays of one buffer, or of one client range, that have one stride
and one divisor and lie within one stride of each other into one binding
(`src/mesa/main/arrayobj.c:673-740`), and etnaviv gives each binding a stream.
dEQP's interleaved client arrays (the transform_feedback.array cases: a vec4
position and nine vec3 columns, stride 124) are one stream of ten consecutive
elements on Mesa.

YakoGL's GL core cannot hand the back end that layout: it converts every client
array into a packed float scratch of its own (`src/gl/draw.rs`, `pa.cpu`), and
the back end gave each attribute a stream. On the GC7000UL (measured on the
Armadillo-X2, standing in for the Verdin i.MX8MP) triangle draws with ten
such streams hung the GPU while every VS state word (`VS_OUTPUT_COUNT`,
`VS_INPUT_COUNT`, `VS_TEMP_REGISTER_CONTROL`, `VS_LOAD_BALANCING`, the HALTI5
output words, the PA and PS varying words) already equalled what Mesa
etnaviv computes for the same shader (`etnaviv_shader.c`, `etnaviv_emit.c`,
`etnaviv_compiler_nir.c`); the stream layout was the one difference left.

So `build_vertex_input` (`src/vivante/backend.rs`) interleaves the staged
arrays again: the staged arrays of one divisor and one row count share one
stream, laid out in element order into one per-draw copy in the frame arena,
each at its offset in the vertex, and the elements follow etnaviv's
START/END/NONCONSECUTIVE rule. The reproducer's draw then has Mesa's stream
and element words. A disabled array's constant (stride 0) keeps a stream of
its own. A shared stream stops growing before its stride would pass 255.
`tests/gc_vs_outputs_14.rs` holds the layout and the unchanged VS words.

Arrays of one buffer object, fetched in place, share a stream too when they
have one stride and one divisor and lie less than a stride apart. The stream's
base is the lowest array's address and START the distance from it, so every
element is read from the address it has in the buffer. They stay apart when
START or END would pass 255 or the distance is not whole dwords (Mesa's
etnaviv asks for 4-byte vertex input alignment). Two streams over one buffer
draw the same picture, but on the STM32MP257F-DK a long draw with a long
vertex program read much more memory through them than the same vertices
through one (`tools/cts/log/2027-01-01-mp2-glmark2-c3d1894e-refract-streams`).
`tests/gc_divisor_shared.rs` holds this layout.

The gc-vs-outputs-14 cases pass on the Armadillo-X2 with this layout. The
points cases with ten streams had passed on the board before it.

### Shaders (`ETNA_DIRTY_SHADER`)

The instruction words live in memory and the core fetches them through its
instruction cache: `VS_INST_ADDR` and `PS_INST_ADDR` (relocs),
`VS_NEWRANGE_LOW/HIGH`, `PS_NEWRANGE_LOW/HIGH`, `SH_ICACHE_CONTROL` (enable, and
a flush bit per stage), `VS_ICACHE_COUNT` / `PS_ICACHE_COUNT`, `SH_CONFIG`.
Older cores instead write the words into instruction memory (`VS_INST_MEM`),
which this part does not need.

Around them: `VS_START_PC` and `VS_END_PC`, `PS_END_PC`, `VS_INPUT_COUNT`,
`VS_TEMP_REGISTER_CONTROL`, `VS_OUTPUT` / `VS_HALTI5_OUTPUT` (the varying map),
`PS_INPUT_COUNT`, `PS_CONTROL`, `PS_CONTROL_EXT`, `PA_SHADER_ATTRIBUTES`,
`GL_VARYING_NUM_COMPONENTS*`, `GL_VARYING_COMPONENT_USE*`,
`PA_ATTRIBUTE_ELEMENT_COUNT`, `VS_LOAD_BALANCING`.

`yakogl/tools/vivante/` already produces every number in that list except the
addresses: the JSON it emits carries the code words, the temp count, the input
and output registers with their slots, `vs_pos_out_reg`, `ps_color_out_reg` and
`input_count_unk8`.

### Uniforms (`ETNA_DIRTY_CONSTBUF`)

`VS_UNIFORM_BASE` and `PS_UNIFORM_BASE` name the offsets in the constant
register file, and `SH_CONTROL_PS_UNIFORM` gates it on HALTI5; the values are
written as consecutive registers. The tool's `uniforms` array says which
constant register each GL uniform component lands in, which is what the backend
needs to turn a `glUniform*` call into stream words.

### Textures (`ETNA_DIRTY_SAMPLER_VIEWS`)

HALTI5 uses descriptors rather than a register bank per sampler:
`NTE_DESCRIPTOR_ADDR` points at a descriptor holding the surface address,
format, size and mip chain, and `NTE_DESCRIPTOR_SAMP_CTRL0/1` carry the sampler
state (wrap, min, mag, mip, LOD bias, compare). `etnaviv_texture_desc.c` builds
them, and `NTE_DESCRIPTOR_INVALIDATE` is what keeps the descriptor cache honest.

### Caches

`GL_FLUSH_CACHE`, with `COLOR`, `DEPTH`, `TEXTURE` and shader bits, and
`TS_FLUSH_CACHE`, are emitted before the state changes that need them; etnaviv
computes which from the dirty set at the top of `etna_emit_state`. Getting these
wrong is the likely first class of bug on hardware: the picture is right but
stale.

## What this means for the backend contract

`struct yakogl_backend` needs nothing new. The Vivante implementation is a
translation of the same draw struct into the registers above, and three things
get simpler than on the PowerVR: no blend or colour-mask shader variants, no
float conversion of vertex attributes, and no render-pass bookkeeping, because
the GPU is immediate mode. Two get harder: the texture descriptors, and the
cache flushes that the PowerVR firmware handled.
