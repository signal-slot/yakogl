<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: dEQP-GLES2 constant operations (constop): constant built-in calls, constant colour lanes, -0.0 through a variable, fp16 constants

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`, `93bca01861b0`, `22c527cb`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**Study, plan #377 item study-constop** (issue #20; nothing under `src/`
changed). It covers three refusals of `src/shaderc/online/mali/mod.rs` that
the Mali-G610 tree at `37305608` (docs/es2-cts-failures.md section M, slices
`tools/cts/log/2026-11-15-t6-gles2-S{1..4}-37305608/`) reports:

| `MaliError` | Text (`mod.rs`) | Cases |
|---|---|---|
| `ConstantFold` | `:449` "a constant operation on or to a value that is not a finite normal float" | FS 489 Fail + 6 NotSupported, VS 114 Fail (and 9 VS Pass) |
| `NegZeroShared` | `:440` "a -0.0 that a comparison reads through a variable, or that another value reads too" | VS 70, FS 47 |
| `Fp16Inexact` | `:531` "a constant fp16 does not hold" | 3 (vertex cases, at the relink) |

Mesa is 26.2.1 (`$CONNECTED_DEPS_DIR/mesa-pan/mesa-26.2.1`); `G/` is its
`src/compiler/glsl/`, `N/` `src/compiler/nir/`, `P/` `src/panfrost/compiler/`.
Line numbers of our code are those at `38ad30eb` (no file under
`src/shaderc/online/mali/` differs from origin/main `dab58772`).

Plan #367 holds `CONST_FOLD` and `ARITH_CONST` as glmark2 meets them (section
5). This note takes the dEQP shapes left beside them.

## 1. Method

The tree's cases were sorted from `refusals.tsv` by test group. For each group
the dEQP shader was rebuilt from its generator at VK-GL-CTS `93bca01` (the
revision `DEQP_WORK` pins; `modules/glshared/glsShaderConstExprTests.cpp`,
`glsShaderLibraryCase.cpp`, `modules/gles2/functional/es2fShaderOperatorTests.cpp`,
`es2fShaderMatrixTests.cpp`, `es2fShaderStructTests.cpp`, read on GitHub). Each
shader went through the Mali compiler on the host
(`--features host-test,gpu-mali,shaderc-online,no-shader-table`,
`SHC_ONLINE.compile`, and `compile_vs_linked` for a pair). A temporary marker
on every `MaliError::{ConstantFold, NegZeroShared, Fp16Inexact}` site recorded
which site refused. The marker and the probe test were removed afterwards and
nothing of them is committed.

Check of the reconstruction: the template predicts each case's per-stage
verdict, and it matches the tree. `ceil`, `sqrt`, `sign`, `mix`, `asin`,
`length(1.0)`, `distance(1.0, 2.0)` and `refract(1.0, 1.0, 0.5)` are refused
`ConstantFold` in the fragment variant only. Their vertex variants fail
earlier on `Arithmetic` or `FusedMultiplyAdd`, as the tree shows. `step` is
refused in the vertex variant only, and `step_*_fragment` Passes on the board.
`radians`, `degrees` and `dot(1.0, 1.0)` compile and are not in the list.

The `random.*` groups (195 `ConstantFold`, 113 `NegZeroShared`) are written by
dEQP's random shader generator from a seed. Their sources come from the
`measure` item's host run (`tools/mali/testdata/deqp_shapes/`), and they are
counted here only as groups.

## 2. The shapes and their counts

`ConstantFold`, 618 cases (Fail unless noted). The sites are those the probe
recorded:

| Shape | Groups | FS | VS | Site |
|---|---|---|---|---|
| **S1a** a built-in call on constants (`const T cval = floor(T(37.3));`) | `constant_expressions.builtin_functions` | 50 | 64 | `nir.rs:2051` |
| **S1b** the same through a dot product or `mix` (an `ffma` of constants) | idem (`dot`/`length`/`normalize`/`distance`/`reflect`/`refract` vec2-4, `mix` and `asin` FS) | 29 | 18 | `nir.rs:2004` |
| **S1c** the same with a bool constant operand (`bcsel` of a folded compare) | `atan_separate_*_fragment` | 4 | 0 | `nir.rs:1997` |
| **S2a** mediump FS colour: `vec4(0.0, 0.0, 0.0, 1.0)` lanes times the scale, plus the bias | `operator.{binary_operator (90), unary_operator (18), geometric (26), common_functions (9)}` | 143 | 0 | `nir_fs.rs:1065`, `:1097` |
| **S2b** the same where `x * 57.29578` (`degrees`) or `x * 0.01745` (`radians`) meets the scale: a constant product not exact in fp16 | `operator.angle_and_trigonometry` | 8 | 0 | `nir_fs.rs:1087` |
| **S2c** FS matrix `++`/`--`: `vec4(.., 1.0) + vec4(.., 0.0)` | `matrix.{pre,post}_{in,de}crement.dynamic_*` | 36 | 0 | `nir_fs.rs:1097` |
| **S2d** FS constant matrices `const mat in0, in1; res = in0 op in1` | `matrix.{add,sub,mul}.const_*_fragment` | 27 | 0 | `nir_fs.rs:4523` (add, sub, mat4 mul), `:1065` (mat2/mat3 mul) |
| **S3** an unrolled float counter `i++` (`fadd(0.0, 1.0)`, ...) | `loops.{for,while,do_while}_constant_iterations.basic_*_float_fragment` | 3 + 6 NS | 0 | `nir_fs.rs:1097` |
| **S4** random shaders | `random.{basic_expression 48, texture 30, conditionals 26+8, scalar_conversion 25, comparison_ops 13+3, swizzle 13, exponential 12+5, trigonometric 10+1, all_features 1}` (FS+VS) | 178 | 17 | not measured |
| **S5** constants through structs, functions and compares | `struct.local.parameter_{in,}out_* (6 VS)`, `fragment_ops.interaction.basic_shader (3+3)`, `constant_expressions.{operators.math_mat, operators.selection, complex_types.struct}`, `function.*_variable_aliasing`, `functions.datatypes.struct_constructor_highp_in_fragment`, `misc.compound_assignment.mul_swizzled_vec_by_matrix`, `preprocessor.definitions.define_value_and_function_fragment`, `conditionals.if.constant_conditional_assignment_to_matrix`, `state_query.shader.uniform_value_sampler` | 11 | 15 | `nir.rs:2051` (`struct.local`, a compare of constants), `nir.rs:1997` (a `?:` on a constant bool) |
| (Pass) `shader_api.shader_source.split_source_*_fragment` | the test checks no draw | 0 | 9 Pass | - |

`NegZeroShared`, 117 cases. The random groups are `all_features` (19 FS, 30
VS), `trigonometric` (19, 19) and `conditionals` (8, 18). The others are
`fragment_ops.interaction.basic_shader.{42,91}` (VS) and
`functions.array_arguments.copy_local_inout_on_call_{fragment,vertex}`. Each
probe form refused at `glsl.rs:1912` (shape **N1**, section 3).

`Fp16Inexact`, 3 cases: `matrix.sub.const_{highp,mediump,lowp}_mat3_mat3_vertex`,
refused by `compile_vs_linked` (the log says "fragment shader", the stage the
relink builds; shape **H1**).

### What each shape needs after its fold (the next refusal)

- **S1, vertex variants (82)**: the program's fragment shader is ShaderLibrary's
  mediump compare (`bool RES = isOk(out0, ref_out0, 0.05)`). Today it refuses
  `IntValue`: 37 `builtin_functions.*_vertex` cases already stop there, and so
  do `trivial.float_vertex` and `operators.math_float_vertex`, while their
  `_fragment` twins Pass. Folding S1 moves the 82 vertex cases to `IntValue`
  (the study-intval / lower-intval family). They gain nothing until that lands.
- **S1, fragment variants (83)**: the highp FS-only template. `degrees`,
  `radians`, `step` and `dot(1.0, 1.0)` show the program compiles once its
  constant is a literal, so these are expected to Pass.
- **S2a-S3, highp variants**: the inputs and `res` are highp while `color`
  is `mediump`. 56 of the 143 S2a cases are highp, and of the 196 S2a, S2b,
  S2c and S3 cases 71 are highp, 71 mediump and 54 lowp. Once the colour
  folds, the highp ones can stop at `MixedPrecision` (the study-mixprec
  family). The 125 lowp and mediump ones are the expected gain.
- **S2d**: its first site is #367's (section 5). It is re-measured after
  #367's lowering.

## 3. The refusal sites

`ConstantFold`:

| Site | What refuses | Shapes |
|---|---|---|
| `nir.rs:1996-1998` | `alu_sized`, all operands constant: an operand that is not `plain` (`nir.rs:800-803`: a zero or a normal float). A boolean `true` (`0xffffffff`, a NaN pattern after `pan_nir_lower_bool_to_bitsize`), an infinity, a NaN or a denormal | S1c, S5 (`true ? 1.0 : 2.0` refuses here) |
| `nir.rs:2004` | a constant `Ffma` ("no_std has no fma") | S1b; #367's `gm2_arithconst_3/4` VS and glmark2's light-basic `normalize(LightSourcePosition.xyz)` stop here too |
| `nir.rs:2010-2051` | every other op on constants, on the premise "the front end folds a constant expression": `Fclamp`, `Frsq`, `Ffloor`, `Fceil`, `Ftrunc`, `Fcmp`, `Bcsel`, `B2f`, the conversions, the int ops, `Fsin`/`Fcos`/`Flog2` | S1a, S5 |
| `nir.rs:2062-2064` | a folded `Fadd`/`Fmul`/`Frcp`/`Fmin`/`Fmax` whose result is not `plain` (an overflow to infinity, a denormal): probe `3.0e38 * 10.0`, `1.0e-30 * 1.0e-15` | none outside S4 seen |
| `nir_fs.rs:1065` | a mediump lane `fmul` of two constants ("the front end folds them") | S2a, S2d (mul) |
| `nir_fs.rs:1087` | `fmul(#a, fmul(b, #c))`: the folded `a * c` not exact in fp16 | S2b |
| `nir_fs.rs:1097` | a mediump lane `fadd` of two constants | S2a (bias only), S2c, S3 |
| `nir_fs.rs:4520-4524` | a mediump IR `Fmul`/`Fadd` of constants: an operand or result not exact in fp16 | S2d; #367's `gm2_constfold_2..6` |
| `nir_fs.rs:4596` | a mediump compare of two constants that `nir::fold_int` does not fold | none seen |
| `nir_fs.rs:5587-5592` | `Terms::fold` (the reassociated sum tree): an operand or result not `plain` | none seen |

`NegZeroShared` (`glsl.rs`, `Tree::neg_zero_compares` and `plus_zero`,
`:1793-1917`, which carry out `N/nir_opt_algebraic.py:771-776` on the IR):

| Site | What refuses |
|---|---|
| `glsl.rs:1838-1843` | a compare with a -0.0 side whose other side may fold to a constant |
| `glsl.rs:1894-1896` | `fneg` of a value that may fold to a zero the rule cannot name (`-abs(0.0)`, a local stored twice) |
| `glsl.rs:1899-1903` | a `ConstF32` -0.0 that other readers share (`zero_for_compares` is not `Some(true)`) |
| `glsl.rs:1909-1914` | anything else that folds or may fold to -0.0: a local (`const float z = -0.0;`), a product (`-1.0 * 0.0`), a vector lane (`vec2(-0.0, 1.0).x`), a -0.0 read by a compare and by a product |

Every N1 probe refused at `:1912`: `const float z = -0.0; a.x < z` (VS and FS),
`float z = -1.0 * 0.0`, `vec2 z = vec2(-0.0, 1.0); a.x >= z.x`, and
`float z = -0.0; (a.x < z) ? a * z : ..`. The literal form `a.x < -0.0`
compiles (the VS; the FS fails `ColourForm` first), and `a + vec4(-0.0)`
compiles.

`Fp16Inexact`: `nir.rs:1979` (a constant `F2f16` not exact), `vec16.rs:476`,
and the mediump tree's `f16_rtne` sites in `nir_fs.rs` (`:1941`, `:6748`,
`:7142`, `:7168`, `:7203`, `:7222`, `:7423`, `:7531`, `:7580`, `:7682`,
`:7786`, `:8354`, `:8642`, `:8800`, `:9021`, `:9778`, `:9798`).
`select.rs:78` `f16_rtne` returns `None` outside the normal fp16 exponents.
In a mat4 variant of H1 the relink refused at `nir_fs.rs:6748` (`vectorise`,
the constant of a moved varying lane). The dEQP mat3 values (section 6)
compiled and relinked in the probe, so the H1 site is **not confirmed**: the
measure item's committed pair decides it.

