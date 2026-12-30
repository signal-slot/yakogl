<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000UL: RGBA32I/UI render targets drawn as two planes (gc-derivate-float-surface)

Why dEQP-GLES3 `shaders.derivate.*.fbo_float.*` and `texture.float_*`
ended in a draw error on the GC7000UL, and the design the back end now
relies on to draw an RGBA32I/UI colour attachment: what is drawn, what is
still refused, and what a host cannot check. The draw error was fixed by
`9e2e67805` and `d9ac4ea29` (and `510e973de` for the highp `texture.float_*`
cases); the host test is `tests/gc_derivate_float_surface.rs`.

## The cause

dEQP's "float" surface is not a float target: it is an RGBA32UI
renderbuffer that the fragment shader writes with `floatBitsToUint`
(`es3fShaderDerivateTests.cpp:92`, `:732`, `:1084-1099`). The GC back end
did not render RGBA32I/UI (`GC_INTEGER_RT_FORMATS` left out
`GC_INT_RT_128BPP`), so the GL core refused every draw into it by name
(`refuse_undrawable_targets`, GL_INVALID_OPERATION). The pixel engine has
no 128-bit format; Mesa's etnaviv draws one as two 64-bit `G32R32F` planes
(`docs/notes/gc-128bit-render-targets.md`). Most of that path was already in
the tree, switched off: the hardware target list with plane tags
(`hw_target_list`), the PS words (`shader::ps_target_words`), the two-plane
tiled shadow (`wide_target.rs` `split_planes` / `join_planes`,
`bind_targets`), and the compiler's colour-output split
(`shaderc/online/vivante/wide128_rt.rs`) with the GL core's key
(`gl/draw.rs` `rt_planes_key`).

## What is drawn

- **The switch.** `GC_INTEGER_RT_FORMATS` holds every integer surface;
  `pe_color_format` gives RGBA32I/UI `G32R32F` (extended), each plane in the
  `UIF32` output mode (the register's bits, unconverted).
- **One shadow, two hardware targets.** `wide_targets_of` makes one
  `wide_target::Target` per GL attachment (16 bytes a pixel for a 128-bit
  one), not per hardware target. The B,A planes are listed after every
  ordinary target (`hw_target_list`) and have no entry of their own:
  `hw_target_bound` gives a B,A plane its attachment's entry with the
  plane-1 address (`Bound::plane1`). The R,G plane is the attachment's own
  hardware target (RT0's `PE_PIPE_COLOR_ADDR` for attachment 0), the B,A
  plane a bank target (`PE_RT_ADDR`, `PE_RT_CONFIG` `G32R32F`, the 8-byte
  plane stride). `SINGLE_BUFFER(2)`: every target of the draw is tiled.
  The shadow is tiled in from the GL core's linear, interleaved storage and
  joined back when the kick retires, as the 64-bit targets are.
- **The shader.** The GL core compiles the fragment shader's plane variant
  (`rt_planes_variant`): a store to the 128-bit output `n` becomes `(r,g)` to
  output `n` and `(b,a)` to the companion output `4 + k`. The compiler's
  selector takes colour outputs 4 to 7 only in a compile that carries a
  render-target plane key (`select.rs` `COLOUR_OUTPUT_SLOTS`); a user shader
  is still limited to the four draw buffers.
- **The clear.** The clear quad's shader has one output whose x,y the R,G
  plane stores, so a clear of a 128-bit attachment is two passes of the quad
  (`emit_clear`, `GcDraw::clear_planes`): every target but the B,A planes
  with `(R,G,B,A)`, then the B,A planes alone with `(B,A,B,A)` and no
  depth or stencil. This is Mesa's two plane clears
  (`etnaviv_rs.c:399-419`) done by the pixel engine.

## What is refused

`draw_one` refuses a draw with a 128-bit target that the shadows cannot
serve, as it does a 64-bit one: a target without a
CPU view, a draw through the 4x scratch or bottom-up, two targets that are
one storage. The GL core hands a CPU view of every attachment
(`GlesDraw::target_cpus`, `attachment_view`), so an RGBA32I/UI attachment
at any draw buffer, alone or beside others, is drawn through the shadows;
the dEQP derivate cases draw a single attachment 0.

## What only the board shows

Whether the GC7000UL's PE keeps all 32 bits of each word on a `G32R32F`
plane of the 8-RT bank under `UIF32`, and tiles the bank's second target
under `SINGLE_BUFFER(2)`: the family's cases pass on the Armadillo-X2
(the X2 records are the slices under `tools/cts/log/`, read with
`python3 -I tools/cts/slices.py families --rules
tools/cts/x2-gles3-families --board x2 --set gles3`). The host checks the words, the clear
passes and that the planes round-trip bit for bit through the shadow; it
does not run the GPU.
