<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: a mediump kept loop carrying a computed fp16 lane (LOOP_FP16, plan #367)

glmark2's `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=true`
(scene 32) has fragment shader `3678`:

```glsl
precision mediump float;
uniform int FragmentLoops;
highp vec2 FragCoord = gl_FragCoord.xy;
float d = fract(FragCoord.x * FragCoord.y * 0.0001);
for (int i = 0; i < FragmentLoops; i++)
    d = fract(3.0 * d);
gl_FragColor = vec4(d, d, d, 1.0);
```

The bound is a uniform, so Mesa keeps the loop. `d` is a mediump float,
so it crosses the back edge as one 16-bit lane. Until plan #367
lower-train-4 the Mali compiler refused it in `walk_kept_loop` with
`MaliError::LoopMediump`: a lone fp16 phi could take only a constant
(deqp_loops_fs_float_uni's `ndx = 0.05`, its fp16 bits in the pre-header's
`IADD_IMM`).

## What Mesa does

References (Mesa 26.2.1, drm-shim, G610), all with the same loop words:
`tools/mali/testdata/gm2_mploop_1` (lower-mploop's reduction),
`gm2_cf_loop_uni_fs` (ref-control-flow's) and `gm2_intloop_uniform_fs`
(ref-int-loops', one more step after the loop).

- The highp head (`U16_TO_F32` of the position, the `FMA.f32` products,
  `FROUND`/`FADD` of the fract) ends in the narrowing `FADD.f32 r0.h0,
  r0^, 0x0.neg`, the `f2f16` lower_precision puts on the store to `d`.
- That register is the phi: no copy before the loop. The header is
  `ICMP_OR.s32.ge.m1 r2, r1, u3.w0, 0x0` and `BRANCHZ.reconverge`, the
  body `FMA.v2f16 r0, u4.w0, r0^.h00, 0x0.neg`, `FROUND.v2f16.rtn`,
  `FADD.v2f16 r0, r0^.h00, r2^.neg.h00`, the counter's `IADD_IMM #0x1`
  and the back edge.
- After the exit, the colour is `IADD.v2u16 r1, r0.h00, 0x0` (d, d) and
  `MKVEC.v2i16 r2, r0^.h0, u4.w1.h0` (d, 1.0).

## The lowering

`walk_kept_loop` (`src/shaderc/online/mali/nir_fs.rs`) makes a lone 16-bit
phi of a value before the loop that is a computed 16-bit lane (its node's
`bits` is 16), as it did for a constant. A 32-bit source of a 16-bit phi
still has no reference and is refused. Nested or sequenced mediump kept
loops and loops reading a local array by the counter are still refused
first (`intloop_loop_nested` stays `LoopMediump`).

`gm2_intloop_uniform_fs` showed a second defect that the new shapes reach:
the mediump walk's CSE (`Fs::node`, `Fs::node16`, `Fs::int32`) took an
equal node of any block. The step after the loop, `fract(3.0 * d)` of the
exit's `d`, is the same expression as the body's, and the body does not
dominate the exit, so the program read the body's register after the loop.
`Fs::cse_node` now takes an equal node only from the current block or a
block that dominates it, as `Nir::alu` and `nir_opt_cse` do. The sweep of
every reference in `tools/mali/testdata` moved nothing else.

## Pinned

`tests/mali_loop_fp16.rs`: the three references, each with the kept-loop
cap's nine edits (the pass counter, a DELIBERATE deviation from Mesa,
docs/notes/mali-loop-board-failures.md): the pre-header's `.reconverge`
moved to the counter's start, the counter's three words, the head test's
third source, the registers the counter moves and the back edge's offset.
Every other word, the facts and the FAU words are Mesa's. A nested
mediump kept loop stays refused.

glmark2 scene 32 compiles clean (`tests/fixtures/mali_glmark2_verdicts.txt`).
A mediump kept fragment loop has not run on the board yet; the counter's
cap is what bounds a large `FragmentLoops`.
