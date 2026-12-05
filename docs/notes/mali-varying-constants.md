<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Varyings computed from no attribute, and gl_FragColor lane shapes (Mali)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `22c527cb`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Study of nine cases of the 2026-10-23 sweep
(`board-ref record 2026-10-23-s6-discard/ours/03-panthor-gltest--sweep-1.log`)
that the online Mali compiler refuses:

| refusal | cases |
|---|---|
| `Valhall: a varying lane computed from no attribute (...) is not lowered yet` | 63 matattr, 78 matvary, 101 cubebias, 117 uniidxf, 181 fusemad, 191 varyfma, 199 es3trunc |
| `Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet` | 75 immneg, 185 kindcost |

The study recorded Mesa 26.2.1's behaviour and an order to implement it
in; plan #154 varyconst lowered it (section "What is lowered" at the end).
The words quoted are the shim's (`BIFROST_MESA_DEBUG=shaders,shaderdb`: NIR,
then the final disassembly).

## How the references were made

```
# MESA_PAN_TREE=$CONNECTED_DEPS_DIR/mesa-pan/mesa-26.2.1; the drm-shim install is
# $CONNECTED_DEPS_DIR/mesa-shim (tools/mali/README-pan_shc.md; build-shim.sh there)
tools/mali/drm_shim_ref.sh run $CONNECTED_DEPS_DIR/mesa-shim \
    tools/mali/testdata/varyconst_<n>.vert tools/mali/testdata/varyconst_<n>.frag \
    <out>/varyconst_<n> --uniform-values
python3 tools/mali/pan_ref_diff.py extract <out>/varyconst_<n>.trace --draw \
    > tools/mali/testdata/varyconst_<n>.expect.json
```

`<n>` is one of `63_matattr 75_immneg 78_matvary 101_cubebias 117_uniidxf
181_fusemad 185_kindcost_fmul 185_kindcost_maxneg 191_varyfma 199_es3trunc`.
Each `.vert`/`.frag` is a copy of the case's shaders (below). The
`.expect.json` holds the regions the shim draws: `vs.position`,
`vs.varying`, `fs.fragment` (a stage Mesa leaves with no varying has no
`vs.varying`; 75 and 185 draw none). The descriptors below were read from the
same `.trace` (the `Fragment resources resource table`, entry 1).

Host caveat: on this host `stdbuf -o0` in `drm_shim_ref.sh run` drops the
`LD_PRELOAD` of the shim (`eglInitialize failed`); the references were made
with a pass-through `stdbuf` first on `PATH`. The script is unchanged.
`gl_ref.py` parses ES 1.00 only: for 199 (`#version 300 es`, `in vec4 a_pos`) it
binds no attribute ("attributes (none)"), which does not change the programs.
For 117, `uniidx_d.frag` has an `int` uniform `--uniform-values` cannot set, so
the reference pairs `uniidx_f.vert` with `tools/shaders/es100/matattr.frag` (same `v_color`
varying); the vertex words are what the case needs.

The shaders per case (gl_test.c in `driver/tools/pvrlab`, sources in
`tools/shaders`):

| case | vertex | fragment |
|---|---|---|
| 63 | `tools/shaders/es100/matattr2.vert` (the first the case compiles; `matattr3/4.vert` are refused earlier by `Valhall: three or more additions ... do_rebalance_tree`) | `tools/shaders/es100/matattr.frag` |
| 75 | `tools/shaders/es100/immneg.vert` (ok) | `tools/shaders/es100/immneg.frag` |
| 78 | `tools/shaders/es100/matvary.vert` | `tools/shaders/es100/matvary.frag` |
| 101 | `tools/shaders/es100/cubebias.vert` | `tools/shaders/es100/cubebias.frag` |
| 117 | `tools/shaders/es100/uniidx_f.vert` | `tools/shaders/es100/uniidx_d.frag` (reference: `matattr.frag`) |
| 181 | `tools/shaders/gltest/fma_vs_fused.vert` | `tools/shaders/gltest/fma_fs_varying.frag` |
| 185 | `tools/shaders/gltest/position_only2.vert` | `gltest/kc_{fadd,fmul,maxmul,maxneg}_fs.frag` (reference: fmul, maxneg; `kc_mulneg` and `dep1` are other refusals) |
| 191 | `tools/shaders/gltest/varyfma_vs.vert` | `tools/shaders/gltest/varyfma_fs.frag` |
| 199 | `tools/shaders/gltest/es3trunc_vs.vert` | `tools/shaders/gltest/es3trunc_fs.frag` first (an arithmetic refusal), then `es3trunc_vsc.vert` + `es3trunc_vary_fs.frag`; reference: `es3trunc_vs.vert` + `es3trunc_vary_fs.frag` |

## What Mesa's link does (the part the seven cases share)

The vertex shader runs as two programs on Valhall IDVS, a *position* shader
(`gl_Position`, 4 `STORE ... istream`) and a *varying* shader (the other
outputs, `STORE ... estream`). What the varying shader stores is decided by the
link with the fragment shader (`nir_opt_varyings`), before either is compiled:

1. **A constant lane is not a varying.** The consumer's read is replaced by
   the constant and the producer's store is deleted; the remaining lanes
   are compacted into a smaller varying.
2. **A lane the fragment shader does not read is not stored.**
3. **A lane computed from uniforms alone** (no attribute behind it) *stays* a
   varying, but is promoted to `INTERP_MODE_FLAT`; the vertex shader's store
   is `ffma(x, 0.0, x)` (`exact, preserve:inf,nan`) of the value. That is
   what the refusal says Mesa "moves or rewrites": here it rewrites, it does
   not move.