## 4. What Mesa 26.2.1 does

**Built-in calls on constants are folded by the GLSL front end, at fp32.**
`G/ast_function.cpp:657-664`: in GLSL ES 1.00 (`is_version(120, 100)`) a call
whose arguments are constant expressions is replaced by
`sig->constant_expression_value(...)`, an `ir_constant`, and no instruction
is emitted. The call's body is evaluated by
`ir_function_signature::constant_expression_value`
(`G/ir_constant_expression.cpp:1170`) over the built-in's GLSL IR, and each
`ir_expression` by `:689` with the C expressions of
`G/ir_expression_operation.py`:
`rsq` `1.0F / sqrtf` (`:453`), `sqrt` `sqrtf` (`:454`), `floor` `floorf`
(`:563`), `ceil` (`:562`), `fract` `x - floorf(x)` (`:564`), `sign` (`:451`),
`rcp` (`:452`), `mul`/`add` (`:670`, `:646`), `min`/`max` (`:722-723`),
`saturate` (`:601`), `atan2` (`:752`), **`fma` `a * b + c` unfused**
(`:755`), `lrp` `a * (1 - t) + b * t` (`:757`). A `const` initialiser is
folded the same way (`G/ast_to_hir.cpp:4841-4842`, `:4904`). Apart from this
the GLSL IR has no constant-folding pass: `do_common_optimization`
(`G/glsl_parser_extras.cpp:2577-2617`) runs `do_tree_grafting`,
`do_minmax_prune`, `do_rebalance_tree`, `do_algebraic` and jumps. An operator
on constants that are not `const` variables (`color * 0.5` after
`color.x = res`) is left to NIR.

**mediump constants are rounded once to fp16.** `G/lower_precision.cpp:739-746`
(and `:1000-1010` for initialisers) converts each constant of a lowered
expression with `_mesa_float_to_half` (`src/util/half_float.h:62`), which
rounds to nearest even. Its slow path makes a subnormal, a zero or an
infinity, as docs/notes/mali-mixed-precision.md section 2 records.

**NIR folds everything else** (`N/nir_opt_constant_folding.c:41-56`,
`nir_eval_const_opcode` with `info.float_controls_execution_mode`), in each
`nir_opt_constant_folding` of Bifrost's loop (`P/bifrost/bifrost_nir.c:242`,
`:340`, `:367`, `:985`, `:1283`):

- A float result is flushed only if the mode asks for it
  (`N/nir_constant_expressions.py:97-98`, `:563-568`). A 16-bit result is
  `_mesa_float_to_float16_rtne` of the op computed in `float` on the halves'
  values unless the mode says RTZ (`:120-123`, `:551-556`).
- The GL path sets no float controls: nothing under `G/`, `src/mesa/` or
  `src/gallium/drivers/panfrost/` writes `float_controls_execution_mode`, so
  it is 0. There is no flush, no RTZ and no signed-zero preserve.
  `P/pan_compiler.c:308-320` derives the hardware's `ftz_fp16`/`ftz_fp32` from
  the same 0 (Valhall forces fp32 flush only when fp16 flushes), and
  `P/bifrost/bifrost_compile.c:4369-4372` likewise. Constant folding therefore keeps
  denormals, infinities and NaNs as IEEE gives them.
- NIR's `ffma` folds **fused** (`fmaf`, `N/nir_opcodes.py:1150-1163`), unlike
  the GLSL IR's `fma`. `frsq` is `1.0f / sqrtf` (`:267`), `ffloor`/`ffract`
  are `floorf`-based (`:439-440`) and `flrp` is unfused (`:1228`).
- Signed zero: with no preserve flag the `nsz` rules fire.
  `fadd(a, 0.0) -> a` (`N/nir_opt_algebraic.py:236`), `fadd(a, -0.0) -> a`
  (`:237`), `fmul(a, ±0.0) -> 0.0` under `nsz,nnan` (`:277-278`) and
  `ffma(±0.0, a, b) -> b` (`:305-306`). The compare rules
  `flt/fge(a, -0.0) -> (a, 0.0)`, `fneu(a, -0.0) -> fneu(0.0, a)` and
  `feq(-0.0, a) -> feq(a, 0.0)` (`:771-776`) build a **new** `0.0` immediate
  for the compare. Another reader of the original `-0.0` keeps it. Copy
  propagation has already handed a `const float z = -0.0` or a folded
  `-1.0 * 0.0` to the compare as a `load_const`, so the rule sees it.

## 5. What plan #367 holds, and what this plan takes

#367's references `tools/mali/testdata/gm2_constfold_1..6` (516cc7b1) and
`gm2_arithconst_1..4` (6beeba85) were run through the same probe:

- `gm2_constfold_2..6` (FS) refuse at `nir_fs.rs:4523` (the blur and Laplace
  weights, `0.0 * TextureStepX`). `gm2_constfold_1` refuses `ArithConstant`.
- `gm2_arithconst_3/4` (VS) and glmark2's `light-basic.vert` (with its added
  `const vec4 LightSourcePosition`) refuse at `nir.rs:2004`.

So #367's lowering owns `nir_fs.rs:4523` and `nir.rs:2004`. This plan takes:

- `nir.rs:1997` and `nir.rs:2010-2051` (S1a, S1c, S5) and `:2062`;
- `nir_fs.rs:1065`, `:1087` and `:1097` (S2a, S2b, S2c, S3), which no glmark2
  reference reaches;
- `NegZeroShared` (N1). glmark2's terrain `1637` is the only #367 shader with
  it, and no #367 reference makes it;
- `Fp16Inexact` (H1).

S1b and S2d wait for #367. After its `nir.rs:2004` and `nir_fs.rs:4523`
lowering they are re-probed, and whatever remains joins this family. One rule
is to hand over to #367's lower item: **an `ffma` of constants that comes
from a built-in call on constants (`normalize(const)`, `dot(const, const)`)
is Mesa's front-end fold, and it is unfused** (`a * b` rounded, then `+ c`
rounded; `G/ir_expression_operation.py:755`). It is not NIR's `fmaf`.

## 6. The dEQP shaders (as rebuilt; the measure item's pairs supersede them)

ShaderLibrary FS-only case (`constant_expressions.builtin_functions.*_fragment`;
`glsShaderConstExprTests.cpp` and `glsShaderLibraryCase.cpp`). The vertex
shader is `attribute highp vec4 dEQP_Position; void main() { gl_Position =
dEQP_Position; }`:

```
#version 100
precision highp float;
precision highp int;
uniform float ref_out0;
float out0;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
void main()
{
    const float cval = floor(float (37.3));
    out0 = cval;
    bool RES = isOk(out0, ref_out0, 0.05);
    gl_FragColor = vec4(RES, RES, RES, 1.0);
}
```

The expressions are `floor(T(37.3))`, `ceil(T(82.2))`, `fract(T(17.75))`,
`mod(T(87.65), MT(3.7))`, `sign(T(-18.0))`,
`smoothstep(MT(3.0), MT(5.0), T(4.0))`, `step(MT(3.2), T(4.2))`,
`mix(T(10.0), T(20.0), MT(0.75))`, `sqrt(T(10.0))`, `inversesqrt(T(10.0))`,
`length`/`normalize`/`distance`/`dot` of `1.0` or `vecN(1.0)`,
`faceforward(T(1.0), T(1.0), T(1.0))`, `reflect(vecN(1.0), vecN(1.0, 0.0..)).x`,
`refract(.., 0.5).x`, `asin(T(0.0))`, `atan(T(-1.0), T(-1.0))`, `atan(T(2.0))`
and `equal(ivecN(1), ivecN(2))`. In the vertex variant `out0` is a `varying`
written by the vertex shader, and the program's fragment shader is the
mediump compare (it refuses `IntValue`, section 2).

Operator FS case (`es2fShaderOperatorTests.cpp`), `add_assign_effect`,
mediump vec3 (the in1 swizzle is not quoted from the source):

```
varying mediump vec4 v_in0;
varying mediump vec4 v_in1;
void main()
{
	mediump vec3 in0 = v_in0.zxy;
	mediump vec3 in1 = v_in1.<swizzle>;
	mediump vec3 res = vec3(0.0);
	res = in0;
	res += in1;
	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyz = res;
	color = color * <scale> + <bias>;
    gl_FragColor = color;
}
```

The scale and bias are the entry's (`de::floatToString(x, 2)`: `0.25`/`0.5`
for add, `0.04`/`0.5` for degrees, `25.0`/`0.5` for radians, `0.8`/`0.1` for
fract). The unused colour lanes (`0.0 * scale + bias`, `1.0 * scale + bias`)
are the constants that refuse. Matrix constant inputs
(`es2fShaderMatrixTests.cpp`) are `mat3(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.2,
-0.3, 1.0)` (a translation, printed to one decimal) and `mat3(1.2, 0.1, -0.1,
0.1, 0.9, 0.2, 0.2, -0.1, 0.7)`, reduced as `vec4(res[0]+res[1]+res[2],
1.0)`.

## 7. Lowering plan (one session: lower-constop)

All of it is in `src/shaderc/online/mali/**`, with a host test
`tests/mali_deqp_a/mali_deqp_constop.rs` byte-compared to the `deqp_constop_*` references
(section 8). Order: after #367's `CONST_FOLD`/`ARITH_CONST` lowering. Re-probe
S1b and S2d first.

1. **Fold the highp ops on constants in `nir.rs` `alu_sized`**
   (`:1974-2066`, S1a, S1c, S5). Replace the refusing arms `:2010-2051` with
   Mesa's GLSL IR fold, mapping `Alu` to the shared
   `crate::shaderc::online::fold::fold_float` (`src/shaderc/online/fold.rs:24`,
   used by V3D and PowerVR; it is not changed). That function already has the
   exact `floor`, `ceil`, `trunc`, `fract`, correctly rounded `sqrt`,
   `rsq = 1 / sqrt` with two roundings, `sign`, compares, `b2f`, `i2f` and
   `f2i`. Add in `nir.rs`: `Fclamp` (min/max of the bounds), `Bcsel` on a
   constant condition, and the bool/int operands. `:1997` must test
   `plain` only for float operands, so that a bool `true` (`0xffffffff`) is
   read as a bool. Keep refusing what Mesa folds through the host's libm
   (`Fsin`, `Fcos`, `Flog2` other than exact cases) and any non-finite or
   denormal operand or result. No dEQP shape outside S4 needs those. They
   need a reference showing Mesa's bits first (`fmath.rs` is within 1 ULP,
   not glibc-exact).
   Caveat: S1 folds the **whole built-in** in GLSL IR order, and our IR lowers
   some built-ins differently. `mod` is `x - y * floor(x / y)` with a true
   division in GLSL IR (`ir_binop_div`), and `smoothstep` divides too.
   Ours may be `rcp`-then-`mul` or an `ffma`. Fold only where the IR's op
   sequence gives Mesa's bits, which each reference's FAU word shows. Leave
   `asin` and `atan` until their references match (their GLSL bodies are
   polynomials in `G/builtin_functions.cpp`).
2. **Fold two fp16 constants in the mediump lane walk** (`nir_fs.rs:1065`,
   `:1097`: S2a, S2c, S3). Do as `nir_eval_const_opcode` at 16 bits: the halves
   to `f32`, `*` or `+` in `f32`, then `f16_rtne`
   (`N/nir_constant_expressions.py:551-556`), and return the constant.
   The operands are the already rounded halves (`lower_precision`). An
   fp32 product of two halves is exact, so it is one rounding. Keep refusing a
   result that rounds to a subnormal, zero (from a non-zero) or infinity until
   a reference shows one. The block at `nir_fs.rs:4507-4527` (`f16_exact` on
   both operands and the result) is #367's. Make the new fold compute
   the same bits where both apply, so the two never disagree.
