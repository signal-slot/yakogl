<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): FS-FR6's undrawn cases and FS-FR4, Mesa references and ordered steps

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #387, item `fr6u-refs`. **HOST-ONLY**: Mesa 26.2.1 references and a design.
No compiler change, nothing run on a board. Four references
(`tools/mali/testdata/deqp_fr6u_*`) are pinned by `tests/mali_deqp_b/mali_deqp_fr6u.rs`.
Schedule rows: `mali-lowering-schedule.md` 5.6a (FS-FR6, FS-FR4) and train 5d.
`mali-fsintres-lowering.md` (section 2 forms E and I, section 5 steps 4 and 6) is
not edited here; train 5c owns it.

Citations: ours is `<file>:<line>` under `src/shaderc/online/mali/` at the tip
`758a4bb0a`. Mesa's words are the `text` of each reference's own `.expect.json`.

## 0. Summary

1. **FS-FR6's undrawn cases are three cases, not a family.** The schedule row
   says "the two `struct.*nested_struct_array_dynamic_index` and
   `trigonometric.fragment.70`, undrawn, one case each". All three are drawn now.
   At the tip each stops at the text "arithmetic other than +, -, * ..." (not at
   "an integer or boolean value", the text they had on 2026-11-24): the integer
   work of the earlier trains is behind them, and a different step is in front.
2. **FS-FR4 needs no compiler step.** Of its 9 cases (form E of
   `mali-fsintres-lowering.md`) all 9 compile at the tip (host measure, section 3).
   The only thing the row lacked was the reference of
   `random.conditionals.fragment.70`. It is drawn
   (`deqp_fr6u_cond_frag70`, 7 words) and **byte-equal today**. FS-FR4's
   "not ready" is therefore over, and the row should become "done".
3. **The two struct cases are two different Mesa shapes** (section 2): the
   `uniform` one is a dynamic-offset uniform-buffer read (`LD_PKA`, 87 words); the
   `local` one is a 140-byte local struct array in thread-local scratch
   (`STORE`/`LOAD ... thread_local_pointer`, branch ladders, 247 words). Neither
   is form A (the `MUX` index ladder) of FS-FR1.
4. **G310 equals G610** for all four (`tools/mali/g310_check.sh 'deqp_fr6u_*'`:
   4 identical).

## 1. The four references

Each pair is the program dEQP-GLES2 (VK-GL-CTS `93bca01`) writes, verbatim from
the `.qpa` of `tools/mali/deqp-host-measure.sh --cases` at `758a4bb0a` (the
iMX95 slices of `e63ab28e` as `--slice`). Each was drawn with
`tools/mali/deqp_ref.sh --instrument shim` (G610 drm-shim, `--uniform-values`);
`.nir.sha` from `tools/mali/nir_refs.sh`.

| Ref (`deqp_fr6u_*`) | dEQP case (`dEQP-GLES2.functional.shaders.`) | fs words | At the tip |
|---|---|--:|---|
| `cond_frag70` | `random.conditionals.fragment.70` | 7 | **byte-equal** (`LOWERED`) |
| `trig_frag70` | `random.trigonometric.fragment.70` | 7 | refused, arithmetic (`nir_fs.rs:9210`) |
| `struct_unif_nsa_dyn` | `struct.uniform.nested_struct_array_dynamic_index_fragment` | 87 | refused, arithmetic (`nir_fs.rs:9176`) |
| `struct_local_nsa_dyn` | `struct.local.nested_struct_array_dynamic_index_fragment` | 247 | refused, arithmetic (`nir_fs.rs:9176`) |

The refusal sites were found with a temporary `eprintln!` on every
`MaliError::Arithmetic` of `nir_fs.rs`, `nir.rs` and `glsl.rs` (removed again,
the tree is unchanged). Pinned: `refusals_pinned` holds the whole text.

## 2. Mesa's words and what each needs

### 2.1 `trig_frag70` (FS-FR6, 1 case): a `sin` of constants that NIR folds

The shader ends `gl_FragColor = sin(gl_FragColor)` after `gl_FragColor =
vec4(bvec4(c, a, b, 1).t, bool(bool(b)), a + float(1.5), bool(false))` with
`a = float(7) - d` (`d = 7.0`), `b = bool(0)` and `.t` the second lane. The colour
is `sin(vec4(0, 0, 1.5, 0))` of mediump values. The mediump constants are folded in
NIR (`a` is a variable, so the GLSL front end does not fold it). Mesa's whole
program is 7 words: `ATEST 0x0`, `MOV r0, 0x0` (lanes x, y), `MOV r1, u2.w0`
(`0x00003bfb`: z = fp16 `sin(1.5)` = 0.9976, w = 0), `BLEND`. No `sin` kernel.

