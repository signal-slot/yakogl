<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000UL: a 64-bit integer colour target beside another target

How the back end draws an RGBA16I/UI or RG32I/UI colour target beside other
targets, and what only the board can answer. The design this note held built
a tiled shadow per target in `src/vivante/wide_target.rs`. That module is
deleted (history): every such target is now owned tiled storage drawn in
place, or the draw is refused by name. The section and step numbers are kept
because other notes cite them.

This was RC1 of `docs/es3-cts-failures.md`, the refused draw of dEQP-GLES3
`fragment_out` (issue #24). Related notes: `docs/es3/int-rt-gc.md` (what is
drawn), `docs/notes/gc-128bit-render-targets.md` (the RGBA32I/UI plane
pairs), `docs/notes/gc-tiled-storage.md` (the storage).

## (1) Why such a draw is tiled

**The hardware fact.** The PE misplaces 64-bit pixels in a LINEAR colour
surface: it moves 16-byte pixel pairs inside a row (gl_test case 44, record
`got 0x20000004 want 0x00c2073e`). Mesa never renders a linear target on
this core, so it never meets it. A 64-bit target therefore must be rendered
TILED.

**One switch for every target.** The 8-RT bank's `RT_CONFIG` has no bit
that tells TILED from LINEAR: `PE_LOGIC_OP.SINGLE_BUFFER` switches every
target of a draw between linear and tiled (Mesa `etnaviv_state.c:532-539`).
So a draw with a 64-bit target tiles all its targets, the 32-, 16- and 8-bit
ones too. `RT_CONFIG` does have SUPER_TILED bits (`src/vivante/regs.rs`):
`emit_pe_state` sets them for a 4x draw of several targets in place, and for
no other draw; no board has run them yet.

## (2) What a mixed draw needs

**Every target owned.** `owned_mrt` (`src/vivante/backend.rs`) takes a draw of
several hardware targets whose every target is an owned image, and gives each
its own address and the 16-padded row of its level. One image on two draw
buffers is drawn. Splitting a mixed draw into one pass per target was
rejected: depth, stencil, occlusion queries and `gl_FragDepth` are per draw.

**Strides.** `PE_RT_CONFIG` takes `RT_CONFIG_STRIDE(level->stride)` in Mesa
(`etnaviv_state.c:329-330`), the same `level->stride` `PE_COLOR_STRIDE` takes
(`:302`): each slot's stride is its level's padded row, as it is.

**SINGLE_BUFFER** is 2, or 3 when a target is 16 bits or narrower: Mesa's
`util_format_get_blocksize(..) <= 2` on any colour buffer
(`etnaviv_state.c:263-267,536-539`; `OwnedMrt::single`).

**Clears.** A colour clear is a draw of the clear quad over the framebuffer's
targets; `clear_takes` gives the targets the clear does not take mask 0.

**Partial colour masks.** Slot 0 takes the mask through `PE_COLOR_FORMAT`
COMPONENTS, slots 1 and up through `pe_halti5_rt_colormask_components`. For a
64-bit target the meaning of the four bits is the PE's: RGBA16I has four
channels in 64 bits, RG32I two 32-bit channels in the `G32R32F` format.

**Refused** (`draw_one`, `owned_target_refusal`): an owned target beside one
in linear storage, a draw of several targets through the 4x scratch, a
bottom-up draw.

## (3) The steps of the design

History: steps 1 to 4 and 7 built the shadow for several targets and handed
it every attachment's CPU view; they went with `wide_target.rs`. Two steps do
not depend on the storage and stay open (section 6):

5. **Slot-0 blend rule**: slot 0 takes `blend && !integer(target_format)` as
   slots 1 and up do (`rt_blend`).
6. **Mask words for 64-bit targets**: the component mask of an RG32 and an
   RGBA16 slot.

## (4) Host tests

`tests/es3_int_rt_mrt_gc.rs`, `tests/es3_int64_mrt_gc.rs`,
`tests/es3_int64_mrt_beside_gc.rs`, `tests/gc_tiled_storage_mrt.rs` and
`src/vivante/backend_tests_wide_mrt.rs`. The stand-in GPU models the 4x4
tiling, so they check the addresses, strides and the read path, not that the
PE stores the right bits.

## (5) What only the board shows

The questions the design left for the i.MX8MP (the Armadillo-X2 while the
Verdin is away); this note cites no record that answers them:

1. that the 8-RT bank's slots honour the 4x4 tiling under SINGLE_BUFFER;
2. SINGLE_BUFFER 3 with a 64-bit target in the draw: Mesa writes it;
3. narrow integer and unorm targets (R8I, RG8I, R16I, RGB8, RGB10_A2)
   rendered tiled in a bank slot, bit for bit;
4. partial colour masks on RG32 and RGBA16 slots (masks 0x1, 0x2, 0x5, 0xf);
5. that `UIF32` keeps 32 bits in an MRT slot, with values above 2^24 and
   negative ones;
6. dEQP `functional.fragment_out.*`, `fbo.completeness` and `fbo.color`.

## (6) What is implemented, and what is open

A 64-bit integer target beside other draw buffers, 64-bit or narrower
(RG32I + R8I + RGB8, the 64-bit one in any slot), and several RGBA16F targets
are drawn and cleared in place (section 2). Steps 5 and 6 of section 3 are
open: slot 0 takes `PE_ALPHA_CONFIG` from the draw's `blend`, and the mask
words are written as for a 32-bit target.

## Sources

Mesa etnaviv (MIT) facts are those of `gc-128bit-render-targets.md`
(`etnaviv_state.c:532-539` SINGLE_BUFFER, `etnaviv_blend.c:150-200` per-RT
masks and blend); only `third_party/mesa-26.2.1/UPSTREAM` and its
`include`/`src` headers are vendored, the driver sources were not
re-read for the design. A later step re-read
`src/gallium/drivers/etnaviv/etnaviv_state.c` of the `mesa-26.2.1` tag
(MIT) for the SINGLE_BUFFER value and the RT_CONFIG stride; its line
numbers are that file's. No GPL kernel source was read.