4. A lane computed from an attribute (63's `a_xf[0][0]`, 101's `-a_pos.y`)
   stays smooth, stored as is (`mov`, or `FADD.f32 x.neg, -0.0` for a
   negation).

### Cases 63, 78, 101: a constant lane is dropped

63 `v_color = vec4(a_xf[0][0], a_xf[1][0], 0.5, 1.0)`:

```
decl_var shader_out ... mediump vec2 v_color (VARYING_SLOT_VAR0.xy, 1, 0)   // was vec4
decl_var shader_in INTERP_MODE_SMOOTH none mediump vec2 VARYING_SLOT_VAR0   // fragment
varying shader: 2 stores, lane 0 = a_xf[0].x (GENERIC1) at offset 0, lane 1 = a_xf[1].x (GENERIC2) at 4;
                the loads are issued in the opposite order (`attribute_index:2` first)
fragment NIR:  %9 = vec4 %3.x, %3.y, %8 (0x3800 = 0.5), %5 (0x3c00 = 1.0)
```

The fragment words: `LD_VAR_BUF_IMM.f32.slot0.v2.src_f32.center.store.wait0 @r0:r1, r61^, index:0x0`,
`V2F32_TO_V2F16 r0, r0^, r1^`, `ATEST`, `MOV.i32 r1, u2.w0`, `BLEND.slot1.v4.f16.end`.
The blue/alpha word is the FAU word `u2` (`0x3C003800` in the trace's
fragment FAU: 0.5 and 1.0 as f16), not a varying. Position shader: 24 instructions; varying shader: 8.

Descriptors (fragment resource table, entry 1): one Attribute, `Vertex packet`,
`RG32F RGB1`, `Table 61`, `Offset 1024`, attribute stride 8, packet stride 24
(`Stride 0x180008`); entry 0 is a Null descriptor and a Buffer of 0x10 bytes.
`Varying allocation: 8`.

78 `v_m = mat2(a_color.xyzw); v_after = vec4(0.5)`, the fragment reads
`v_m[0].x, v_m[1].y, v_after.z`:

```
decl_var shader_out ... mediump vec4 packed:v_m[0],v_m[1] (VARYING_SLOT_VAR0.xyzw, 1, 0)
outputs_written: 0,32                        // v_after is gone
fragment NIR:  %10 = vec4 %3, %4, %9 (0x3800 = 0.5), %6 (0x3c00)   // %3 = f2f16 %2.x, %4 = f2f16 %2.w
```

The mat2 is one `vec4` slot (the columns `packed`), `v_after`'s `0.5` is a
constant of the fragment shader, not slot 1. The varying shader stores all four
lanes of `a_color` (`LD_ATTR_IMM.v4`, four `STORE`s, `Varying allocation: 16`),
the fragment loads `v4` and uses lanes 0 and 3:
`FADD.f32.discard r0.h0, r0^, 0x0.neg` / `FADD.f32 r1.h0, r3^, 0x0.neg` (the
f32 -> f16 conversion is an add of `-0.0` writing the low half),
`MKVEC.v2i16 r0, r0^.h0, r1^.h0`, `MOV.i32 r1, u2.w0` (the `0.5, 1.0` word),
`BLEND`. Descriptor: `RGBA32F RGBA`, attribute stride 16, packet stride 32.

101 `v_dir = vec3(1.0, -a_pos.y, -a_pos.x)`: the varying is `vec2`
(`-a_pos.y, -a_pos.x`); the fragment's `1.0` is the first source of
`CUBEFACE1 r2, 0x3F800000, r0, r1`. Varying shader: `LD_ATTR_IMM.v4`,
`FADD.f32 r1, r1^.neg, 0x0.neg`, `FADD.f32 r0, r0^.neg, 0x0.neg`, two stores
(9 instructions). Descriptor `RG32F RGB1`, stride 8/24. The fragment is a cube
look-up with a bias (`TEX_SINGLE ... cube.computed_bias`): its refusal
(`a texture look-up other than texture2D`, tools/mali/corpus-verdicts.txt) is
the next one for case 101, and belongs to the cube items.

### Cases 117, 181, 191, 199: a uniform-only lane is a flat varying

117 `v_color = u_k` (mediump vec4). Varying shader (18 instructions, 8
uniforms: the FAU holds the viewport, the four attribute-less `u_k` words and
the `STORE` offsets):

```
%2 = ffma %1.x, 0.0, %1.x // exact, preserve:inf,nan      (and .y .z .w)
FMA.f32 r2, u5.w1, 0x0, u5.w1      STORE.i32.estream.slot1 @r2, [r0:r1], offset:0
```

Four lanes, four `FMA`s, four `STORE`s at offsets 0, 4, 8, 12 (`MOV.i32 r2,
u4.w0; MOV.i32 r3, 0x0; SHADDX.s64`). Fragment: `decl_var shader_in
INTERP_MODE_FLAT`, `@load_var_buf_flat_pan`, words
`LD_VAR_BUF_IMM.f32.slot0.v4.src_flat32.center.store.wait0 @r0:r1:r2:r3, 0x0, index:0x0`
(the address operand is `0x0`, not `r61`), two `V2F32_TO_V2F16`, `ATEST`
with `r1.h1`, `BLEND`. Descriptor: `RGBA32UI RGBA` (flat is an integer
format), stride 16/32, `Table 61`, `Offset 1024`.

