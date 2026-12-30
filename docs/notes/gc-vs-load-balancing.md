<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000UL: the vertex load-balancing word for 10..16 outputs

How `src/shaderc/online/abi.rs` `vs_load_balancing` gives the GC7000UL's
`VS_LOAD_BALANCING` word, and why a vertex shader with 10..16 outputs is no
longer refused at compile. Item fix-gc-vs-outputs of plan #432 (issue #24):
on the X2, dEQP-GLES3 `transform_feedback` shaders with 14 and 15 outputs
were refused at compile or drew wrongly (cause ids `gc-xfb-varying-packing`
and `gc-vs-outputs-14`). The
cases of both pass on the Armadillo-X2.

## 1. The word is Mesa's, from the output count alone

Mesa 26.2.1 `src/gallium/drivers/etnaviv/etnaviv_compiler_nir.c:1178-1189`
(read from the release tree in the deps cache, `mesa-etna-26.2.1`; not
vendored):

```text
half_out = outfile.num_reg / 2 + 1      (varyings only; +1 for the position)
b        = (20480 / (vertex_output_buffer_size - 2*half_out*vertex_cache_size) + 9) / 10
a        = (b + 256 / (shader_core_count * half_out)) / 2
word     = A(min(a,255)) | B(min(b,255)) | C(0x3f) | D(0x0f)
```

Integer division throughout. On this part (galcore `gc7000UL_6200`: vertex
output buffer 1024, vertex cache 16, two shader cores) the bands no shipped
blob carries are:

| outputs | half_out | denominator | b | a | word |
|---|---:|---:|---:|---:|---|
| 10, 11 | 6 | 832 | 3 | 12 | `0x0f3f030c` |
| 12, 13 | 7 | 800 | 3 | 10 | `0x0f3f030a` |
| 14, 15 | 8 | 768 | 3 | 9 | `0x0f3f0309` |
| 16 | 9 | 736 | 3 | 8 | `0x0f3f0308` |

`abi.rs` already computed these (its test
`the_formula_reproduces_every_shipped_band` checks the same expression
against the nine counts 0..9 the shipped blobs carry). Mesa refuses a
shader only past `max_registers` (64, line 1125); it has no ceiling on
temporaries per output count.

## 2. What refused 15 outputs: the temps ceiling, not the word

`vs_load_balancing` also refuses a shader whose `temps` exceed a ceiling
per band (`AbiError::LoadBalancingTempsUnmeasured`). That ceiling is this
tree's, not Mesa's: cts-runner's arms on the board wedged the GPU at temps
40 and 44 in band 0|1 (both compilers) and at 27..29 in band 2|3, and drew
at 26 there. So it stands, and `abi.rs`'s own tests pin it.

The bands 8 and 10..16 had no blob, and took a flat 16. On the GC7000UL a
vertex output is a temporary, so a shader with `n` outputs needs at least
`n + 1` registers (the position) before any working register. At the tip
before this change, 15 vec4 outputs compiled to temps 17 and were refused
(`Abi(LoadBalancingTempsUnmeasured { num_out: 15, temps: 17, temps_max: 16 })`),
reproduced by `tests/es3_vs_outputs_gc.rs`; 14 outputs fitted. The ceiling
refused the shape, whatever its register pressure.

## 3. The change