Ours reaches `sin` with a lane that is a computed value (`alu_of(x).is_some()`,
`nir_fs.rs:9205-9211`: the arm takes only a uniform's component, or a varying's
lane) and returns `Arithmetic`. The step is a constant fold **before** that arm:
fold `fadd(lane, constant)` chains that are constants (here `a` and `1.5`), then
`fsin` of a constant through `mesa_fold` at fp16 (`mali-libm-fold.md` 1.2, the
NIR folder: half to float, `sinf`, back to half), so the colour is a constant. It
belongs with CF1/K4 (`mali-kfold-lowering.md`, the one fold helper); it is not
a new kernel. Forecast: 1 case; any other fragment `sin`/`cos` of folded constants
in a random shader is the same shape (not counted).

### 2.2 `struct_unif_nsa_dyn` (FS-FR6, 1 case): dynamic offsets into a uniform struct array

`uniform S s[2]` (`S { float a; T b[3]; int c; }`, `T { float a; vec2 b[2]; }`),
read at `uniform int` indices (`s[0].b[ui_one].b[ui_one-1].x` ...). Mesa does not
push the struct; each read is an address: `IMUL.i32 rA, u2.w1, 0x7060504.b1`
(the index times a stride, the strides are byte lanes of constant words),
`IADD.s32` of the parts, `LSHIFT_OR.i32 rA, rA^, 0x3020100.b22, 0x0` (the final
`<< 2`), `IADD_IMM.i32 rA, rA^, #off`, then **`LD_PKA.i32.unsigned.slotN.waitN @rA,
rA^, 0x0`**, `FADD.f32 rA.h0, rA^, 0x0.neg` (f32 to fp16) and fp16 `FADD.v2f16` /
`FMA.v2f16` for the arithmetic. The `float(s[..].c)` read is `S32_TO_F32` of an
`LD_PKA` word. 87 words, one slot cycle 0, 1, 2 over the loads.

Ours: `bir.rs:654-664` has `Op::LdPka` (the `case108_uniidx` index read, `half`
form, `mali-ubo-rows.md`); the fragment walk reaches its dynamic read of a struct
array element as a `bcsel` ladder and gives up at `nir_fs.rs:9176` (the last arm
of the `Bcsel` handling). The step: a dynamic-offset uniform read of a mediump
struct array as `IMUL` + `IADD` + `LSHIFT_OR` + `IADD_IMM` + `LD_PKA.i32`, per
Mesa's order, with the byte-offset constants as Mesa's (`0x3020100.bK` and the
stride words). The uniform words must be the buffer's, not the FAU's (cf.
`mali-ubo-rows.md`: a program with an indexed struct needs the buffer's
descriptor). Reference: `struct_unif_nsa_dyn`; no other reference of this shape
exists (`deqp_vsunif3_struct_arr_dynidx` and `deqp_t3gap_vsunif_nested_struct_array_dynidx`
are the vertex siblings; their words come from the vertex walk).

### 2.3 `struct_local_nsa_dyn` (FS-FR6, 1 case): a 140-byte local array in scratch

The same reads from a local `S s[2]`, filled by 22 static writes first. Mesa 26.2.1
does not index-tree an array this size (`mali-indexed-locals.md` 1: trees are for
arrays of up to 8 elements): `nir_lower_vars_to_scratch`. 247 words, work register
count 32:

- the writes: 25 `STORE.i32.force` / `STORE.i64.force` (`@r0:r1`) at
  `thread_local_pointer.w0, offset:<byte>` (offsets 0..132), with `F16_TO_F32` for
  the uniform floats and `MOV.i32` pairs for the `vec2` lanes;
- reads at a dynamic index of the top level: a **branch ladder**: `ICMP_OR.s32.lt.m1`
  of the index against `0x1000000.b3` / `0x3020100.b2`, `BRANCHZ.eq.reconverge`
  and `LOAD.i32.force.unsigned ... thread_local_pointer.w0, offset:N` per leaf
  (41 `LOAD`, 58 `BRANCHZ`, 22 `ICMP_OR`);
- the deeper reads (two levels of dynamic index): an address, `IMUL`, `IADD`,
  `IADD.u32 r, thread_local_pointer.w0, r^`, `MOV r7, thread_local_pointer.w1` and
  `LOAD.i32.force.unsigned @r2, [r6:r7], offset:0`;
- the colour: `FADD.f32 .neg` conversions and `FMA.v2f16`, as in 2.2.

Ours has `StoreI32`/`StoreI16` (`bir.rs:797`) and the local-array notes
(`mali-local-arrays.md`, `mali-deqp-idxloc.md` F5: 40-element scratch), but no
dynamic read of a struct-array scratch with branches: the walk's `bcsel` ladder
(the "tree" model) is its only dynamic read. This is the largest step and the
only one of the three that is not a fold: the **scratch build** with branches. One
case. It may be left out of the first train: it needs the idxloc F5 scratch
(thread-local pointer, stores at constant offsets, `LOAD [ptr:w1]`) and control-flow
branches in the fragment walk (CT-2/CT-3 of the schedule).