181 `v = vec4(u_x - 2.0*u_q, u_x - u_a*u_b, 2.0*u_q + u_b, 1.0)`: the three
computed lanes are folded in the **vertex** shader (`ffma(-2.0, u_q, u_x)`,
`ffma(-u_a, u_b, u_x)`, `ffma(2.0, u_q, u_b)`), each then wrapped in
`ffma(x, 0.0, x)`; the `1.0` is a fragment constant (item 1), so the varying
is `mediump vec3`, flat. Words (varying shader, 18 instrs):
`MOV.i32 r0, u5.w1; FMA.f32 r1, 0x40000000.neg, u6.w0, r0; MOV.i32 r2, u6.w1;
FMA.f32 r0, u7.w0.neg, r2, r0^; FMA.f32 r2, 0x40000000, u6.w0, r2^;
FMA.f32 r1, r1^, 0x0, r1^; FMA.f32 r0, r0^, 0x0, r0^; FMA.f32 r2, r2^, 0x0, r2^`
then three stores. Fragment: `LD_VAR_BUF_IMM.f32.slot0.v3.src_flat32...`,
`V2F32_TO_V2F16 r0, r0^, r1^`, `FADD.f32 r1.h0, r2^, 0x0.neg`,
`MKVEC.v2i16 r1, r1^.h0, u2.w0.h0` (the `1.0`), `BLEND`. Descriptor
`RGB32UI RGB1`, stride 12/28, `Varying allocation: 12`.

191 `v = vec4(u_x, u_q, u_a, u_b)`, the fragment (`varyfma_fs.frag`) reads
`v.x, v.y`: the varying is `highp vec2` flat (lanes z, w are gone), two
`FMA`+`STORE`s (8 instructions), descriptor `RG32UI RGB1`, stride 8/24. The
fragment's arithmetic runs on the loaded words: `LD_VAR_BUF_IMM...v2.src_flat32`,
`FMA.f32.discard r2, r1, 0x38000000.h1, 0x34000000.h1`,
`FMA.f32 r1, r0.neg, r1^, 0x3F800000`, `FMA.f32 r0, r0^, 0x40000000,
0x3F800000.neg`, three `FADD.f32 rN.h0, rN^, 0x0.neg`, `MKVEC.v2i16` x2,
`BLEND` (13 instructions). (`0x38000000.h1` is the FAU constant 0.5 as a half
in the high half of a word: `.h1` selects the half.)

199 (ES 3.00, highp `out vec4 v`, `v = vec4(u_x, u_q, u_a, u_b)`): like 117 at
fp32. Fragment: `blend_pan ... src_type=float32`, `LD_VAR_BUF_IMM...v4.src_flat32`,
`ATEST ... r3`, `BLEND.slot1.v4.f32.end @r0:r1:r2:r3` (5 instructions, no
conversion). Descriptor `RGBA32UI RGBA`, stride 16/32, `Varying allocation: 16`.

Rule (what the compiler must do when a stored lane has no attribute behind it):

* `Val::Const` lane: delete it from the stored set, and compact the
  varying (items 63, 78, 101, 181); the fragment reads the constant (a
  `vec4` of lanes with `Val::Const` in `colour`, already supported).
* A lane with no attribute (uniform-only, 117/181/191/199): flat, the store
  is `ffma(x, 0.0, x)`, i.e. one `FMA.f32 rN, <x>, 0x0, <x>` per lane, with
  the lane's own arithmetic folded first (181).

The stores keep the varying's lane order (63: lane 0 then lane 1) even when
the attribute loads are issued in another order.

### Next refusals for these cases

Established from the corpus verdicts (`tools/mali/corpus-verdicts.txt`) of the
other stage of each pair, not by compiling the changed vertex programs (they
do not compile yet):

| case | after the varying is lowered |
|---|---|
| 63 | `matattr2.vert` has two `fadd`s on one `off`, `matattr3/4.vert` the `do_rebalance_tree` refusal; the fragment `matattr.frag` is ok |
| 78 | fragment `matvary.frag` ok |
| 101 | the fragment: `a texture look-up other than texture2D(sampler2D, coordinate) (a bias, ...)` (`cubebias.frag`) |
| 117 | `uniidx_d.frag`: ok (corpus `uniidx_d.frag: ok`) |
| 181 | `fma_fs_varying.frag` ok; the case also compiles `fma_fs_fused.frag` (ok) and the controls: `fma_vs_ctrl.vert` refused as `arithmetic other than +, -, *`, which stops the case after the fused half |
| 191 | `varyfma_fs.frag` ok |
| 199 | the case compiles `es3trunc_fs.frag` first (`arithmetic other than +, -, *`) and `es3trunc_vsc.vert` (same) |

## gl_FragColor lane shapes (cases 75, 185)

`MaliError::ColourForm` is raised at 12 sites of `src/shaderc/online/mali/nir_fs.rs`
(`op` `:496`, `neg` `:534`, `abs` `:545`, `op32` `:709`, `:1579`, `layout` `:1887`,
`vectorise` `:2199` and `:2235`, `:2320`, `word_of` `:2557` and `:2565`, `:2871`).
The two cases hit these (read from the code against the references; the
refusal was not re-run under a debugger):