(Band 12|13 was measured later and changed; see section 5.) Bands 10..16
took band 9's ceiling, 18: the nearest band a blob measured,
enough for 16 outputs, the position and one working register, and under
the lowest temps ever seen to wedge the board (27, band 2|3). Band 8 keeps
16 (it is not in this item's evidence). Like bands 4..9, the bound is
unprobed in these bands: the hang mechanism is not known (it is not the
six-bit `NUM_TEMPS` field, and the wedging counts fall as the output count
rises, 40 in band 0|1, 27 in band 2|3), so the `transform_feedback` cases on
the X2 are the probe (they pass). A wedge there lowers the ceiling
of the band that wedged; it does not reopen the refusal of the shape.

With it, 16 vec4 outputs compile, and the link's Appendix A check
(`GL_MAX_VARYING_VECTORS` 15) is what refuses them, as GL ES says; the four
grid-filling link tests of `src/shaderc/online/backend_tests.rs` now run on
the GC7000 too.

## 4. Tests

- `tests/es3_vs_outputs_gc.rs` (gate row in its header): 10..15 vec4
  outputs and the dEQP mat4[3] shape with 14 and 15 outputs compile and
  link through `SHC_ONLINE`, each record carrying Mesa's word; 16 compile
  and fail the link by the varying budget; the words of section 1.
- `src/shaderc/online/backend_tests.rs`
  `a_vertex_shader_with_sixteen_outputs_compiles_on_the_gc7000_code_generator`
  replaces the pin of the refusal.

Not covered on the host: the `gc-vs-outputs-14` draws that compiled before
this change (14 outputs, 10 or more for triangles) and were wrong on the
board. Their cause was in the draw, not in this ceiling (fixed by
`2eea2c2d7`, `docs/notes/imx8mp-draw-state.md` "Vertex streams").

## 5. Band 12|13 measured on the board: 27

Issue #29830: a map's line program (13 outputs, temps 23) was refused by
the ceiling of 18. The band was then measured on the Armadillo-X2 with
ladder arms, the record slice
`tools/cts/log/2026-12-19-x2-gltest-02de0834-vslb/`.

- The arm is `tests/ladder_rederive.rs` `gen(k, 13, false)`, the generator
  of the band 2|3 rungs, with 13 vec4 varyings (num_out 13): its temps are
  k + 1. A second shape writes the 13 varyings first and holds them to the
  end (temps k + 15).
- Every arm drew, and each fragment shader saw all 13 varyings right, with
  both shapes and up to temps 27. None wedged. The slice lists the arms and
  their repeats.
- Arms above 27 were not run. WDOG1 expiring on a hung image has never been
  seen on the X2, and the board has no remote power control.

So band 12|13 takes 27, the highest count seen to draw. It is not a
known limit. Two things follow:

- The count that hangs is not the same in every band. The same generator
  wedged band 2|3 at 27 and band 12|13 draws at 27. So a ceiling measured
  in one band does not carry to another.
- For the same reason, 10|11 and 14..16 keep 18: they were not probed.

The tests: `abi.rs`
`band_twelve_thirteen_admits_every_rung_that_drew_and_nothing_above`, and
`tests/es3_vs_outputs_gc.rs`
`thirteen_outputs_at_the_pressure_the_board_drew_compile_and_link` (the arm
sources at temps 23 and 27 compile and link).

## 6. Bands 4|5, 6|7, 8 and 9 measured on the board: 26

Issue #30197: a map's symbol program (8 outputs, temps 20) was refused. Band
8 had no ceiling of its own and took the default 16; 4|5 and 6|7 stood at 16
and 9 at 18, the highest temps a shipped blob carried, never probed. The four
bands were then measured on the Armadillo-X2 with the ladder of section 5,
the record slice `tools/cts/log/2026-12-20-x2-gltest-87d6ab1d-vslb8/`.

- The arm is `tests/ladder_rederive.rs` `gen(k, N, false)` with N vec4
  varyings: N = 8 for band 8, 7 for 6|7, 5 for 4|5 and 9 for band 9. Its
  temps are k + 1 in every one of these bands.
- Every arm drew, and each fragment shader saw all N varyings right, up to
  temps 26 in each band. None wedged. The slice lists the arms and their
  repeats.
- Arms above 26 were not run: 27 is the lowest count ever seen to wedge
  (band 2|3), WDOG1 expiring on a hung image has never been seen on the X2,
  and the board has no remote power control.

So bands 4..9 take 26, the highest count seen to draw. It is not a known
limit. Band 2|3 keeps 26 (27 wedged there), 12|13 keeps 27, and 0|1 (21),
10|11 and 14..16 (18) keep theirs: they were not probed by these arms.

The tests: `abi.rs`
`bands_four_to_nine_admit_every_rung_that_drew_and_nothing_above`, and
`tests/es3_vs_outputs_gc.rs`
`four_to_nine_outputs_at_the_pressure_the_board_drew_compile_and_link` (the
arm sources at temps 26 for 5, 7, 8 and 9 outputs, and the 8-output arm at
temps 20, compile and link).
