<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000UL: the ES 3.00 texture look-ups (shadow, gradient, projective, offset)

Note of plan #380. How the Vivante code generator lowers each ES 3.00
texture look-up, and what Mesa source each lowering follows. **HOST-ONLY**:
what is written here is what the in-process compiler emits on the host; no
picture and no GPU have judged it. The board verdict belongs to the
Armadillo-X2 (the Verdin i.MX8MP being away). The shadow half is also in
`gc-shadow-compare.md`.

## 1. The dispatcher

Until plan #380 one `match` arm of `src/shaderc/online/select.rs` refused
every ES 3.00 texture look-up that `Sel::instr` did not already take ("an ES
3.00 texture look-up (a shadow sampler, an integer result, a gradient, an
offset or a cube fetch) is not selected yet"). `Sel::tex_es3`
(`select/tex_es3.rs`) now hands such an `Op::Tex` to one family, in this
order, first match wins:

| step | form | family file | entry |
|---|---|---|---|
| 1 | `shadow: true`, any form | `tex_shadow.rs` | `Sel::tex_shadow` |
| 2 | a non-float result | none (the old text, `NOT_SELECTED`) | not reached from GLSL: `vivante/int_tex.rs` gives every non-shadow integer sampler the float type |
| 3 | `proj: true` | `tex_proj.rs` | `Sel::tex_proj` (divide, then hand on) |
| 4 | `offset: Some` (`texelFetchOffset` too) | `tex_offset.rs` | `Sel::tex_offset` / `tex_offset_at` (an already divided coordinate) |
| 5 | `TexLod::Grad` | `tex_grad.rs` | `Sel::tex_grad` / `tex_grad_at` |
| 6 | implicit, bias or level on a shape the plain path does not take | `tex_proj.rs` | `Sel::tex_lod` |
| 7 | a leftover `Fetch` (a cube fetch, not in ES 3.00) | none | `NOT_SELECTED` |

All families emit through one builder, `builtins::tex_instr`
(`vivante/builtins.rs`: `texld`, `texldb`, `texldl`, `texldd`, `texldlpcf`,
`texldgpcf` and `txf`, with SRC0..SRC2). No GLSL source reaches
`NOT_SELECTED` today.

## 2. The instructions per family, and where each comes from

Source is Mesa 26.2.1's etnaviv (`etnaviv_nir_lower_texture.c`,
`etnaviv_compiler_nir.c`, `etnaviv_compiler_nir_emit.c`, and `nir_lower_tex.c`).
**Matched** would mean the compiler's words were compared with a listing from
`$ETNA_SHC` (the reference `etna_shc`). **Transcribed** means the lowering
was written from the Mesa source. In this plan the only reference listing is
the shadow one, and it was copied from another item's listing, not taken by
`$ETNA_SHC` here; every other family is transcribed. No listing was taken by
this item.

| family | what the selector emits | Mesa source followed | status |
|---|---|---|---|
| shadow, plain | `texld` with the reference in SRC2; `texldb` for a bias; the comparator rides in `SAMP_CTRL0` (bit 17 enable, bits 18-20 function) | `emit_tex`, `etna_emit_tex`; `etnaviv_texture_desc.c` (sampler) | words in `tests/es3_shadow_gc.rs` copied from the `etna_shc` listing of the shadow item (matched there, transcribed here) |
| shadow, level and gradient | `texldlpcf` (level in SRC1, reference SRC2); `texldgpcf` (SRC0 = P with the reference in w, SRC1 = P + dPdx, SRC2 = P + dPdy) | `etna_emit_tex` (`is_shadow ? TEXLDGPCF : TEXLDD`, `TEXLDLPCF : TEXLDL`); `legalize_txd_derivatives`, `legalize_txd_comparator` | transcribed; **`texldgpcf` has no reference listing at all** |
| gradient, no offset | an explicit level worked out of the gradients (`log2` of the larger scaled length; a cube through its major-axis face), then `texldl`. **No `texldd`.** | `nir_lower_tex.c` `lower_gradient` and `lower_gradient_cube_map` (Mesa's `lower_txd`) | transcribed; design in `gc-texgrad.md`. Mesa's etnaviv itself keeps `texldd`; whether to switch is open until the board's `texturegrad` cases run |
| gradient with an offset | `texldd`, SRC0 = the moved coordinate, SRC1 = coordinate + dPdx, SRC2 = coordinate + dPdy (never the raw derivatives) | `lower_txd_offset`, `legalize_txd_derivatives` | transcribed |
| projective | `rcp` of the last lane, `mul` of the whole coordinate, then `texld`, `texldb` or `texldl`; a shadow look-up divides the reference too | `nir_lower_tex.c` `lower_txp` / `project_src` | transcribed; the same two instructions `texture2DProj` always had |
| offset | no offset in the instruction: the coordinate moves by `offset / size`, size = base level (`texelFetchOffset`, bias, vertex), or `max(size >> level, 1)` for an explicit, gradient or fragment level (rounded `floor(lod + 0.5)` and clamped) | `nir_lower_tex.c` `lower_offset`; `etnaviv_nir_lower_texture.c` `lower_offset_filter`, `lower_tex_offset`, `lower_txl_offset`, `lower_txd_offset`, `calculate_coord` | transcribed |

Pass order is Mesa's `etna_nir_lower_texture`: the divide first, then the
offset, then the instruction. Hence `tex_proj` divides and calls
`tex_offset_at` or `tex_grad_at` with the quotient.

## 3. What only a board can judge

Nothing here says the sampled values are right. Open for the X2 board verdict:

- whether the texture engine's compare works on `EXT_R32F` texels (the
  `texture.shadow` uploads), PCF with LINEAR, the mip LINEAR to NEAREST rule
  against the `*_mipmap_linear` cases, the 32F reference clamp;
- `texldgpcf`, `texldlpcf`, `texldb` with a reference, and `texld` with SRC2:
  none has run on hardware, and `texldgpcf` has no reference listing;
- the `texturegrad` cases for the explicit-level lowering (against Mesa's
  `texldd`), and the cases of the projective and offset forms, whose
  arithmetic (a rounded level, a fixed-point level of the fragment form) is
  transcribed from Mesa;
- a 128-bit sampler with an offset or a gradient is still refused by its
  own name; a rendered depth texture sampled as a view with LESS..NOTEQUAL still fails the draw with `-ENOTSUP` (`7c35f9fb0`).

Everything above is HOST-ONLY except where it says board.