* **185** `gl_FragColor = vec4(x, x, x, 1.0)` of a 50-step chain on uniforms
  (`u_a..u_d`, mediump out of highp arithmetic): `word_of` `nir_fs.rs:2557`,
  `_ if a == b => return Err(MaliError::ColourForm)` ("one conversion of a lane
  twice: not drawn by a reference"). Mesa draws it (`varyconst_185_kindcost_*`):

  ```
  %50 = f2f16 %49                 // one conversion
  %55 = vec4 %50, %50, %50, %52 (0x3c00)
  FADD.f32.wait0126 r0.h0, r0^, 0x0.neg        // the conversion: x -> half, low half of r0
  ATEST.wait0 @r60, r60^, 0x3F800000, atest_datum.w0
  IADD.v2u16 r1, r0.h00, 0x0                   // the pair (x, x): .h00 duplicates the half
  MKVEC.v2i16 r2, r0^.h0, u3.w1.h0             // the pair (x, 1.0): u3.w1 is the 1.0 half
  MOV.i32 r0, r1^                              // the BLEND source registers contiguous
  MOV.i32.wait r1, r2^
  BLEND.slot0.v4.f16.end @r0:r1, blend_descriptor_0.w0, r60, target:0x0
  ```

  The same tail for `kc_maxneg` (`MKVEC.v2i16 r2, r0^.h0, u3.w0.h0`, the 1.0
  half at `u3.w0`: the FAU slot of the constant moves with the uniform count).
  The chain itself is `FMA.f32 r0, rA, rB, 0x0.neg` per `fmul` (`kc_fmul`) and
  `FMAX.f32 r0, r0^.neg, u2.w1` per `fneg`+`fmax` (`kc_maxneg`), which the
  compiler lowers already (the `kc_mulneg` form is a separate refusal).
  58 / 57 instructions; two `MOV`s join the pairs.

  The shape: a lane used twice in a word is `IADD.v2u16 rN, <lane>.h00, 0x0`,
  the word (lane, constant 1.0) is `MKVEC.v2i16 rN, <lane>.h0, <FAU 1.0>.h0`.

* **75** `vec4(u_k.x - 0.5, u_k.y - 1.0, 1.0 - u_k.z, 1.0)` (mediump): Mesa
  vectorises the first pair into one `v2f16` add of the uniform's own pair and
  a constant pair, and the second pair as a scalar add plus the constant:

  ```
  16x2 %3 = fadd %1.xy, %2 (-0.500000, -1.000000)
  16   %4 = fneg %1.z ;  %6 = fadd %5 (1.0), %4
  FADD_IMM.v2f16.discard r0, u2.w0, #0xBC00B800        // x, y in one word
  FADD.v2f16.wait0126 r1, 0x3C000000.h11, u2.w1.neg.h00 // z (the h11 of a constant word is 1.0)
  ATEST.wait0 @r60, r60^, 0x3F800000, atest_datum.w0
  MKVEC.v2i16.wait r1, r1^.h0, u3.w0.h0                // (z, 1.0)
  BLEND.slot0.v4.f16.end @r0:r1, blend_descriptor_0.w0, r60, target:0x0
  ```

  The second pair `(fadd(1.0, -u.z), Const(1.0))` has an `alu_of` lane and a
  constant, which `vectorise` (`nir_fs.rs:2135`) does not take: its last arm
  returns `ColourForm` at `:2235` (the arm before it, `(None, None, Const,
  _)`, needs a constant first). The first pair needs `FADD_IMM.v2f16` (an
  immediate pair of constants as the second source; `#0xBC00B800` is
  (-1.0, -0.5): y in the high half). Mesa's own rule for the second pair is
  the scalar `FADD.v2f16` (both halves computed, the high half of `u2.w1.neg.h00`
  duplicated) then `MKVEC.v2i16` of the low half with the 1.0 word.

  Descriptors: neither case has a varying; the fragment resource table's
  entry 1 is empty (`Address: 0x0, Size: 0x0`). The uniform words are in the
  FAU of the fragment (`u2`, `u3` here).

## Shared lowerings and an order

1. **Constant lanes dropped from the stored set** (63, 78, 101, 181). The
   varying's component count, the descriptor (`RG32F RGB1`, `RGBA32F RGBA`,
   `RGB32F`) and the packet stride (16 + the attribute stride) follow the
   remaining lanes; the fragment keeps reading the constant. Smallest
   change: `nir.rs:1582`, `Val::Const(_) => skip the store` plus the
   varying's `comps` in `link.rs`. Unlocks 78 and 63 (and 101 up to its
   texture refusal).