### 2.4 `cond_frag70` (FS-FR4, form E, 1 case): nothing left

The colour is the folded `vec4(9.25, 5, 2, 3) + n + m` of the `else` side (the
condition and the ints are dead or folded): 7 words,
`ATEST 0x3F800000` (alpha 1), `MOV r0, u2.w0`, `MOV r1, u2.w1` (the folded colour's
fp16 pairs in the FAU, `0x38003a00` and `0x3c003800`). Ours compiles it byte-equal (cf-dead of
train 4, plus the intval trains).

## 3. FS-FR4: what it lacked

The schedule's text: "intval-rest's step for `deqp_intval_reslib_int_vs` (nothing
new; draw `random.conditionals.fragment.70` first)". At the tip:

- all nine form-E cases compile (`deqp-host-measure.sh --cases`: the five
  `shaders.constants.int_{0..4}_vertex`, `constant_expressions.trivial.int_vertex`,
  `constant_expressions.operators.math_{int,ivec}_vertex` and
  `random.conditionals.fragment.70`: 9 of 9 with no host refusal). Eight share one
  fragment source, which is `deqp_intval_reslib_int_vs.frag`; the ninth is
  `cond_frag70`.
- `deqp_intval_reslib_int_vs` and `deqp_intval3_reslib_const_int_vs` are in
  `LOWERED` of `tests/mali_deqp_c/mali_deqp_intval.rs` and `tests/mali_deqp_c/mali_deqp_intval3.rs`;
  `cond_frag70` is now in `LOWERED` of `tests/mali_deqp_b/mali_deqp_fr6u.rs`.
- the vertex words of the eight `*_vertex` cases are **not** each pinned: the
  compile outcome is measured, and the fragment words are those of the two pinned
  references; a byte-compare of each vertex shader would need eight more drawings
  (not done; they are int constants folded by the front end and no refusal sits
  there).
- the name "FR4" is also the name of fsunires step FR4 (`tests/mali_deqp_c/mali_deqp_fsunires.rs`,
  `nir_fs.rs:12375`); they are unrelated steps. FS-FR4 here is only the
  fsintres form E.

So FS-FR4 lacks no compiler work and no reference. **Not ready** was the missing
reference; with it drawn the row is closed. (An item that rewrites the schedule
may drop FS-FR4 from train 5d: it is 0 cases of work.)

## 4. Ordered steps

1. **FS-FR6a: fold the constant chain under `sin` (`trig_frag70`, 1 case).**
   Before the `Fsin/Fcos/Flog2` arm of `nir_fs.rs:9195-9211`, fold computed lanes
   that are constants of an fp16 `fadd`/`fmul` chain, and fold the built-in with
   `mesa_fold` (the one helper of `mali-libm-fold.md`). Moves `trig_frag70` from
   `REFUSED` to `LOWERED`. Depends on the fold helper's first caller (K4/K2 of
   train 4 or VP-VC2, schedule FC-R5). Smallest and ready.
2. **FS-FR6b: dynamic-offset uniform-buffer read of a struct array
   (`struct_unif_nsa_dyn`, 1 case).** `IMUL`/`IADD`/`LSHIFT_OR`/`IADD_IMM` +
   `LD_PKA.i32` (2.2). Shares the `LdPka` op and the uniform-buffer descriptor with
   the vertex dynamic-uniform steps (`mali-vsunif-lowering.md`, `mali-ubo-rows.md`);
   after them.
3. **FS-FR6c: scratch struct array with branches (`struct_local_nsa_dyn`, 1 case).**
   Last: it needs the scratch build of `mali-deqp-idxloc.md` F5 and branches in
   the fragment walk, and it is one case.

Sum: 3 cases for FS-FR6's undrawn part; FS-FR4: 0.

Each step moves its reference from `REFUSED` to `LOWERED` in
`tests/mali_deqp_b/mali_deqp_fr6u.rs` in the same commit and drops its `#[ignore]`.

## 5. Reproducing

```sh
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b -- mali_deqp_fr6u::
tools/mali/deqp_ref.sh tools/mali/testdata/deqp_fr6u_<shape>.vert \
    tools/mali/testdata/deqp_fr6u_<shape>.frag "$TMPDIR/deqp_fr6u_<shape>" --instrument shim
tools/mali/g310_check.sh 'deqp_fr6u_*'
```

The measure: `tools/mali/deqp-host-measure.sh --cases <file with the case names>
--slice tools/cts/log/2026-11-24-imx95-gles2-S3b-e63ab28e ...`; the sources are in
`programs/<hash>.vert|.frag` of its output.