3. **`nir_fs.rs:1087`** (S2b, 8 cases). The rule at
   `N/nir_opt_algebraic.py:2406` folds `a * c` at fp16. Replace the
   `f16_exact` test by the step-2 fold (RTNE of the product of the two
   halves). Check against `deqp_constop_op_degrees_*`.
4. **N1, `glsl.rs` `plus_zero`** (`:1909-1914`, `:1899-1903`). Where the
   compare reads a value that folds to -0.0 (a local, a product, a vector
   lane) or a shared -0.0 constant, append a fresh `IrOp::ConstF32` with
   those lanes `+0.0` and point the compare's source at it. Leave the
   original for its other readers, as the rule's replacement does
   (`:771-776`). The order of the two constants in the FAU/immediates is
   what `deqp_constop_nz_*` pins. If the session runs short, this step is
   the one to move to a second session (117 cases, all but 4 in `random.*`:
   check the measure item's pairs first).
5. Not in this session: **H1** (`Fp16Inexact`, 3 cases). Mesa's
   `_mesa_float_to_half` never refuses: it gives a subnormal, a zero or an
   infinity. So `f16_rtne` at the moved-varying sites would get a full
   RTNE with subnormals, once `deqp_constop_mat3sub_vs` shows Mesa's words. Also
   not in it: `nir.rs:2062` (inf/denormal results) and the S4 shapes the
   measure item does not attribute to S1-S3.

Expected yield of steps 1-3, before the next refusal: S1 fragment 54 of the
83 (S1a 50 + S1c 4; S1b's 29 follow #367). The 82 vertex variants move to
`IntValue`. S2a-S3 give their 125 lowp and mediump cases; the 71 highp
ones may move to `MixedPrecision`. Step 4 adds up to 117. The board
rerun counts it.

## 8. Reference cases for ref-constop

All `tools/mali/testdata/deqp_constop_<name>.{vert,frag,expect.json}`, made
with pan_shc and the drm-shim as `gm2_*` are, each from the dEQP source above
or the measure item's pair:

| Name | Shape | What it pins |
|---|---|---|
| `ce_floor_fs` | S1a | the highp constant program (FAU word of `37.0`), the base for the rest |
| `ce_inversesqrt_vec4_fs` | S1a | `1 / sqrtf` with two roundings, vec4 |
| `ce_mod_vec2_float_fs` | S1a | GLSL IR's `x - y * floor(x / y)`, true division and unfused |
| `ce_smoothstep_fs` | S1a | `clamp` and division in the front-end fold |
| `ce_sign_vec3_fs`, `ce_fract_vec2_fs`, `ce_ceil_fs` | S1a | the simple ops |
| `ce_atan_separate_fs` | S1c | a bool constant operand, the inlined `atan` body's bits |
| `ce_asin_fs` | S1b | `asin`'s polynomial (after #367's `:2004`) |
| `ce_normalize_vec3_fs`, `ce_dot_vec3_fs` | S1b | the unfused front-end `dot` (the rule handed to #367) |
| `ce_floor_vs` | S1a VS | the vertex words of a constant varying (its FS refuses `IntValue` today) |
| `struct_param_out_vs` | S5 | a compare of constant struct members |
| `op_add_assign_effect_mediump_vec3_fs` | S2a | the fp16 colour lanes `0.0 * 0.25 + 0.5`, `1.0 * 0.25 + 0.5` |
| `op_minus_lowp_float_fs`, `op_abs_mediump_float_fs` | S2a | a unary and a function case |
| `op_abs_highp_float_fs` | S2a highp | whether Mesa's program is the mixed-precision one (mixprec handoff) |
| `op_degrees_mediump_float_fs` | S2b | the fp16 RTNE of `57.29578 * 0.04` |
| `matrix_preinc_mediump_mat3_fs` | S2c | `1.0 + 0.0` lanes |
| `loops_for_basic_mediump_float_fs`, `loops_while_basic_highp_float_fs` | S3 | the unrolled float counter |
| `nz_local_cmp_vs`, `nz_local_cmp_fs` | N1 | `const float z = -0.0; a.x < z` |
| `nz_prod_vs` | N1 | `float z = -1.0 * 0.0` |
| `nz_shared_vs` | N1 | `(a.x < z) ? a * z : ..`: both a `0.0` and a `-0.0` constant |
| `mat3sub_vs` | H1 | `matrix.sub.const_mediump_mat3_mat3_vertex` as a pair (the relink) |
| `cf_inf_fs`, `cf_denorm_fs` | `nir.rs:2062` | optional: Mesa's bits for an infinite and a denormal fold (float controls 0) |

### References made (item ref-constop, 2026-11-16)

All 28 of the table (the optional two included) are made. The integration tip
has no `tools/mali/testdata/deqp_shapes/` pair for any of them, so each
dEQP text was rebuilt from VK-GL-CTS `93bca01861b0` (`G2` below is
`modules/gles2/functional/`, `GS` `modules/glshared/`). The `nz_*` and `cf_*`
pairs are reductions: N1's dEQP cases are random or long
(`functions.test:2006-2047`), so these take section 3's probe forms in the
style of `negzero_local` and `negzero_vs_select`. Every reference is the pair as
committed, drawn once by Mesa 26.2.1's panfrost on the drm-shim and extracted:

```sh
tools/mali/drm_shim_ref.sh run $SHIM tools/mali/testdata/deqp_constop_<name>.vert \
    tools/mali/testdata/deqp_constop_<name>.frag <out>/deqp_constop_<name> --uniform-values
python3 -I tools/mali/pan_ref_diff.py extract <out>/deqp_constop_<name>.trace --draw \
    > tools/mali/testdata/deqp_constop_<name>.expect.json
```

`matrix_preinc_mediump_mat3_fs` was drawn with `--mat-columns`, because dEQP enables every
column of `a_mat3`; gl_ref.py does that itself since #25295 (no option). `$SHIM` is the `drm_shim_ref.sh build` layout (`inst/`). It is
configured with that script's meson options in a second build directory of the
`build_pan_shc.sh` tree (`$CONNECTED_DEPS_DIR/mesa-pan/mesa-26.2.1`, extracted
from the tarball that `third_party/mesa-26.2.1/UPSTREAM` checks). This build
reproduces `gm2_constfold_1.expect.json` byte for byte.

| Reference | dEQP case (`dEQP-GLES2.functional.shaders.`) | Source (rebuilt) |
|---|---|---|
| `ce_floor_fs` | `constant_expressions.builtin_functions.common.floor_float_fragment` | `G2/es2fShaderConstExprTests.cpp:112`; template `GS/glsShaderConstExprTests.cpp:102-111,132-187`; `GS/glsShaderLibraryCase.cpp:141-191` (VS), `:359-427` (FS), `:1061-1072`; `framework/opengl/gluShaderLibrary.cpp:1981-1982` |
| `ce_inversesqrt_vec4_fs` | `...exponential.inversesqrt_vec4_fragment` | `es2fShaderConstExprTests.cpp:102`, the same template (`.w`, `:138`) |
| `ce_mod_vec2_float_fs` | `...common.mod_vec2_float_fragment` | `:115`, the `${MT}` scalar variant (`glsShaderConstExprTests.cpp:191-198`) |
| `ce_smoothstep_fs` | `...common.smoothstep_float_fragment` | `:121` |
| `ce_sign_vec3_fs` | `...common.sign_vec3_fragment` | `:111` |
| `ce_fract_vec2_fs` | `...common.fract_vec2_fragment` | `:114` |
| `ce_ceil_fs` | `...common.ceil_float_fragment` | `:113` |
| `ce_atan_separate_fs` | `...trigonometry.atan_separate_float_fragment` | `:86` |
| `ce_asin_fs` | `...trigonometry.asin_float_fragment` | `:84` |
| `ce_normalize_vec3_fs` | `...geometric.normalize_vec3_fragment` | `:150` |
| `ce_dot_vec3_fs` | `...geometric.dot_vec3_fragment` | `:145` |
| `ce_floor_vs` | `...common.floor_float_vertex` | `:112`; `glsShaderLibraryCase.cpp:285-356` (VS), `:233-282` (FS) |
| `struct_param_out_vs` | `struct.local.parameter_out_highp_vertex` | `G2/es2fShaderStructTests.cpp:163-209,607-644`; `GS/glsShaderRenderCase.hpp:71-79` |
| `op_add_assign_effect_mediump_vec3_fs` | `operator.binary_operator.add_assign_effect.mediump_vec3_fragment` | `G2/es2fShaderOperatorTests.cpp:501-505,590-742,1622,1965-2089` |
| `op_minus_lowp_float_fs` | `operator.unary_operator.minus.lowp_float_fragment` | idem, `:1525` |
| `op_abs_mediump_float_fs`, `op_abs_highp_float_fs` | `operator.common_functions.abs.{mediump,highp}_float_fragment` | idem, `:1778` |
| `op_degrees_mediump_float_fs` | `operator.angle_and_trigonometry.degrees.mediump_float_fragment` | idem, `:1733` |
| `matrix_preinc_mediump_mat3_fs` | `matrix.pre_increment.dynamic_mediump_mat3_fragment` | `G2/es2fShaderMatrixTests.cpp:888-1118,1165-1198,1271,1296-1376` |
| `mat3sub_vs` | `matrix.sub.const_mediump_mat3_mat3_vertex` | idem, `:80-85,831-850,1265,1356-1362` |
| `loops_for_basic_mediump_float_fs` | `loops.for_constant_iterations.basic_mediump_float_fragment` | `G2/es2fShaderLoopTests.cpp:284-472,1301,1323` |
| `loops_while_basic_highp_float_fs` | `loops.while_constant_iterations.basic_highp_float_fragment` | idem |
| `nz_local_cmp_vs`, `nz_local_cmp_fs`, `nz_prod_vs`, `nz_shared_vs` | N1 (section 3) | reductions of section 3's probes; `nz_shared_vs` writes `z` to `gl_Position.x` so that a `-0.0` reader stays besides the compare |
| `cf_inf_fs`, `cf_denorm_fs` | `nir.rs:2062` | reductions: `3.0e38 * 10.0`, `1.0e-30 * 1.0e-15` through a local |

Corrections to section 6 found while rebuilding:

- The operator, matrix, loop and struct shaders have no `#version` and no
  `precision` statement; every variable carries its own qualifier.
- The bias is printed `0.50` (`floatToString(x, 2)`), not `0.5`. The in1
  swizzle of a vec3 is `yzx` (`:502`).
- The second constant mat3 is `mat3(1.2, 0.1, 0.2, 0.1, 0.9, -0.1, -0.1, 0.2, 0.7)`.
  `s_constInMat31` is read row-major (`tcuMatrix.hpp:336-341`) and written
  column-major (`:831-850`), so the text is the transpose of the array.
- A float loop counter of the constant count declares an unused
  `uniform <prec> float uf_one;` (`es2fShaderLoopTests.cpp:329-330`). The increment is
  `ndx += 0.333333`.

What the references show (Mesa's words; nothing of ours was run):

- **S1** folds at fp32 into one FAU word, as section 4 says. Examples: `floor` `0x42140000`
  (37.0), `ceil` `0x42a60000`, `fract` `0x3f400000`, `dot` `0x40400000`,
  `atan` `0xc016cbe4`, and `inversesqrt` `0x3ea1e89b` (`1 / sqrtf`, two roundings).
  `mod` gives `0x40233340` (2.5500031). That is `x - round(y * floor(x / y))`, the true division
  and unfused; a fused one would give `0x40233335`. `normalize` gives
  `0x3f13cd3a`. `sign`, `smoothstep` and `asin` become inline constants
  (`-1.0`, fp16 `0.5`, `0.0`). `ce_floor_vs` has no varying program: the link
  moves the constant out0 into the FS as fp16 `0x50a0`.
- **S2a**: Mesa folds a constant colour lane only where its v2f16 pair is all
  constant (`op_degrees`: lanes z, w are the FAU word `0x38523800`, 0.5 and
  RTNE(1.0 * 0.04 + 0.5) = `0x3852`; ATEST reads `0x3f0a4000`). A constant
  lane paired with a computed one stays an ALU lane. `add_assign_effect`'s
  w is `MKVEC(x, 1.0)` then `FMA.v2f16 * 0.25 + 0.5`, and `minus`'s y is the
  zero lane of the same FMA. `matrix_preinc`'s w (`1.0 + 0.0`) is a run-time
  `FADD.v2f16` as well. The lower item's step 2 has to follow this pairing,
  not fold every lane.
- **S2b is not folded by Mesa.** `op_degrees` keeps `FMA.v2f16 x * 57.28125`
  (`0x5329`) and then `FMA.v2f16 * 0.04 + 0.5` (`0x291f`). There is no `a * c` constant,
  so step 3 (section 7) should emit both multiplies rather than fold.
- **S3**: both loops unroll and vanish. `res` is `coords.wxyz`, with no counter
  constant left.
- **S5** (`struct_param_out_vs`) folds to a constant colour that the link
  moves into the FS (`0x3c003c00`). The VS is only the position.
- **N1**: in `nz_local_cmp_vs/fs` and `nz_prod_vs` the compare reads the inline `0x0`
  (`FCMP_OR.f32.lt ..., 0x0`), and no `-0.0` remains. `nz_shared_vs` has both:
  the compare's inline `0x0` and the FAU word `0x80000000` for the output
  lane, as `:771-776` predicts.
- **cf**: float controls 0 keep both. `cf_inf_fs` pushes `0x7f800000` and
  `cf_denorm_fs` pushes `0x00000001` (the denormal 1e-45, not flushed).

Open points of section 9 that these settle:

- **H1** (Mesa's side): `mat3sub_vs` folds the whole mediump colour at fp16
  and the link moves it into the FS as the FAU words `0xb8009000`,
  `0x3c003265` (x = -2^-11 `0x9000`, y = -0.5, z = `0x3265`, w = 1.0). The
  exact result 0 is not what fp16 gives here. So the relink's constant is the moved varying
  lane's (the `nir_fs.rs:6748` kind of site), computed at fp16. Which of our
  `f16_rtne` sites refuses is still to be checked on our side (lower-constop).
- **op_abs_highp mixed precision**: yes. The highp FS loads fp32, takes `abs` at
  fp32 inside the conversion (`FADD.f32 r0.h0, r0.abs`), and does the colour
  at fp16 (`FMA.v2f16`). The mediump FS converts first and takes `abs` at fp16.
  The highp program is the mixed one (mixprec handoff).

## 9. Left open

- S4 (195 `ConstantFold`, 113 `NegZeroShared` in `random.*`): attribute to
  S1-S3/N1 from the measure item's `deqp_shapes` pairs before the board
  session. The rest (transcendentals on constants, inf/denormal folds) gets a
  later item.
- The H1 site is unconfirmed on our side (section 3). Mesa's side is in
  section 8, "References made".
- The VS S1 cases need `IntValue` in the compare fragment shader (intval).

## 10. Lowering map (at 008306cb31fe)

**Item map-constop, plan #377.** Read at `008306cb31fe`, the integration tip
(`src/shaderc/online/mali/` has moved a few lines since section 3's `38ad30eb`,
and #367's `420ea31e` added `const_dot`). Docs only: nothing was built or run,
so each raise site below is named **by reading** the code against the
reference's source. The first act of lower-constop is a probe that prints
every pinned reference's first refusal (`file:line`) and checks this map.
Paths are `src/shaderc/online/mali/` unless given. Every test of
`tests/mali_deqp_a/mali_deqp_constop.rs` is ignored today (28 tests, one `REFUSED` row
each, `refusals_pinned`); a lowering un-ignores a test and deletes its
`REFUSED` row in the same commit, or repins the row to the next refusal.

### 10.1 What sections 7 and 8 get wrong, from the references and the code

- **Section 7 step 3 (fold `a * c`) is withdrawn.** Mesa keeps both multiplies of
  `op_degrees` (section 8). Only the exact case folds (`nir_fs.rs:1087-1100`,
  `fsarith_70_loopcarry`); an inexact product is emitted as two `fmul`s (10.5).
- **Section 7 step 4 cannot "append a `ConstF32`"** in `glsl.rs`'s `Tree`:
  `instrs` is a fixed `&mut [IrOp]` copy (`glsl.rs:76`, `alloc_copy` at `:165`)
  and a value's id is its position. The `+0.0` is made per use, where the NIR
  builders read the operand (10.6).
- **The fold is per IR op, not per built-in.** The front end has expanded
  `mod`, `smoothstep`, `degrees`, `asin`, `atan` into IR ops
  (`builtin_call.rs:988-1130`) that are not Mesa's GLSL IR bodies; folding each
  op gives Mesa's bits only where the roundings coincide (10.2).
- **Our highp FS `sqrt` is not `sqrtf`**: `nir_fs.rs:2381-2385` lowers it to
  `frcp(frsq(x))`, three roundings when folded step by step; Mesa's GLSL fold is
  `sqrtf` (`G/ir_expression_operation.py:454`). No reference has a constant
  `sqrt`: keep it refused (R7).

### 10.2 Step 1: fold the highp operations on constants (`nir.rs`)

S1a, S1c, S5 and the highp counter loop.

**(a) Raise sites**, `Nir::alu_sized` (`nir.rs:1966-2072`), all operands
`Val::Const`, op not an intrinsic:

| Site | Condition | Reached by |
|---|---|---|
| `nir.rs:1998` | an operand is not `plain` (`nir.rs:800-803`: zero or a normal float), tested for **every** op, so a bool `true` (`0xffffffff`) refuses before the op is looked at | `struct_param_out_vs`, `ce_atan_separate_fs` |
| `nir.rs:2005` | `Alu::Ffma` | `ce_smoothstep_fs` (`ffma(-2, t, 3)`, `builtin_call.rs:1000`), `ce_mod_vec2_float_fs` (`ffma(y, -f, x)`, `:1019`) |
| `nir.rs:2015` | `fold_float(Frsq)` is `None` (`fold.rs:56-57`) | `ce_inversesqrt_vec4_fs` only if its input leaves `sqrt_exact`; otherwise its first refusal is another row |
| `nir.rs:2022-2059` | the catch-all arm: `Fclamp`, `Ffloor`, `Fceil`, `Ftrunc`, `Fcmp`, `Icmp`, `B2f`, `Bcsel`, `F2i`, `I2f`, the int ops, `Fsin`, `Fcos`, `Flog2`, `Fddx`, `Fddy` | `ce_floor_fs`, `ce_ceil_fs` (`nir_fs.rs:2386-2387`), `ce_fract_vec2_fs` (`Ffloor` inside `Ffract`, `:2389-2393`), `ce_sign_vec3_fs` (`Fcmp`, `B2f`, `:2395-2402`), `ce_mod` (`Ffloor`), `ce_asin_fs`, `ce_atan_separate_fs`, `loops_while_basic_highp_float_fs` (`Fcmp` on the counter; or `nir_fs.rs:4601` if the walk takes the compare) |
| `nir.rs:2071` | the result is not `plain` | step 6 only |

**(b) Functions to change and Mesa's rule.** All in `alu_sized`:

- R1. Test `plain` only on the **float** operands of the op. A bool (`Bcsel`'s
  condition, `B2f`'s source) is `0` or `0xffffffff` and is read as a bool.
  Move the `:1998` test below the per-op split.
- R2. `Ffloor`, `Fceil`, `Ftrunc`, `Fcmp`, `B2f`, `I2f`, `F2i` through
  `fold::fold_float` (`fold.rs:24-93`; exact, no libm; shared with V3D and
  PowerVR, not changed). `fract` is not an `Alu` here: it is `x + -floor(x)`
  (`nir_fs.rs:2389`), GLSL's `x - floorf(x)` (`G/ir_expression_operation.py:564`),
  the same two roundings.
- R3. Add in `nir.rs`: `Fclamp(mode)` as `min(max(x, lo), hi)` of the mode's
  bounds, and `Bcsel` on a constant condition (the arm taken; the other may be
  a lane). Compare results are `0xffffffff` / `0` (`fold.rs:37`).
- R4. `Ffma` of constants is **unfused**: `a * b` rounded, then `+ c` rounded
  (`G/ir_expression_operation.py:755`; `fold_float`'s `Ffma` is `fx * fy + fz`).
  Its source here is the front end's expansion of a built-in on constants, which
  Mesa folds mul then add; NIR's fused `fmaf` (`N/nir_opcodes.py:1150`) never
  meets a constant (the late fusion is after folding). Evidence: `ce_mod`'s FAU
  `0x40233340` (unfused) against `0x40233335` (fused), section 8. This site is
  also #367's (section 5): land R4 once, in whichever lower item comes first.
- R5. `mod`: ours is `x * rcp(y)`, `floor`, `ffma(y, -f, x)`
  (`builtin_call.rs:1013-1021`), Mesa's `x / y` true division. The floors agree
  unless `x / y` is within an ulp of an integer; `87.65 / 3.7` is not. A host
  test with a quotient at the edge pins the choice (fold as ours, or refuse a
  `Ffloor` of a folded `Fmul(_, Frcp(_))` within 2 ulp of an integer). The same
  caution for `smoothstep` (`:995-996`): `(4 - 3) / (5 - 3)` is exact.
- R6. Keep refusing `Fsin`, `Fcos`, `Flog2` (Mesa's libm: `fmath` is within 1 ulp,
  not glibc-exact; `fold_float` folds the exact cases only) and `Fsqrt` (10.1).
- R7. `asin` and `atan`: Mesa's GLSL front end folds them through its own GLSL IR
  bodies (`G/builtin_functions.cpp`); ours transcribes `nir_atan`/`build_asin`
  (`builtin_call.rs:1066-1110`). `asin(0.0)` is `0.0` by any method.
  `atan(-1.0, -1.0)` must give `0xc016cbe4` (section 8): the lower item computes
  it on the host first; if the bits differ, `ce_atan_separate_fs` stays
  ignored with its refusal repinned (no fitted constants).
- Sign of zero and NaN: Mesa sets no float controls (section 4), so results are
  IEEE; `plain` stops a fold that would give `NaN`, `inf` or a denormal until
  step 6.

**(c) Tests un-ignored**: `constop_ce_floor_fs`, `constop_ce_ceil_fs`,
`constop_ce_fract_vec2_fs`, `constop_ce_sign_vec3_fs`,
`constop_ce_inversesqrt_vec4_fs` (if its first refusal is in this table),
`constop_ce_mod_vec2_float_fs`, `constop_ce_smoothstep_fs`, `constop_ce_asin_fs`,
`constop_struct_param_out_vs`, `constop_loops_while_basic_highp_float_fs`;
conditionally `constop_ce_atan_separate_fs` (R7). **Repinned, still ignored**:
`constop_ce_floor_vs` (its fragment shader is the mediump `isOk` compare and
refuses `IntValue` next, section 2; lower-intval un-ignores it).

**(d) glmark2 verdicts that may move**: by reading none of
`tests/fixtures/mali_glmark2_verdicts.txt:23` (bump `487d`) or `:27` (effect2d
`3c3d`, `nir_fs.rs:4528`, `0.0 * TextureStepX`) reaches these arms. A program
whose first refusal is a catch-all arm moves to its next refusal; the corpus
run (`tests/mali_glmark2_corpus.rs`, `MALI_GLMARK2_WRITE=1`) decides and the
fixture moves in the same commit.

**(e) Risks.** (1) `tests.rs:1186` (`gl_Position = vec4(p, 0.0, 0.0)`,
`ConstantFold`) is `rcp(0)` = `inf` refused at `:2071`: it must stay refused.
(2) A folded operand now meets `Alu`'s rules (`nir.rs:2078-`: `Fadd(a, 0.0)`
and the like) that no reference drew with a constant there; each un-ignored
test must be byte-equal, not only compile. (3) The expansions differ from
Mesa's GLSL bodies (R5, R7): equal on the measured cases, possibly not on
`random.*`; the board rerun is the check.

### 10.3 Step 2: constant `dot` and `normalize` in the highp fragment shader

S1b; shared with #367 (section 5: the front end's `dot` is unfused).

**(a)** `nir_fs.rs:2670-2682` (the highp `Fdot2/3/4` arm): `Fmul` of the last
lane, then `Ffma` down to lane 0 through `op32`, so a constant dot reaches
`nir.rs:2005`. `ce_dot_vec3_fs` and `ce_normalize_vec3_fs` stop here. The vertex
arm folds already (`nir.rs:3212`, `const_dot` `:2478-2493`).

**(b)** Before the chain call `nir::const_dot(n, va, vb)` (make it
`pub(super)`): `result = a0*b0; result += a1*b1; ...` from **lane 0**, each
product and sum rounded on its own (`G/ir_constant_expression.cpp:45-54`). The
chain's order (last lane first, fused) differs, so its constants cannot be
folded op by op. `normalize` is then `frsq` of the dot (`1 / sqrtf`, two
roundings, `nir.rs:2012-2016`) and the lane products by it. Mesa's words: `dot`
`0x40400000`, `normalize` `0x3f13cd3a`. The mediump twin (`nir_fs.rs:4789-4806`)
gets no change: no reference draws a constant mediump dot.

**(c)** `constop_ce_dot_vec3_fs`, `constop_ce_normalize_vec3_fs`.
**(d)** none by reading (bump `487d`'s `normalize` is of a computed map vector).
**(e)** A `normalize` of a zero vector gives `rsq(0)` = `inf`: `plain` keeps it
refused. Both lower items edit this site: coordinate with #367.

### 10.4 Step 3: two fp16 constants in the mediump walk (`nir_fs.rs`)

S2a, S2c, S3.

**(a) Raise sites:**

| Site | Condition |
|---|---|
| `nir_fs.rs:1070` (`Fs::op`) | `Fmul` of two constants in a lane of an operation that is **not** all constant |
| `nir_fs.rs:1102` | `Fadd` of two constants, the same |
| `nir_fs.rs:4528` | the walk's `Fmul`/`Fadd` with **every** lane constant: an operand or the result not `f16_exact` (S3's `0.05` and `0.333333`; S2c's `1.0 + 0.0` is exact) |
| `nir_fs.rs:4601` | a compare of two constants that `nir::fold_int` does not fold (S3's `ndx < 1.0`) |
| `nir_fs.rs:5595` (`Terms::fold`) | an operand or result not `plain`: none seen |

`:1070` and `:1102` are reached when the vector has computed lanes beside
constant ones (`color = vec4(res, 0, 0, 1) * 0.04 + 0.50`: lanes `y, z, w` are
`const * const`); the all-lane block `:4507-4529` takes a fully constant vector.

**(b) Rule.** `nir_opt_constant_folding` at 16 bits is
`f16_rtne(op(f32(a), f32(b)))` with `a`, `b` the fp16 values: `lower_precision`
rounds each mediump constant with `_mesa_float_to_half` (RTNE,
`G/lower_precision.cpp:739-746`), and `N/nir_constant_expressions.py:551-556`
rounds the result. A product or sum of two halves is exact in fp32, so one
rounding. Mesa folds a lane only where its **pair** is all constant (section 8:
`op_degrees`' lanes `z, w` are the FAU word `0x38523800`; lanes `x, y` stay an
`FMA.v2f16` that carries `y`'s constant). Changes:

- In the pair loop of the `Fmul`/`Fadd` arm (`nir_fs.rs:4561-4583`): for a pair
  whose lanes all have two constant operands, fold each lane to
  `Val::Const(fp32 bits of the half)` of
  `f16_rtne(op(half(a), half(b)))`, `half = select::f16_rtne` (`select.rs:77-92`).
  The fp32 bits of the half keep later `f16_exact` tests true. `f16_rtne` is
  `None` for a subnormal, a zero from non-zero operands or an overflow: keep
  `ConstantFold` there (no reference).
- For a pair with a computed lane beside a constant-operand lane (`:1070`,
  `:1102`): do not refuse; make `f.node(op, [Const(a), Const(b)])` with the
  operands rounded to halves so the lane stays an ALU lane (`FMA.v2f16`'s second
  lane in `op_add_assign_effect` and `op_minus`). Whether `node()` and the pair
  packer (`vectorise`, `nir_fs.rs:6751`) accept a node of two constants is **not
  checked**; the first host run shows it, and if not the constant must move to
  the pair's FAU operand. It is the main risk of the step.
- A lone lane (a `vec3`'s `z`, partner `Undef`) is a pair of one: same rule;
  `op_add_assign_effect_mediump_vec3_fs` is its reference.
- `:4528`: replace the `f16_exact` test of the operands and the result by the
  same `f16_rtne` fold; #367's `gm2_constfold_2..6` (exact operands) must stay
  byte-equal (`tests/mali_arith_const.rs` and the `gm2_constfold_*` tests).
- `:4601`: a compare of two fp16 constants folds on the halves' float values to
  the bool. It unrolls S3's counter (`0.05`, `0.3833`, `0.7168`, `1.05`: three
  passes of `res.yzwx`, so `res` is `coords.wxyz`).

**(c) Tests un-ignored**: `constop_op_abs_mediump_float_fs`,
`constop_op_minus_lowp_float_fs`, `constop_op_add_assign_effect_mediump_vec3_fs`,
`constop_matrix_preinc_mediump_mat3_fs`, `constop_loops_for_basic_mediump_float_fs`.
**Repinned**: `constop_op_abs_highp_float_fs` (the mixed-precision program:
`MixedPrecision` next, lower-mixprec). `constop_op_degrees_mediump_float_fs`
waits for step 4.

**(d)** none by reading (effect2d `3c3d`'s `:4528` has a uniform operand); the
corpus run decides.
**(e)** `:1070`/`:1102` are today's guard against emitting a `Fmul` of two
constants: mixed vectors now emit ALU lanes with a constant in both operands,
which no other reference has. A `tests.rs` pin of `ConstantFold` for such a
shape changes (`grep ConstantFold tests.rs`; `:8853` is one, step 4).

### 10.5 Step 4: S2b keeps both multiplies (`nir_fs.rs:1087-1100`)

**(a)** `nir_fs.rs:1092` (`Fs::op`, the `const_product` arm): the folded `c1 * c2`
not `f16_exact` returns `ConstantFold`. `constop_op_degrees_mediump_float_fs`
(`in0 * 57.28125 * 0.04`) stops here, on lane `x`, before step 3's lanes.

**(b)** Mesa keeps `FMA.v2f16 x * 57.28125`, then `FMA.v2f16 * 0.04 + 0.50`
(section 8): no `a * c`. Why the rule `~fmul(#a, fmul(b, #c))`
(`N/nir_opt_algebraic.py`, the reassociation of constants) folds case 70's
`(acc * 2.0) * 0.5` but not this is a **measured** difference with no cause
established. The criterion both references satisfy is "fold when the folded
constant is exact in fp16", which is what the code has. So: add that test to the
arm's guard (`self.const_product(x, y)` is `Some` **and** `f16_exact(c1 * c2)`),
and let an inexact product fall to `(AluOp::Fmul, _) => self.node(Fmul, [x, y])`
(`:1105`) instead of returning. Do not generalise from two references: the lower
item draws one more inexact product with `tools/mali/deqp_ref.sh` before it
relies on the criterion.

**(c)** `constop_op_degrees_mediump_float_fs` (with step 3: its `y, z, w` lanes
and `opt.rs`'s fusion into `FMA.v2f16 * 0.04 + 0.5`).
**(d)** none by reading (a mediump `fmul(fmul(x, #c1), #c2)` with an inexact
product).
**(e)** `tests.rs:8853` (`* 0.1 * 0.3` is `ConstantFold`) is drawn by no
reference ("they pin the walk, not Mesa", section 5 of
`docs/notes/mali-constant-products.md`): re-pin it in this commit.

### 10.6 Step 5: N1, -0.0 through a variable (`glsl.rs` and the NIR builders)

117 cases, almost all `random.*`.

**(a) Raise sites** (`glsl.rs`, `Tree::neg_zero_compares` and `plus_zero`, called
from `:177`):

| Site | Condition |
|---|---|
| `glsl.rs:1841` | a compare with a `-0.0` side whose other side may fold to a constant (`maybe_const`) |
| `glsl.rs:1895` | `fneg` of a value that may fold to a zero the rule cannot name (`-abs(0.0)`, a local stored twice) |
| `glsl.rs:1902` | a `ConstF32` with `-0.0` lanes that other readers share (`zero_for_compares` is not `Some(true)`): `nz_shared_vs` |
| `glsl.rs:1912` | any other value that folds, or may fold, to `-0.0` in a lane read: `const float z = -0.0;`, `-1.0 * 0.0`, `vec2(-0.0, 1.0).x`: `nz_local_cmp_*`, `nz_prod_vs` |

**(b) Rule.** Copy propagation hands the compare a `load_const -0.0`;
`flt/fge(a, -0.0) -> (a, 0.0)`, `feq(-0.0, a) -> feq(a, 0.0)`,
`fneu(a, -0.0) -> fneu(0.0, a)` (`N/nir_opt_algebraic.py:771-776`) build a **new**
`0.0` for the compare, and another reader keeps `-0.0` (`nz_shared_vs`: the
compare's inline `0x0`, the output lane's FAU word `0x80000000`). A compare of a
variable holding `-0.0` is the same as one of the literal.

Change: `Val::Const` is per use in the NIR, so rewrite where the compare is
**built**: the vertex walk's `AluOp::Feq | Flt | Fle` arms (`nir.rs:3317-3324`)
and the fragment walk's compare arms (`nir_fs.rs:4586-4620`, and `op32`'s
`Fcmp`): an operand lane that is `Val::Const(F32_NEG_ZERO)` becomes
`Val::Const(0)`, with the side convention above (`Fle(a, b)` is `fge(b, a)`,
`glsl.rs:1816`; `feq`/`fne` swap as `neg_zero_compares`' `swap`). In `plus_zero`
return `Ok(None)` instead of the refusal at `:1902` and `:1912` only for a lane
the fold **knows** is `-0.0` (`Lane::K(F32_NEG_ZERO)`); keep the refusals at
`:1841`, `:1895` and for a `may_be_neg0` that is not `K` (a local stored twice,
`-abs(0.0)`: no `Val::Const` exists at the NIR level for those). The sign
survives at the other readers, as in Mesa.

**(c) Tests un-ignored**: `constop_nz_local_cmp_fs`, `constop_nz_local_cmp_vs`,
`constop_nz_prod_vs`, `constop_nz_shared_vs`. (`nz_local_cmp_fs` may meet
`ColourForm` first, section 3; un-ignore only if byte-equal, else repin.)

**(d)** `mali_glmark2_verdicts.txt:61` (terrain `1637`, `NegZeroShared`) moves
to its next refusal or `ok`.

**(e) Risks.** (1) `tests.rs:1177` and `:7930-8058` pin `NegZeroShared`
(`a_shared_negative_zero_turns_each_compare_or_is_refused`,
`a_negative_zero_folded_from_other_values_is_mesa_s_or_refused`,
`a_negated_operand_the_zero_rule_cannot_fold_is_refused`,
`a_loop_carried_negative_zero_is_refused`,
`a_compare_of_a_maybe_constant_with_negative_zero_is_refused`): those whose
operand is a *known* `-0.0` change; the "maybe" and "loop-carried" ones **stay
refused**. Re-read each against its reference first. (2) `fmul(a, ±0.0) -> 0.0`
under `nsz` (`:277-278`) is another rule: do not fold a product's zero sign
through the compare rewrite. (3) VS and FS must give the same words for one
source (`nz_local_cmp_vs` and `_fs`).

### 10.7 Step 6: non-finite and denormal folds (optional)

**(a)** `nir.rs:1998` (operand not `plain`) and `:2071` (result not `plain`),
`plain` at `:800`; the mediump twins `nir_fs.rs:4528`, `:5595`.
`constop_cf_inf_fs` (`3.0e38 * 10.0`) and `constop_cf_denorm_fs`
(`1.0e-30 * 1.0e-15`) refuse at `:2071`.
**(b)** Float controls 0: Mesa keeps IEEE results (section 4): `0x7f800000` for
the product (the FAU word the compare reads) and `0x00000001`, unflushed. Host
`f32` `+ - * /`, `min`, `max` are IEEE and do not flush on x86-64 or aarch64.
Allow any `f32` result of `Fadd`, `Fmul`, `Fmin`, `Fmax`, `Fneg`, `Fabs` and the
compares; keep `Frcp(0)`, `Frsq` of a negative and every `NaN` operand or
result refused (a `NaN` payload is not measured). `fold::fold_float` stays
unchanged (other back ends): do it in `nir.rs`.
**(c)** `constop_cf_inf_fs`, `constop_cf_denorm_fs`. **(d)** none.
**(e)** `tests.rs:1186` is `Frcp(0)`: `Frcp` keeps `plain` on its result. A
denormal reaching `F2f16` gets `Fp16Inexact` (`nir.rs:1980`). `fau.rs` and
`emit.rs` have not carried an infinity or a denormal immediate: the byte test
shows it.

### 10.8 Step 7: H1, the fp16 constant of a moved varying (`Fp16Inexact`)

`constop_mat3sub_vs`; 3 cases. Last, and left to a second session if 1-6 run
long.

**(a)** The sites at the tip: `nir.rs:1980` (a constant `F2f16` not exact; also
`gl_PointSize`, `:3693`), `vec16.rs:476`, and in `nir_fs.rs` `:1946`, `:6753`
(`vectorise`'s `f16`, a moved varying lane's constant), `:7147`, `:7173`,
`:7208`, `:7227`, `:7428`, `:7536`, `:7585`, `:7687`, `:7791`, `:8363`, `:8651`,
`:8809`, `:9030`, `:9787`, `:9807`; `select.rs:77-92` (`f16_rtne`). Which one
`mat3sub_vs` reaches is **not established** here (the pinned text is the
generic `mod.rs:530`); the probe names it.
**(b)** Mesa folds the whole mediump colour **at fp16**: each constant rounded
to half, each add or subtract rounded (`-2^-11`, `0x9000`, is that result, not
the fp32 `-0.2` rounded), and the link moves it into the FS as the FAU words
`0xb8009000`, `0x3c003265` (section 8). Ours folds at fp32 in `alu_sized`,
then `F2f16` of an inexact result refuses. The rule is step 3's at the vertex
stage: for a **mediump** operation (`Module::prec`) round each constant operand
with `f16_rtne`, fold, round the result. The vertex walk has to know an
operation's precision; how it gets it is the lower item's to find, which is
why this step is last. `f16_rtne` `None` (subnormal, overflow) keeps
`Fp16Inexact`; `_mesa_float_to_half` gives a subnormal or infinity (section 7
step 5) but needs a reference first (`tests.rs:1298`, `1.0e-6` in an FS colour,
stays pinned).
**(c)** `constop_mat3sub_vs`. **(d)** none known. **(e)** A varying that is not
constant takes `F2f16` at the store: fold only a constant operand.

### 10.9 Tests by step

| Step | Un-ignored | Repinned (still ignored, next refusal) |
|---|---|---|
| 1 | `ce_floor_fs`, `ce_ceil_fs`, `ce_fract_vec2_fs`, `ce_sign_vec3_fs`, `ce_inversesqrt_vec4_fs`, `ce_mod_vec2_float_fs`, `ce_smoothstep_fs`, `ce_asin_fs`, `struct_param_out_vs`, `loops_while_basic_highp_float_fs`, (`ce_atan_separate_fs` if the bits agree) | `ce_floor_vs` (`IntValue`) |
| 2 | `ce_dot_vec3_fs`, `ce_normalize_vec3_fs` | |
| 3 | `op_abs_mediump_float_fs`, `op_minus_lowp_float_fs`, `op_add_assign_effect_mediump_vec3_fs`, `matrix_preinc_mediump_mat3_fs`, `loops_for_basic_mediump_float_fs` | `op_abs_highp_float_fs` (`MixedPrecision`) |
| 4 | `op_degrees_mediump_float_fs` | |
| 5 | `nz_local_cmp_fs`, `nz_local_cmp_vs`, `nz_prod_vs`, `nz_shared_vs` | |
| 6 | `cf_inf_fs`, `cf_denorm_fs` | |
| 7 | `mat3sub_vs` | |

(All names are `constop_<name>`.) Order: 1, 2, 3, 4, 5, then 6 and 7. Step 5
needs no `Tree` change beyond relaxing two refusals (10.6), so it can move ahead
of 3 and 4 if those meet the `node()` risk of 10.4. Yield (section 7): steps 1-2
about 54 of S1's 83 fragment cases (the 82 vertex ones move to `IntValue`),
steps 3-4 the 125 lowp and mediump S2a-S3 cases, step 5 up to 117.

### 10.10 glmark2 verdicts at risk, all steps

Three lines of `tests/fixtures/mali_glmark2_verdicts.txt` name these refusals:
`:23` bump `487d` and `:27` effect2d `3c3d` (`ConstantFold`), `:61` terrain
`1637` (`NegZeroShared`). By reading only `:61` moves here (step 5); the other
two stop at `nir_fs.rs:4528` and `nir.rs:2005`, which #367's lower items own,
though R4 (step 1) and step 3's `:4528` change touch them. Any program whose
first refusal is a catch-all arm of `nir.rs:2022-2059` may also move: the corpus
run decides, and the fixture moves in the same commit as the lowering.
`tools/mali/corpus-verdicts.txt` and `cases.txt` change only if a corpus verdict
moves. The `tests.rs` pins that name the three errors are in 10.2(e), 10.5(e)
and 10.6(e).

## 11. What landed (lower-constop, at 3497799a)

**Item lower-constop, plan #377.** The spike patches the item was written
for were on the tip already: the constop lowering as `0fd576ea` (steps 1 to
4 of section 10, the one-compare part of step 5, step 6) and the uniarray
one as `74dabf88`. At `3497799a` seven `deqp_constop_*` tests were still
ignored. This item adds step 7 and leaves the rest.

**Step 7 (H1) landed.** `nir.rs`, the vertex walk's generic `IrOp::Alu`
arm: a `+` or `*` of two constant lanes in an operation the front end
classes mediump (`Module::prec_of`) folds through `fold16`, which rounds
each constant to half, does the operation on the halves and rounds the
result. That is lower_precision followed by `nir_opt_constant_folding` at
16 bits. `mat3sub_vs`'s `in0 - in1` and the sum of its columns give x =
`0x9000` (-2^-11), y = `0xb800`, z = `0x3265`. The fp32 fold gave -2.98e-8,
which `vectorise`'s `f16` (`nir_fs.rs:8417`) refused at the relink, and
0.20000002. The link moves the colour into the fragment shader as Mesa's
FAU words `0xb8009000`, `0x3c003265`. When the operands or the result do
not fit a normal fp16 (`fold16` errs), the old fp32 fold stays.
`constop_mat3sub_vs` is byte-equal and un-ignored. pan_shc's SPIR-V path
folds at fp32 (`0xb8000000`, `0x3c003266`), which supports the cause. So
`cases.txt` has no row for it, only a comment: its fragment region is
"equal words, facts differ".

**Left, still ignored** (pins in `REFUSED`, unchanged):

| Test | Stops at | What it needs |
|---|---|---|
| `ce_atan_separate_fs` | `ArithConstant` | R7: our `atan` expansion folds to `0xc016cbd6`, Mesa's GLSL body to `0xc016cbe4` |
| `loops_while_basic_highp_float_fs`, `op_abs_highp_float_fs` | `MixedPrecision` | the highp program's fp32 and fp16 mix (mixprec) |
| `matrix_preinc_mediump_mat3_fs` | `ColourForm` | a packed mat3 varying read across slots: Mesa converts the pairs, `MKVEC.v2i16 r1, r1^.h1, r2.h0` across them, `FADD_IMM.v2f16 #0x3C003C00` |
| `nz_shared_vs` | differs at `vs.position` word 2 | Mesa's `a_position * -0.0` lanes: x is the constant -0.0, y and z share one `CSEL` (`-0.0 : 0.5`), w is `+0.0 : 1.0`, and there is no `FMAX` clamp of `1/w`. Ours selects per lane and keeps the sign rule of section 10.6 |
| `op_add_assign_effect_mediump_vec3_fs` | `FsOperandForm` (`prod(Mk, AddA)`, `nir_fs.rs` `select`) | `in0.zxy + in1.yzx` of two vec4 varyings: Mesa converts xy as a pair and z alone, and makes each sum lane alone (`FADD.v2f16 r1, r1^.h00, r2.h11`, three of them), then `MKVEC.v2i16`. Our `vectorise` pairs the swizzled lanes as `Leaf::Lanes` (the case-78 rule for loads the link keeps whole) and refuses the sum. The fix is to tell that apart from case 78 |

**glmark2 verdicts these steps would move: none.** `mali_glmark2_corpus`
passes, and `MALI_GLMARK2_WRITE=1` leaves
`tests/fixtures/mali_glmark2_verdicts.txt` byte-identical. The constop
refusals glmark2 still meets at the tip are these (found by instrumenting
the sites on the corpus once; nothing of that is committed). They are left
to lower-loops-1, which takes the fixture:

| Fixture line | Shader | Site | Refusal |
|---|---|---|---|
| 15, 19, 21, 23, 25 | shading fs 994f, cel fea0, bump fs d442, 487d, 77c5 | `nir_fs.rs:1429` (`Fs::op`, a mediump `Fmul` of two constants outside a pair with a computed lane: a mediump `normalize` of a constant) | `ConstantFold` |
| 17, 78 | phong fs 8a64, refract fs 3fae | `nir_fs.rs:1433` (`fmul(fneg(a), fneg(b))`) | `ArithConstant` |
| 59 | jellyfish vs 08a2 | `nir.rs:2414` (a constant times a constant product, the vertex walk) | `ArithConstant` |

No remaining `deqp_constop_*` reference stops at one of these sites, so
none of them unblocks a test of this file. The lines section 10.10 named
have moved since it was written. `:61` (terrain fs 1637) now stops at
`Arithmetic`, not `NegZeroShared`; on the way `fold_const16`
(`nir_fs.rs:1053`) declines two folds, and the walk takes another path. `:27` (effect2d 3c3d) stops at the texture look-up rule.
`gm2_arithconst_3/4` (`tests/mali_arith_const.rs`) are byte-equal at the
tip.

## 12. The libm calls of constants (lower-constfold-rest, at 0f179a05)

**Item lower-constfold-rest, plan #377, from spike-constop-nonfinite.**
Three of the item's five families already matched at `0f179a05`: the
fp16 `rcp` folds (`deqp_cfold2_zero_operand_rcp16`, `_const_other_rcp16`,
`_random_mixed_rcp16`) and `deqp_vsconst_fsdiv_highp_mat2`, `_mat3`. The
rest were the transcendental calls of constants in a highp fragment shader.

**Cause.** The GLSL front end of Mesa folds `log2`, `exp2`, `pow`, `exp`,
`log` and `atan` of constant arguments once, with the C library at fp32
(`mesa_fold::fold_glsl`, `docs/notes/mali-libm-fold.md` 1.1). Our front end
expands them first (builtin_call.rs: `pow(x, y)` as `exp2(y * log2(x))`,
`exp(x)` as `exp2(x * LOG2_E)`, `log(x)` as `log2(x) * LN_2`, `atan` as a
polynomial with a sign fix-up) and the fragment walk folded each operation.
That rounds more than once: `pow(1.7, 3.5)` is `0x40ccfc0f` in Mesa,
`0x40ccfc0e` op by op; `atan(2.0)` is `0x3f8db70d`, the polynomial
`0x3f8db716`. Before this item the walk refused the expansion with
`ConstantFold` or `ArithConstant`.

**What landed.** `nir_fs.rs`:

- `libm_call` recognises, per lane, a highp `Flog2` of a constant, an
  `Fexp2` of a constant, of `fmul(y, flog2(x))` (pow) or of
  `fmul(x, LOG2_E)` (exp), and `fmul(flog2(x), LN_2)` (log). The fragment
  walk's ALU arm folds the whole call with `fold_glsl` when every lane is
  such a call of zero or normal constants; a result that is not zero or a
  normal float stays `ConstantFold`.
- In the `atan_sign` arm, when every lane of `x` is a zero or normal
  constant, the lane is `atanf(x)` through `fold_glsl(Libm::Atan, ..)`
  instead of the `iand`/`ior` sign fix-up of the folded polynomial.

**Tests moved.** `tests/mali_deqp_a/mali_deqp_cfold2.rs`:
`const_call_transcendental_log2`, `_pow`, `_atan` are byte-equal and
un-ignored (`MATCHED`). `tests/mali_deqp_a/mali_deqp_arith.rs`:
`constexpr_fexp2_fs_highp` (8 cases of
`shaders.constant_expressions.builtin_functions.exponential.exp2_float_fragment`)
is byte-equal (`LOWERED`). `tests/mali_deqp_d/mali_deqp_newtext.rs`: the pin of
`ftl_struct_in_array_both` moves to "an integer or boolean value"; that
move came with an earlier lowering on the tip, not with this fold.

**glmark2 verdicts: none moved.** `mali_glmark2_corpus` passes against the
corpus of `tools/hostharness/glmark2/run.sh` (glmark2 22c527cb), and
`MALI_GLMARK2_WRITE=1` leaves `tests/fixtures/mali_glmark2_verdicts.txt`
byte-identical.

**Left:**

| Reference | Stops at | What it needs |
|---|---|---|
| `deqp_arith_constexpr_flog2_vs_highp`, `_fexp2_vs_highp` | `Arithmetic` (vertex walk, `nir.rs`) | the vertex walk still refuses `Flog2`/`Fexp2`/`Fpow` of a constant; the same `fold_glsl` per call applies there (plan #367's vertex ARITH or a new item) |
| `deqp_vsconst2` atan of 0.0 (three tests) | `ConstantFold` (the fp16 `rcp(0)` of a mediump `atan`) | `fold_rcp16(±0)` = ±inf, item lower-rcp16-zero |
| `deqp_constop_ce_atan_separate_fs` | `ArithConstant` | byte-equal since section 13. Was: unchanged pin (this item leaves `tests/mali_deqp_constop*.rs` alone). It is the two-argument `atan(-1.0, -1.0)`, whose expansion meets the `ffma` by ±1.0 rule before the fold of this section; an `atan2f` fold of the two constants would apply |

`MaliError::Fp16Inexact`'s doc comment ("an inexact colour ... constant of a
highp shader") and the "inexact fp16 rcp" wording in
`docs/notes/mali-deqp-vsconst.md` and `mali-deqp-cfold2.md` are slightly
stale. The message strings stay as they are because
`mali-family-refusals.txt` pins them.

### 12.1 The fp16 reciprocal of ±0.0 (lower-rcp16-zero)

**Item lower-rcp16-zero, plan #377** (the rcp16 part of lower-constfold-rest,
with spike-res7's patch). `fold_rcp16` (`nir_fs.rs`) refused a zero half
with `ConstantFold`. It now returns the infinity of the zero's sign (the
fp32 bits `0x7f800000` / `0xff800000`), as IEEE half division and Mesa's
`nir_opt_constant_folding` do. The `frcp(0.0)` comes from `atan`'s range
reduction of a constant 0.0 lane in a mediump fragment shader: constop
`random_mixed`, 7 cases at `14e7a742` (`shaders.random.all_features.fragment.40`,
`shaders.random.trigonometric.fragment.{3,10,41,54,56,85}`). Every one of
them now stops at the fragment `atan`, plan #367's fragment ARITH (arith
step 7), and so does `deqp_intrnd_trunc_atan_fs`
(`shaders.random.trigonometric.fragment.31`, whose `int(a)` plan #402
lower-fsint lowered); no glmark2 verdict moves. A consumer
that needs a normal half still refuses the infinity (`f16_exact`), so
`tests/mali_const_rcp16.rs`'s `1.0 / 0.0` stays refused. Mesa keeps the zero
lane vectorised, with the FAU half infinity `7c00` and a run-time `CSEL`, so
the `atan` lowering must not fold that lane away; until it lands none of the
seven is byte-equal. Pins moved: `tests/mali_deqp_b/mali_deqp_constres.rs`
(`cfd_trig_fragment_3`, `cfd_allfeat_fragment_40`) and
`tests/mali_deqp_e/mali_deqp_vsconst2.rs` (`rcp0_atan_zero`, `rcp0_atan_vec4_lanes`) and
`tests/mali_deqp_c/mali_deqp_intrnd.rs` (`trunc_atan_fs`) to the ARITH text.
`tests/mali_deqp_a/mali_deqp_constop_rcp16.rs` byte-compares the three
`deqp_cfold2_*_rcp16` references and pins the six `rcp(0)` references at
ARITH.

## 13. atan2 of constants (lower-constfold-transc, at b0bf7175)

**Item lower-constfold-transc, plan #377** (the transcendental part of the
cancelled lower-constfold-rest). `log2`, `pow` and one-argument `atan` of
constants had already landed with section 12 (f7ac95cf): every
`deqp_cfold2_const_call_transcendental_*` reference was byte-equal at the
tip, so this item did not touch them. The two-argument
`atan(-1.0, -1.0)` of `deqp_constop_ce_atan_separate_fs` was left.

**Cause.** With `|y| == |x|` atan2's tangent is the constant 1.0, so the
polynomial of the inner `atan` begins with `ffma(c, u * u, k)` where `u * u`
is 1.0. The ffma by ±1.0 rule (`nir_fs.rs`, `alu32_lanes`) refused it with
`ArithConstant` before any fold. Had the fold gone through op by op, it would
give 0xc016cbd6, where Mesa's GLSL front end folds the call once to
0xc016cbe4 (`atan2` of the C library, `mesa_fold::fold_glsl(Libm::Atan2,
..)`).

**What landed** (`nir_fs.rs`):

- An `ffma` whose three operands are constants in every lane folds, even when
  one of them is 1.0 or -1.0. A product by ±1.0 is exact, so any rewrite Mesa
  would make gives the same constant.
- `atan2_arc` matches atan2's `arc = ffma(b2f(fle(x, 0.0)), pi/2, a)` (the
  `bcsel(flip, fabs(x), y)` follows the `fle`, builtin_call.rs `atan2`).
  When every lane of `x` and `y` is a zero or normal constant, `arc` is the
  magnitude of `fold_glsl(Atan2, y, x)`, and the select after it puts the
  sign back. If the C result's sign is not the sign of that select's test
  `flt(fmin(y, 1/t), 0.0)`, the case is refused with `ConstantFold`. That is
  only `atan2(-0.0, x > 0)`, where C gives -0.0 and the select gives +0.0. A
  result that is not zero or a normal float is refused with `ConstantFold`
  too.

**Tests moved.** `tests/mali_deqp_a/mali_deqp_constop.rs`: `ce_atan_separate_fs` is
byte-equal, and `REFUSED` is now empty. `tests/mali_deqp_c/mali_deqp_kfold.rs`:
`k4_atan2_vec4_fs`, `k4_reflect_vec3_fs`, `k4_refract_float_fs` and
`k4_refract_vec4_fs` are byte-equal (`LOWERED`). `k4_acos_vec2_fs` is
re-pinned to `ConstantFold`. `tests/mali_deqp_a/mali_deqp_constprod.rs`:
`foldcall_reflect_fs` is byte-equal (`LOWERED`), and `foldcall_acos_fs` is
re-pinned to `ConstantFold`. The two acos references now stop at the fold
of `build_asin`'s expansion; that is not this item's work.

**glmark2 verdicts: none moved.** `mali_glmark2_corpus` passes against the
corpus of `tools/hostharness/glmark2/run.sh` (glmark2 22c527cb, powervr
run). `MALI_GLMARK2_WRITE=1` leaves `tests/fixtures/mali_glmark2_verdicts.txt`
byte-identical.

**Left:** the vertex-shader `deqp_arith_constexpr_flog2_vs_highp` and
`_fexp2_vs_highp`, and constrnd's `log2(35.625)` of a vertex shader. The
vertex walk still refuses these with `Arithmetic` (section 12; plan #367's
vertex ARITH). `deqp_vsconst2`'s mediump atan of 0.0 stops at the fp16
`rcp(0)` fold (lower-rcp16-zero).

## 14. The constant `fdot` (lower-constop-fdot, at aeb05c1e)

**Item lower-constop-fdot, plan #377** (from spike-res6). This is the constop
shape `const_other`. It is the six cases
`shaders.invariance.{highp,mediump,lowp}.common_subexpression_{0,3}`, all Fail
on the board at 14e7a742. constres-lowering calls it CR-1. Each case's second
program writes `v_unrelated = vec4(0.0)` in the vertex shader under an
invariant `gl_Position`. The fragment shader is the same in all six:
`mediump float blue = dot(v_unrelated, vec4(1.0))`. The link propagates the
constant varying, so the dot is a 16-bit `fdot4` of constant lanes. NIR folds
it, and the colour reads the folded 0.0 (Mesa's fragment program is 7 words).
The mediump fragment walk refused it with `ConstantFold`: the all-constant
`Fdot` arm of `walk_nodes` took every such dot for one the front end had
failed to fold.

**What landed:**

- `nir_fs.rs` `fold_fdot16`, used by that arm. It is `nir_opt_constant_folding`
  of the 16-bit `fdot2/3/4`. Each operand is rounded to fp16. The products and
  sums are done in `float` on the halves, in `binop_reduce`'s order
  (nir_opcodes.py:687-698): `(w + z) + (y + x)` for `fdot4`, `(z + y) + x` for
  `fdot3`. The result is rounded once (`round16`). A result that is not finite,
  or out of fp16's normal range, is still refused with `ConstantFold`.
- `nir.rs` `Nir::alu`: the distributive rule `fadd(fmul(a, b), fmul(a, c))`
  (nir_opt_algebraic.py:246, an inexact `~fadd`) is no longer applied while
  `exact_build` holds. These are values an invariant output reads, which Mesa
  keeps exact. Before this, `common_subexpression_3`'s highp vertex shader
  factored `a_input.xxyx * 0.7 + a_input.yxyz * 0.7` into one product. Mesa
  keeps the two products, then their sum.

**References.** `deqp_constres_cdot_cse0_highp` and `_cdot_cse3_mediump`
already existed (plan #387 constres-refs). This item added
`deqp_res_const_other_{cse0_mediump,cse0_lowp,cse3_highp,cse3_lowp}`. Each is
the second program of its case, formatted from VK-GL-CTS 93bca01's
`es2fShaderInvarianceTests.cpp` with that precision's arguments, and drawn with
`tools/mali/deqp_ref.sh --instrument shim`.

**Outcome** (`tests/mali_deqp_a/mali_deqp_constfdot.rs`):

- Both highp pairs are byte-equal (`cse0_highp`, `cse3_highp`).
- The fragment program of all six is byte-equal (`fragment`: each reference's
  fragment shader beside a highp vertex shader that writes the same constant
  varying).
- The four mediump and lowp pairs compile but differ in `vs.position` only
  (`VERTEX_DIFFERS`, pinned by `outcomes_pinned`). Mesa's lower_precision
  builds those vertex shaders at 16 bits (`V2F32_TO_V2F16` of the attribute,
  then `FMA.v2f16`), while the vertex walk builds them at fp32. That is the
  mediump vertex precision work (M3), not this shape.

`tests/mali_deqp_b/mali_deqp_constres.rs` follows: `cdot_cse0_highp` moves to `LOWERED`
and `cdot_cse3_mediump` to `DIFFERS`, for the same vertex reason.

**glmark2 verdicts:** see the item's report. `mali_glmark2_corpus` was run
with the fixture as it stands.

## 15. log2 and exp2 of constants in the vertex walk (lower-vs-constfold-transc, at f1f8bc63)

**Item lower-vs-constfold-transc, plan #377** (from spike-vs-constfold-transc).
This lowers what sections 12 and 13 left: the vertex walk (`nir.rs`) refused
a constant `log2`, `exp2` or `pow` with `Arithmetic`, because its fold of
constant lanes only takes what `fold::fold_float` makes exactly. Those
sections called it "plan #367's vertex ARITH", which was wrong: it is the
same per-call libm fold as the fragment walk's, not an arithmetic form.

**What landed.** `nir_fs::libm_call` is `pub(super)`. The vertex walk calls
it with `w.vals` and the lane in an arm after the `Udiv | Umod | Umin | Umax`
arm and before the `fold_float` catch-all. When every operand of the lane is
a constant and the operation is one of the front end's libm calls (`log2`,
`exp2`, `pow` as `exp2(log2(x) * y)`, `exp`, `log`), the lane is
`mesa_fold::fold_glsl` of the call. A result that is not zero or a normal
float is refused with `ConstantFold`, as in the fragment walk.

**Tests moved.** `tests/mali_deqp_a/mali_deqp_arith.rs`: `constexpr_flog2_vs_highp` and
`constexpr_fexp2_vs_highp` are byte-equal (`LOWERED`). In
`tests/mali_deqp_b/mali_deqp_constrnd.rs`, `sqrt_zero_vs` folds its `log2(35.625)` and
compiles, but it still differs. It moves from the `Arithmetic` pin to
`DIFFERS`. Mesa rewrites its `sqrt(exp2(a))` into `exp2(0.5 * a)` and folds
the constants, so it has no `FRSQ.f32` and no `FRCP.f32`. In Mesa's `FMA`
the constant operand comes first. That rewrite is a separate item.

**glmark2 verdicts: none moved.** `mali_glmark2_corpus` passes against a
corpus from `tools/hostharness/glmark2/run.sh` (glmark2 22c527cb, powervr
run). `MALI_GLMARK2_WRITE=1` leaves `tests/fixtures/mali_glmark2_verdicts.txt`
byte-identical.

## 16. `sqrt(exp2(a))` as `exp2(0.5 * a)` in the vertex walk (lower-constrnd-sqrtzero)

**Item lower-constrnd-sqrtzero, plan #377** (from spike-constrnd-sqrtzero).
This is the rewrite that section 15 left. Mesa's `nir_opt_algebraic.py` turns
`('fsqrt', ('fexp2', a))` into `('fexp2', ('fmul', 0.5, a))`. The vertex walk
(`nir.rs`, the `AluOp::Fsqrt` arms) now has an arm for an `fsqrt` whose
operand is an `Fexp2`, placed after the arm for a constant operand. If the
exponent is an `Fmul` of a constant `k` and a non-constant `b` (for `exp`,
that is `a * log2 e`), and `k / 2` is a normal float that doubles back to `k`
exactly, the half folds into the constant. The result is
`exp2(Fmul(k / 2, b))`, the constant operand first, as in Mesa's `FMA`. Any
other exponent becomes `exp2(Fmul(0.5, a))`. Either way the shader has one
`FEXP.f32` and no `FRSQ`/`FRCP` pair.

**Tests moved.** `tests/mali_deqp_b/mali_deqp_constrnd.rs`: `sqrt_zero_vs`
(`exponential.vertex.99`) is byte-equal. Its `#[ignore]` and its `DIFFERS`
entry are gone. Every `tests/mali_deqp_*.rs` and `mali_glmark2_corpus` pass.

**glmark2 verdicts: none moved.** `mali_glmark2_corpus` passes against a
corpus from `tools/hostharness/glmark2/run.sh` (glmark2 22c527cb, powervr
run). `MALI_GLMARK2_WRITE=1` leaves `tests/fixtures/mali_glmark2_verdicts.txt`
byte-identical.

**Not covered.** No reference checks the general branch (`fmul(0.5, a)`).
The arm also ignores `medium` and `vs.medium_build`, so a mediump vertex
`sqrt(exp(...))` that Mesa computes at 16 bits would take this fp32 form.
The fragment walk has no such rewrite. If a fragment reference needs it, it
belongs beside the `exp`/`log` handling in `nir_fs.rs`.

## 17. A scalar mediump chain at 16 bits in the vertex walk (spike-vsconst-algrule)

**Item spike-vsconst-algrule, plan #377.** The `shaders.indexing` loops
halve a scalar mediump local again and again: `coords = coords * 0.5`,
with `mediump float coords = float(a_coords)`. Once the loop is unrolled,
every pass after the first is a constant times a product with a constant.
`Nir::alu`'s fold of that (nir_opt_algebraic.py:2406) refused it, because
the shader has a mediump tree (`Nir::medium_build`). The fp32 fold would
also be wrong: Mesa narrows the local's tree first (lower_precision), so it
folds the two constants at fp16 and puts the folded one first.

**What landed (`src/shaderc/online/mali/nir.rs`).**

- `vs_chain16_ok` sets `Nir::chain16` once per vertex shader. It is true
  when the shader stores into a scalar mediump local its own value times a
  constant.
- In such a shader, a walk arm before `vs_fmul16_input` takes each scalar
  mediump `fmul` and `fadd` whose operands are constants fp16 can hold,
  16-bit lanes, the `f2f32` of one (an array element widened at its store)
  or a 32-bit attribute lane through a mediump source
  (`vs_chain16_operands`). `vs_chain16` computes it at 16 bits:
  - The attribute lane is narrowed alone (`SCALAR_F2F16`), so the load
    stays one lane (`LD_ATTR_IMM.f32`, `FADD.f32 r0.h0, r0^, 0x0.neg`).
  - `fadd(a, 0.0)` and `fmul(a, 1.0)` are `a`, as it was read.
  - A constant times a one-lane fp16 product with a constant is one
    product, `fold16` of the two constants first: the passes give `x *
    0.5`, `0.25 * x`, `0.125 * x`. An invariant output's exact product
    keeps both factors.
- In these shaders only, `dce` runs before `fuse`. The dead fp32 and
  widened nodes would otherwise count as uses and keep the products from
  fusing into the sums (`FMA.v2f16 r1, r0.h00, 0x38000000.h11, r0.h00`).
- `vectorize_cprod16` runs after the late `dce`, in these shaders only. Two
  one-lane fp16 products of one value by constants that nothing fused
  become one two-lane product where the later one stood, as
  `nir_opt_vectorize` does. The constants go in one word in lane order.
- The `Nir::alu` guard, the pair refusal in `vs_alu16` and the fp32-path
  refusal are unchanged. Every shader without the chain keeps its walk.

**References moved (HOST-ONLY; every `tests/mali_*.rs` run under
host-test,gpu-mali,shaderc-online,no-shader-table, and these are all it
moves):**

| Reference | Before | Now |
|---|---|---|
| `deqp_vscprod_idx_tmp_float_static` | constant product | byte-equal (`LOWERED`) |
| `deqp_vsconst_mixloop_tmp_array` | constant product | byte-equal (`MATCHED`) |
| `deqp_vsconst_mixloop_varying_array` | constant product | byte-equal (`MATCHED`) |
| `deqp_idxloc_vs_var_float_dl_s` | constant product | byte-equal (`MATCHED`); `var[2]` and `var[3]` are one `FMA.v2f16 r0, u5.w1, r0^.h00, 0x0.neg`, u5.w1 = 0x30003400 (`vectorize_cprod16`) |
| `deqp_vsconst_dynloop_tmp_array` | constant product | compiles, differs (`DIFFERS`): we keep the read loop to `ui_four`, which Mesa unrolls by the trip count it guesses from `arr[4]` (40 words against 34) |
| `deqp_vsconst_dynloop_varying_array` | constant product | refused in its fragment shader's loop over the four varyings (the fragment arithmetic text) |
| `deqp_loops_vs_idx_dyn` | constant product | byte-equal (its `#[ignore]` and `REFUSALS` entry gone); its constant-bound twin compiles to the same words |
| `deqp_nonfin_tmp_float_static_dynread` | constant product | compiles, differs (`DIFFERS`): the dynamic read loop is kept, so neither Mesa's NaN element `7e007e00` nor its `MUX.v2i16` is there |
| `deqp_nonfin_varying_float_static_dynread` | constant product | refused in its fragment shader (the fragment arithmetic text, `NEXT`) |

`deqp_vsconst_dynloop_matrix_subscript`, `_mixloop_vector_subscript` and
the vector `deqp_vscprod_idx_*` references keep the constant-product text:
their chains are vectors (`coords.yzwx * 0.5`, vec2 to vec4), which
`vs_alu16`'s pair path still refuses.

**glmark2 verdicts: none moved.** `mali_glmark2_corpus` passes against a
corpus from `tools/hostharness/glmark2/run.sh` (glmark2 22c527cb, powervr
run). `MALI_GLMARK2_WRITE=1` leaves `tests/fixtures/mali_glmark2_verdicts.txt`
byte-identical. `tools/mali/corpus-verdicts.txt` is unchanged (the lib's
`the_corpus_verdicts_are_pinned` passes).

**Still open.**

- Vector chains: the same fold in `vs_alu16`'s pair path, for the other
  `deqp_vscprod_idx_*` references, `rnd_expr24` and `rnd_sconv4`. Per
  `docs/notes/mali-vscprod-lowering.md` section 5a they also differ in how
  `coords` is narrowed and in the element stores.
- The never-read last product of the swizzled vector chains
  (`dynloop_matrix_subscript`, `mixloop_vector_subscript`, vscprod
  `idx_matrix_mat2_static`).
- A read loop to a uniform bound unrolled by the guessed trip count
  (`ICMP_OR.s32.lt` + `MUX.v2i16`, an unwritten element as fp16 `0x7e00`),
  for `dynloop_tmp_array`, `dynloop_matrix_subscript`,
  `deqp_nonfin_tmp_float_static_dynread` and the fragment shaders of
  `dynloop_varying_array` and `deqp_nonfin_varying_float_static_dynread`. Once it is unrolled,
  `dynloop_tmp_array`'s products should fuse into the sums. Today its
  `0.25` and `0.125` products are joined into one word only because
  nothing fuses them: ours has `30003400` where Mesa has `30003000`.
  Re-check its FAU words then.

## 18. The vertex half of `sqrt(exp2(a))`'s general branch (lower-constrnd-sqrtgen-vs)

**Item lower-constrnd-sqrtgen-vs, plan #377** (from spike-constrnd-sqrtgen).
`deqp_constrnd_sqrtexp2_gen` (`v_color = vec4(sqrt(exp2(c)), sqrt(exp2(u)), c,
u)`) differed in `vs.varying` by the order of two instructions: Mesa has the
`MOV.i32 r1, u6.w0` (the FAU repair of `FMA_RSCALE`'s scale 24) before the
`FMA` of `0.5 * c`, and `.wait0` on that move instead of on `LD_ATTR_IMM`; we
had them the other way round (27 words against 29). The pre-RA scheduler is
the same; its input differs. Mesa's `MOV` of the lone uniform `u` for the
store (a FAU word cannot be a staging source) stands where the load is read
first, not at the store. `select.rs` now makes that move at the load for a
live one-lane 32-bit uniform in a single-block vertex program with no other
uniform load within 4 dwords (`lone_uniform`, approximating
`nir_opt_load_store_vectorize`); the store reads it. A program with control
flow keeps the move at the store.

**Tests.** `constrnd_sqrtexp2_gen_vs` checks both vertex programs and the
secondary offset byte-equal. `constrnd_sqrtexp2_gen` stays ignored (and is
now in `DIFFERS`): its fragment shader still narrows the varying word by word,
where Mesa narrows adjacent pairs (`V2F32_TO_V2F16`); that is
lower-constrnd-sqrtgen-fs (`nir_fs.rs`).