2. **A lane the fragment never reads is not stored** (191: z, w; 63: none;
   same mask as item 1, from the fragment's `inputs_read`-per-lane). Needed
   before 191 compiles.
3. **A uniform-only lane is a flat varying** (117, 181, 191, 199):
   `FMA.f32 r, x, 0x0, x` per lane and `INTERP_MODE_FLAT` in the fragment
   (`LD_VAR_BUF_IMM...flat32`, address operand `0x0`, descriptor format `*UI`
   instead of `*F`). Replaces `nir.rs:1588-1590`. The vertex lane's own
   arithmetic (181's folded `ffma`s) goes through the existing vertex
   lowering. fp32 fragment (199) needs no conversion.
4. **The `(x, x)` word and the `(x, 1.0)` word of the mediump colour**
   (185): `IADD.v2u16 rN, r.h00, 0x0` and `MKVEC.v2i16 rN, r.h0, <FAU 1.0>.h0`,
   followed by the two `MOV`s that make the source registers contiguous.
   Replaces `nir_fs.rs:2557`.
5. **`FADD_IMM.v2f16` for a pair with a constant pair, and the scalar
   `FADD.v2f16` pair plus `MKVEC` for the other** (75): `nir_fs.rs:2235`.

Order: 1 and 2 (one mask), then 3, then 4, then 5. 1+2 clear 63 and 78
(host-only references: the `varyconst_63_matattr`, `_78_matvary` words), 3
clears 117, 181 (to the control half), 191 and 199 (to their fragment arithmetic),
4 clears 185, 5 clears 75. 101 waits on the cube look-up with a bias.
The byte-equal check for each is `pan_ref_diff.py diff` against the
`varyconst_*.expect.json` it names (`vs.varying`, `fs.fragment`).

## What is lowered (plan #154 varyconst, 2026-10-28)

Every program of the population is byte-equal to its reference in every
region and fact (`vs.position`, `vs.varying`, `fs.fragment`, FAU words,
registers, preload), compiled through the link step (`tests.rs`
`VARYCONST_POPULATION`, `check_linked`): 63, 75, 78, 117, 150 arms A and
B, 181, 185 (`kc_fmul`, `kc_maxneg`), 191, 199. 101 is not: its fragment
shader's cube look-up with a bias is item cubebias101's.

1. **Constant lanes** were already dropped by the link step
   (`mod.rs` `vs_constants`, `compile_fs_for_vs`; 63 was equal). A vertex
   shader compiled alone now drops them too (`nir.rs` `build`: it is built
   for its own lanes less the constant ones, what codegen.rs
   `compile_vs_without_consts` built after a refusal), so its own verdict
   is `ok`.
2. **Lanes of uniforms alone are flat.** `vs_constants` marks each lane
   whose value reads only uniforms and constants (`Nir::uniform_only`: no
   attribute, look-up, run-time index or phi) in the same
   `link::VaryingConsts` (`push_flat`, the component tagged `0x80`, so the
   backend's record key holds it with no change there). The fragment shader
   compiled with them loads `.src_flat32` at the address operand `0x0`
   (`Idx::Lut(0)`: no `r61`, no barycentric preload). The ISA's virtual
   rule reads a flat load's update as `none` (encoded 1) where va_pack.c
   packs `store` (0), so the word is encoded as `.src_f32` and its format
   field cleared (pack.rs). The vertex side's `ffma(x, 0.0, x)` was there
   already (the look-up lanes of cube_vs); the lane's own arithmetic goes
   through the vertex lowering unchanged (181 and 150 equal). A flat lane
   stored or read beside an interpolated one is refused
   (`VaryingNotFromAttribute`): the link packs flat lanes in slots of their
   own, a layout no reference draws.
3. **A matrix varying is kept per column.** Each column of a mediump
   matrix varying that the colour reads a lane of is kept whole (its
   `f2fmp`, `nir_fs.rs` `kept_whole`; the matrix sorts by its own
   components, a mat2 as a vec4, select.rs `generic_layout`), so 78's
   vertex shader stores four words (both columns read) and the fragment
   shader loads `.v4`; a mat2 of which one column is read loads `.v2`
   (fsload_mat2), and a highp one the lane read (fsload_hp_mat2). The word
   of two lanes of that load that are no aligned pair is `Leaf::Lanes`:
   each lane converted alone (`FADD.f32 rN.h0, rM^, 0x0.neg`) then
   `MKVEC.v2i16 x.h0, y.h0`. Only for a load that holds lanes no one reads
   (`vec4(v.x, v.z, ..)`, cmp_xz.expect.json): `v.xzyw` of a load whose
   every lane is read stays `ColourForm`. 78's fragment shader alone (no
   link) also reads `v_after.z`, which splits the matrix over two slots; the word then takes
   its two lanes from two such loads. That is only the shader object's
   record, which glCompileShader needs (the link reads both records,
   backend.rs `link_by_sources`) and the link replaces with the one compiled
   with the vertex shader's constant lane; no reference draws it.
4. **`(x, x)`** of a highp shader is `Word::Lanes(x, x)`, one conversion,
   then `MKVEC.v2i16 x.h0, x.h0`, which `opt.rs` `lower_mkvec_swz` makes
   `IADD.v2u16 x.h00, 0x0` (`build_swz_v2i16_to` on Valhall; a new op,
   `Op::IaddV2u16`). The two `MOV`s before BLEND are the register
   allocator's.
5. **75**: the first word was already lowered once `Uniform` at `AddA` is
   admitted (`FADD_IMM.v2f16`). The second, `(1.0 - u_k.z, 1.0)`, is a lane
   alone beside a constant (`lane_word`, `Leaf::Lane`), whose tree may now
   hold one uniform component under sums and an fneg (`lone_tree`): one
   16-bit `FADD.v2f16 0x3C000000.h11, u2.w1.neg.h00` (a new emit row, the
   fneg of one lane, folded into its reader), then `MKVEC`.

Found on the way (150 arm A): the vertex stage pushes a uniform array
element's lanes alone, where a vec4 that is no array is pushed from its x
up to its highest lane read (sel_u_yz). 150 A reads `u_p[58].y` only and
Mesa's FAU is 32 words, without `u_p[58].x` (the shim's NIR, rerun:
`32 %2 = @load_ubo (0x0, 0x3a4)`, one component at the y's own offset;
gl_ref.py prints `u_p[64] at -1`, so the array's words stay 0); `select.rs` `vs_variant` now
names each lane of an array element as a load of its own
(`UboLayout::in_array`). The fragment stage already pushed lanes alone.

The corpus (`tools/mali/corpus-verdicts.txt`) moved 168 ok -> 187 ok, none
backwards (`corpus_forward.py origin/main`); `discard_dynloop.vert` and
`va_vec2.vert` now stop at `VaryingDuplicate`, `textured.vert` at the fp16
vertex uniform (case 19's).

Left for the frame (`src/mali`, not changed here): the reference's
fragment attribute descriptor for a flat varying is an integer format
(`RGBA32UI`, `RG32UI`, `RGB32UI` where the interpolated one is `*32F`);
the record does not say which varyings are flat (`VaryingSlot` has no
interpolation field). Whether `LD_VAR_BUF_IMM` reads the descriptor's
format at all is for the board to show.

## Equal lanes and sampler-struct lanes (plan #185, ref-varymerge)

Family F5 of `mali-remaining-families.md` had two varying shapes with no
reference. Both are made now (Mesa 26.2.1 drm-shim, `drm_shim_ref.sh run`,
`pan_ref_diff.py extract --draw`; the shim is built with `-Dlibdir=lib64`):

| reference | sources | corpus verdict |
|---|---|---|
| `varymerge_equal.{vert,frag,expect.json,stderr,stdout,trace}` | `tools/shaders/es100/va_vec2.vert` + `tools/shaders/es100/va.frag` | two varying lanes of equal value |
| `varymerge_structsampler.{...}` | `tools/shaders/es100/vtex_struct_sampler.vert` + `tools/shaders/es100/va.frag` | a varying lane computed from no attribute |

`discard_dynloop.vert` is shape (a) too (same `v_color = vec4(scale * color, 1.0)`
with `color` the constant `vec3(1.0)`); `vtex_struct_sampler_array.vert` is
shape (b); neither has its own reference, the lowering has to cover them.

### (a) Equal lanes: one flat float, the fragment stage broadcasts

`v_color = vec4(u_colorScale * vec3(1.0), 1.0)`: lanes x, y, z are the same
value `u_colorScale`, w is the constant 1.0 (dropped as in cases 63/78/101).
Mesa's link shrinks the varying to ONE component:
`shader_out mediump float v_color (VARYING_SLOT_VAR0.x)` in the vertex stage,
`shader_in INTERP_MODE_FLAT mediump float VARYING_SLOT_VAR0.x` in the fragment
stage (flat because the value has no attribute in it, as for case 117).

- `vs.varying` is 3 words: `FMA.f32 r0, u3.w1, 0x0, u3.w1` (= the uniform, the
  FMA is how NIR's `fmul x, 1.0`/`mov` ended), `LEA_BUF_IMM.slot0 @r2:r3, r59`
  and `STORE.i32.estream.slot1.end @r0, [r2:r3]`: one 4-byte store at the
  vertex's varying offset (a stride of 4 bytes per vertex, not 16).
- `fs.fragment`: `LD_VAR_BUF_IMM.f32.slot0.src_flat32.center.store @r0, 0x0,
  index:0x0` (one lane; `src_flat32`, not `src_f32`), `FADD.f32 r0.h0, r0, 0x0.neg`
  (the f32 -> f16 narrowing of a mediump result, folded into the add),
  `ATEST`, then the colour pair is built from that half: `IADD.v2u16.discard
  r1, r0.h00, 0x0` is (x, x) and `MKVEC.v2i16 r2, r0.h0, u2.w0.h0` is (x, 1.0),
  with `u2.w0 = 0x3c003c00` (1.0 in f16) in the fragment FAU; `MOV r0, r1; MOV
  r1, r2` and `BLEND.v4.f16`. So the merged lanes are duplicated in
  registers after the load; the lanes cost no further varying loads.

What the tip compiler lacks (`VaryingDuplicate`): it gives each lane of the
vec4 its own varying slot. The lowering has to (1) find lanes of the vertex
stage's output with the same source value (the same SSA value, or pure
copies of it), (2) store one lane and leave the others out of the varying
program and the record, (3) in the fragment stage load the one lane (flat when
uniform-only, otherwise smooth) and reuse the loaded register for every
member. The fp16 packing is the existing `gl_FragColor` lane-shape code
(cases 75, 185): the pair `(x, x)` is `IADD.v2u16 .h00`, `(x, c)` is `MKVEC`
with the constant in the FAU.

### (b) A lane from no attribute through a sampler struct: kept as an ordinary lane

`v_color = vec4(texture2D(s.c, a_coords.xy * s.b.xy + s.b.z).rgb, s.a)`: x, y,
z come from a vertex texture fetch, w is `s.a`, a uniform alone. Unlike the
case-117 shape, Mesa did NOT move this lane to a flat varying: the varying is
a full `vec4` (`shader_out mediump vec4 v_color`), the fragment stage reads
`shader_in INTERP_MODE_SMOOTH mediump vec4` and the sampler struct is a plain
sampler uniform (the struct is split before the
link; the sampler descriptor pointer is the pair at `u7.w1`).

- `vs.varying` (22 words): `LD_ATTR_IMM.v2.f32 @r0:r1, ..., index:0x1` loads
  `a_coords.xy`; `MOV r2, u6.w0` (`s.b.z`); `FMA r0, r0, u5.w1, r2` and
  `FMA r1, r1, u7.w0, r2` (the `* s.b.xy + s.b.z` pair); `MOV r2, u7.w1; MOV r3,
  0x0` (the texture/sampler descriptor pointer); `TEX_SINGLE.slot1.reserved.32.rgb.2d.zero
  @r0:r1:r2, @r0:r1, [r2:r3]` (RGB, 2D, LOD zero because the vertex stage has
  no derivative); then four 4-byte stores, one per lane of the varying:
  `STORE.i32.estream` of r0, r1, r2 (the texel) and of `r2 = MOV u6.w1` (`s.a`,
  loaded from the uniform into a register of its own, as the stored value).
  The four stores use the offsets `LEA_BUF_IMM` + `u4.w0`, `u4.w1`, `u5.w0`.
- `vs.position` is the plain `a_position` perspective-divided pass-through
  with the usual clamp (`FRCP`, `FMAX u3.w0`, `FMIN u3.w1`).
- `fs.fragment`: `LD_VAR_BUF_IMM.f32.slot0.v4.src_f32.center.store @r0:r1:r2:r3,
  r61, index:0x0` (a smooth v4), `V2F32_TO_V2F16 r0, r0, r1` and
  `V2F32_TO_V2F16 r1, r2, r3` and the `BLEND`.

So for this shape the "lane from no attribute" is only the fourth lane of an
otherwise ordinary varying program: the tip compiler's refusal comes from
treating a uniform-only lane as the flat shape of cases 117/181/191/199,
which it is not here. Two things differ from that case: the uniform comes
from a sampler struct member (`s.a`, in the uniform buffer next to `s.b`),
and the varying stays smooth because the fragment stage reads all four
lanes as one v4. The word to take over: the stored lane is a `MOV` of the
uniform, no `FMA` is needed.

### Flat values: the link's motion in a mediump shader (case 89)

Plan #309 item bool-mask-ops. Mesa's `nir_opt_varyings` moves any ALU
operation on a flat input (`update_movable_flags`: only an interpolated
value asks `can_move_alu_across_interp`, nir_opt_varyings.c:3888), and an
operation whose sources are flat and interpolated is unmovable
(:3866-3881). motion.rs now has that `Flat` interpolation (an input
declared `flat`), a flat chain moving only through `OPS` members; `U2f` is
appended to `OPS` (number 4: the earlier numbers, which are record key
bytes, stand). The motion runs for a mediump shader too: its fp16 nodes
are unmovable (lower_precision's `f2fmp` of the load stands first), so
only 32-bit chains of integer inputs move, and the colour's store of an
fp32 value is through its narrowing, so the "stores alone" rule is
highp's only. Measured: intbool_89_flatlast, `float(v_idx) / 4.0` computed
by the varying program (`U32_TO_F32`, `FMA.f32 .. 0.25, -0`) and stored
after `v_flat.rgb`, the fragment shader one `LD_VAR_BUF_IMM .src_flat32`.

### One-session lowering proposal, item `varying-merge`

Order: (a) first, it needs only the register-reuse step; (b) after it,
because it needs the vertex texture fetch the `vstex-149a` item already
has, plus the uniform lane in the varying program.

1. `VaryingDuplicate`: group the output lanes by value in the vertex walk,
   keep one `VaryingSlot` lane per group, and give the fragment stage a
   `lane -> loaded register` map (flat when the shared value is uniform-only).
   Target: `varymerge_equal.expect.json` (`vs.varying` 3 words, `fs.fragment`
   10 words, FAU `3c003c00`).
2. Sampler-struct lane: in the vertex walk, let a uniform-only lane of a
   varying whose other lanes are computed be a `MOV` from the uniform and
   stay smooth; the sampler struct member is the existing texture uniform
   path. Target: `varymerge_structsampler.expect.json` (`vs.varying`
   22 words, `fs.fragment` 7 words).
3. Tests in `tests.rs` against both `.expect.json`; `corpus-verdicts.txt`
   moves `va_vec2.vert` and `vtex_struct_sampler.vert` forward, then the
   array variants and `discard_dynloop.vert` (which also needs the loop of
   its fragment shader and may stay refused).

Not covered by the references: `vtex_struct_sampler_array.vert` (a sampler
array in the struct: the descriptor index would be a constant lane of the
uniform buffer), `discard_dynloop.vert`'s own vertex program (same shape as
`va_vec2`, so expected equal), and the frame side: the varying's stride and
which varyings are flat are not in the record (see the last paragraph of the
previous section).

## The table at the fragment shader's locations (issue #4510)

A varying's location is its place in its own stage's declaration order
(`ir` `IoDecl::location`), so the two stages of a program number one
varying differently as soon as they declare their varyings in another
order, or the fragment shader declares fewer of them. Mesa's link pairs the
stages by name.

`vs_constants` builds the table from the vertex shader alone, so its lanes
are at the *vertex* shader's locations (`link::VaryingConsts`). The fragment
shader reads varyings at *its* locations. The link therefore maps the table
before the fragment shader sees it:

- `mod.rs` `fs_constants(vs, fs)` lowers both stages and calls
  `VaryingConsts::at_fragment` with the name pairing. Its result is a
  `link::FsConsts`, the only type `compile_fs_for_vs`, `FsPrecision::consts`
  and the backend's record key (`LinkConsts`) take: a vertex location cannot
  reach a fragment shader by type.
- A lane of a varying the fragment shader does not declare is left out.
  Mesa removes that varying before it propagates constants or merges equal
  lanes (`remove_dead_varyings`, nir_opt_varyings.c:2113, called at :5973;
  `propagate_uniform_expressions` and `deduplicate_outputs` at :6037-6041).
  A lane that was equal to such a lane is read from the first declared lane
  of the same value instead.
- `fs_constants` has three results. None: the vertex shader stores no such
  lane, the plain link decides. `Some` of no lane: it stores some, in
  varyings the fragment shader does not declare; the shader object's
  fragment record is the program's, and the program's vertex shader is
  still built for the fragment shader's reads (`mali::fragment_reads`),
  because the link removes the undeclared varyings. `Some` of lanes: the
  fragment shader is compiled with them.
- The record key of a linked fragment shader holds the lanes at the
  fragment locations: two vertex shaders that fold the same lanes into one
  fragment shader share its record, whatever order each declares its
  varyings in.
- A program whose every fragment read is folded has no varying program
  (`secondary_offset` null in the reference, `varyconst_names_swap_const`).
  The vertex record's key says whether it was built for a program
  (`FsReads::program`), so "a program's vertex shader for no reads" and
  "the shader object's own vertex shader" are two records.

Before this, the fragment shader read the table at its own locations. With
`varying vec4 a; varying vec4 b;` in the vertex shader (`b` a constant) and
`varying vec4 b; varying vec4 a;` in the fragment shader, a read of `a` (the
fragment location 1) was folded to `b`'s constant: a program that draws a
wrong value.

References (Mesa 26.2.1 on drm-shim, `tools/mali/testdata/`):

| pair | vertex varyings | fragment varyings, read | result |
|---|---|---|---|
| `varyconst_names_swap` | `a` (attribute), `b` (constant) | `b, a`; reads `a` | `a` loaded, 15-word varying program |
| `varyconst_names_swap_const` | the same | `b, a`; reads `b` | the constant, no varying program |
| `varyconst_names_subset` | `b` (constant), `a` (attribute) | `a`; reads `a` | `a` loaded, the object's fragment record |
| `varyconst_names_undeclared` | `v` (constant), `w` (attribute) | `w`; reads `w` | `w` loaded, 3-word varying program |
| `varyconst_names_undeclared_mixed` | `v` (attribute), `w_k` (attribute and constants) | `v`; reads `v` | `v` loaded, 20-word varying program |

Tests: `link.rs` `at_fragment_tests` (the mapping), `tests.rs`
`the_fragment_shaders_table_is_keyed_by_its_own_locations` and
`a_constant_lane_reaches_the_fragment_varying_of_its_name` (the link step),
`backend.rs` `mod mali` (the product's entry points: compile of each stage,
`compile_vs_linked`, link).

Measured through the product's entry points against main, 18,367 reference
programs: no program that was byte-equal changed, no refused program became
"compiled, not Mesa's", 21 programs became byte-equal (14 that differed,
7 that were refused).

## glmark2's colour lanes (plan #367 lower-texcoord-lane, FRAGCOLOR_LANE)

jellyfish's fragment shader (glmark2 22c527cb, `22fc`; the forecast note's
"jellyfish 8ee5" label is the scene's other shader, which `mix`es two
uniforms) ends `gl_FragColor = vec4((vAmbient + vDiffuse + caustics.rgb) *
colorMap.rgb, colorMap.a + pow(vFresnel.r, 2.0) - 0.3)`. Its references are
`tools/mali/testdata/gm2_fclane_1..4` (Mesa 26.2.1 on drm-shim, drawn with
`--uniform-values`); `tests/mali_texcoord_lane.rs` pins all four byte-equal.
What the lowering added (`src/shaderc/online/mali/nir_fs.rs`):

- **A swapped aligned pair of a varying's load** (`word_of`, gm2_fclane_1's
  `vec4(vd.g, vd.r, vd.b, va.r)`: the link packs the four lanes in one slot):
  `nir_opt_vectorize` pairs the two `f2f16`s whatever their order, one
  `V2F32_TO_V2F16.discard r0, r1^, r0^` with the sources in the colour's
  order. It is a `Word::Pair` like the in-order one. A uniform's pair the
  other way round has no reference and stays `ColourForm`.
- **`pow(a, 2.0)` is `a * a`** (`lane32`'s `Fexp2` arm; nir_opt_algebraic.py
  `fpow(a, 2.0) -> fmul(a, a)`): gm2_fclane_2's `pow(vd.r, 2.0)` and
  gm2_fclane_3's `vd.r * vd.r` are the same 32 words, the product fused
  with the sum it is read by (`FADD_IMM.f32 r4, r7^, #0xBE99999A` of
  `m.a - 0.3`, then `FMA.f32 r0, r0^, r0^, r4^`). The exponents 1.0, 3.0 and
  4.0 have no reference and stay `Arithmetic`.
- **A vec2 varying in lanes 2 and 3 of a slot as a coordinate** (`layout`,
  `TexLookup::load_lane`): the link compacts `t0` and `t1` into one slot,
  `LD_VAR_BUF_IMM ... .v4 @r4:r5:r6:r7`, and the look-up of `t1` stages
  `@r6:r7` in place (`TEX_SINGLE ... @r6:r7:r8, @r6:r7`), with no copy.
- **A 2D look-up read once is grafted where it is read** (`grafted_locals`,
  GLSL's `opt_tree_grafting`): `vec4 c = texture2D(s1, t1)` is read once (in
  the colour), `vec4 m = texture2D(s0, t0)` twice, so NIR has `m`'s look-up
  first and `va_lower_constants` (bifrost_compile.c:4517, before the
  pressure schedule at :4575) pushes `m`'s handle first, FAU `20001800,
  20011801`, though the schedule issues `c`'s look-up first. pan_shc's
  SPIR-V path does not graft and pushes them the other way round
  (cases.txt).

What is left on jellyfish: its vertex shader `08a2` (FMA, plan #367
lower-fma) and its other fragment shader `8ee5` (`FsOperandForm`: a uniform
first in `mix(color1, color2, uv.x * uv.y)`, no item yet). The caustics
coordinate is the next section's (mali-tex-coords.md).
