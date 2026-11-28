<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): what is still `Defect(IrIndex)` in dEQP-GLES2, six root causes, the fix site of each, and the `deqp_irdef` references

**HOST-ONLY.** Plan #387 item `irdefect-design` (issue #7). No compiler
change. It adds the references `tools/mali/testdata/deqp_irdef_*`,
`tests/mali_deqp_irdef.rs` and this note. The tip is **`7183f671`**.

The text is `Valhall back end defect: an invariant of the pipeline did not
hold (IrIndex)` (`MaliError::Defect(Defect::IrIndex)`,
`src/shaderc/online/mali/mod.rs`): the back end looked up a value an earlier
pass should have made.

**How this note names a place in the code.** A fix site is a file, a function
and one line of that function quoted whole. It carries no line number: the
trains change `src/shaderc/online/mali/` every day, and a number is wrong
after the next commit. `grep -n -F '<the quoted line>' <file>` finds the
place. Every quoted line was checked at `7183f671` to be in the named
function.

Earlier notes hold part of this and are not repeated: `mali-deqp-irindex.md`
(section 5, causes 5.1 to 5.8), `mali-deqp-irindex23.md`,
`mali-deqp-irindex4.md` (shapes U1 and U2) and `mali-highpfs-lowering.md`
(steps M4 and L3). Section 6 says which of their statements this note
confirms, narrows or corrects.

## 1. Method

- **Board lines.** The plan counts 207 `Defect(IrIndex)` lines in the Verdin
  iMX95 run "at main `a3d8d2de`". The slices in the tree are that run's, and
  their images say `e63ab28e`
  (`tools/cts/log/2026-11-2{4,5}-imx95-gles2-*-e63ab28e/refusals.tsv`). They
  hold **216** cases with the text (206 fragment compiles, 10 through a
  program link). This note counts those 216.
- **Host measure.** `deqp-gles2` of VK-GL-CTS `93bca018` against the Mali
  pair on the Linux OSAL:

  ```sh
  tools/mali/deqp-host-measure.sh --out <dir> --jobs 4 --chunk 100 \
      --slice tools/cts/log/2026-11-24-imx95-gles2-S1a-e63ab28e ... (the six slices)
  ```

  It ran the 5,677 refused cases of the six slices. Only a compile or link
  outcome and its info log are real; no render verdict is.
- **Site.** On a scratch copy of the tip, not committed, `Defect::IrIndex`
  carried the `file!()` and `line!()` of its construction, so the final
  error named its own site (a site that is built eagerly, or printed and
  caught on the way, cannot be mistaken for it). A backtrace at that site
  gave the callers, and prints at the site gave the values quoted below.
- **Candidate fix.** For each root cause the smallest change that removes
  the defect was made on the scratch copy, and all 49 cases and the
  references were compiled again. That gives the column "after the fix".
  The candidates were run against these cases and references only, not
  against the rest of `tests/`. They are a measurement of what lies behind
  the defect, not a reviewed change.
- **References.** Mesa 26.2.1's drm-shim, built with
  `tools/mali/drm_shim_ref.sh build` into `$CONNECTED_DEPS_DIR/mesa-shim`.
  Each pair is verbatim from the measure's `.qpa`
  (`<dir>/src/<case>.{vert,frag}`), drawn with
  `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_irdef_<shape> --instrument shim`,
  the `.nir.sha` with `tools/mali/nir_refs.sh 'deqp_irdef_*'`. The same two
  commands reproduce `deqp_irindex4_u2_not_bvec3.expect.json` and the
  `.nir.sha` of `deqp_irindex4_u2_*` byte for byte, which checks the
  instrument. The G310 needs no reference of its own
  (`mali-g310-vs-g610.md`).

## 2. Where the 216 board cases are at the tip

| At `7183f671` (HOST-ONLY) | Cases | Which |
|---|--:|---|
| no refusal on the host | 160 | `shaders.swizzles.vector_swizzles` 108, `conversions.vector_to_scalar` 12, `conversions.vector_to_vector` 9, `constant_expressions.builtin_functions.trigonometry` 8, `conversions.vector_combine` 4, `conversions.matrix_combine` 4, `matrix.{add,sub}` 6, `matrix.{add,sub}_assign` 2, `preprocessor` 4, `functions.datatypes` 2, `state_query.shader` 1 |
| a refusal by name | 14 | "a shape Mesa's algebraic rules rewrite without a reference" 7 (`matrix.mul.{dynamic_{lowp,mediump}_mat{3,4},uniform_{highp,mediump,lowp}_mat3}_float_fragment`); "mixes highp and mediump or lowp float values" 7 (`operator.float_compare.*.highp_vec3_fragment` 5, `binary_operator.equal.highp_vec3_fragment`, `loops.for_uniform_iterations.basic_highp_float_fragment`) |
| still `Defect(IrIndex)` | 42 | section 3 |

Seven more cases meet `Defect(IrIndex)` at the tip and did not on the board,
where an earlier refusal stopped them:

| Case | Board text at `e63ab28e` | Root cause |
|---|---|---|
| `shaders.matrix.div.dynamic_{lowp,mediump}_mat4_mat4_fragment`, `matrix.div_assign.dynamic_{lowp,mediump}_mat4_fragment` (4) | "arithmetic other than +, -, * ..." | R1 |
| `shaders.discard.static_loop_texture`, `shaders.discard.function_static_loop_texture` (2) | "a texture coordinate other than a vec2 varying read whole ..." | R5 |
| `uniform_api.random.99` (1) | "a uniform array is not lowered yet" (vertex shader) | R6 |

So **49 must-pass cases have `Defect(IrIndex)` as their first refusal at the
tip**: 48 in the fragment shader, 1 in the vertex shader.

## 3. The six root causes

| | Root cause | Cases | Where the defect is raised | Fix site (file, function) | After the candidate fix |
|---|---|--:|---|---|---|
| R1 | the colour tree pairs a lane the colour reads with one it does not | 24 | `index`, from `split_lanes` (20) or from a guard of `vectorise` (4) | `nir_fs.rs`, `lane_tree` | 24 refused by name: "a fragment shader operand of a form or in a place no reference draws" |
| R2 | the load placement counts one source of a two-lane `F2f16` | 18 | `src32`, read from `select_highp` | `nir_fs.rs`, `move_loads` and two scans of `select_highp` | 15 compile with other words than Mesa's; 3 refused by name: "two varying lanes of equal value" |
| R3 | the colour keeps the lanes it had before `vectorize16` | 2 | `src32`, read from `select_highp` | `nir_fs.rs`, `select_highp` | 2 byte-equal to Mesa |
| R4 | `op` makes no value for an `IntWide` operand | 2 | `operand`, from `op` | `nir_fs.rs`, `op` | 2 compile with other words than Mesa's |
| R5 | a look-up of an unrolled loop pass is placed before its computed coordinate | 2 | `operand`, from `select` | `nir_fs.rs`, `select` | 2 refused by name: "a texture coordinate other than a vec2 varying read whole or two constants" |
| R6 | a product of compare results loses its value when its chain has no model | 1 | `vs_variant` (`select.rs`) | `nir.rs`, `vs_chain_step` | 1 compiles with other words than Mesa's |
| | **Total** | **49** | | | 2 byte-equal, 18 other words, 29 refused by name |

All files are under `src/shaderc/online/mali/`.

### R1: the colour tree pairs a lane the colour reads with one it does not (24)

- **Shape.** dEQP's mat4 column sum
  `vec4(res[0].xyz + res[1].yzw + res[2].zwx + res[3].wxy, 1.0)` of
  `res = v_mat4 OP x` at mediump or lowp, where `OP x` is `+`, `-`, `/` a
  uniform matrix or a float, `+=`, `-=`, `/=`, `++` or `--`. Each column is
  read at three lanes, so one lane of each column is read nowhere.
- **Measured.** `index` finds no `lane_of` entry:
  `loc=1 c=0 lane_of=[None, Some((1, 1)), Some((1, 2)), Some((1, 3))]` for
  `add.dynamic_mediump_mat4_mat4` (column 1 is read at `yzw`), and
  `loc=2 c=1` for `div.dynamic_mediump_mat4_mat4` (column 2 is read at
  `zwx`). The varying layout gives `lane_of` to the lanes that reach a root
  and to no other.
- **Why.** `lane_tree` takes lane `v` as a half of its vector operation's
  aligned pair (`Fs::pair_lane`, `pair_node`) whenever the pair is inside
  the operation's width. It does not ask whether the pair's other lane is
  read. `pair_lane` only drops the unread lanes at the end of the vector,
  and here the unread lane is in the middle or first. The pair's unread
  operand lane then reaches `index` by two ways:
  - a sum (20 cases): `split_sum` calls `split_lanes`, whose line

    ```rust
    let ((k, i), (e, j)) = (index(f, v, i)?, index(f, w, j)?);
    ```

    returns the defect where the question "are these two lanes split" has
    an answer;
  - a product (4 cases; a `/` by a uniform is `m * rcp(u)`): `pair_node`
    calls `vectorise`, whose guard

    ```rust
    (Some((v, i)), Some((w, j)), ..) if index(f, v, i)?.0 == index(f, w, j)?.0 => {
    ```

    returns it where the arm should not apply.

  Making only `split_lanes` answer `Ok(false)` moves all 20 sums to that
  guard of `vectorise` (measured). The two `?` are where the defect shows,
  not the cause.
- **Mesa** (`deqp_irdef_m4_add_mat4`). A lane whose pair partner is unread
  is one lane all the way. Column 2 (read at `zwx`) is loaded whole
  (`LD_VAR_BUF_IMM ... .v4 ... @r4:r5:r6:r7`), its `x` is converted alone
  (`FADD.f32 r4.h0, r4^, 0x0.neg`) beside the `V2F32_TO_V2F16 r5, r6^, r7^`
  of the pair `zw` that is read whole, and its sum is the one-lane
  `FADD.v2f16 r4, r4^.h00, u4.w0.h00`. No instruction reads the unread
  lane `y` (`r5` of the load).
- **Fix site.** `nir_fs.rs`, `lane_tree`, the test that makes the pair:

  ```rust
  if 2 * h + 1 < w && !split && !split_sum(f, lanes[2 * h], lanes[2 * h + 1])? {
  ```

  A pair is made only when both of its lanes are read
  (`f.read(lanes[2 * h]) && f.read(lanes[2 * h + 1])`, tested before
  `split_sum`). The lane then falls to the code below it, which builds a
  lane of its own, as it does for the last lane of an odd width.
- **After the candidate fix.** All 24 cases, and `deqp_irdef_m4_*`,
  `deqp_irindex3_*`, `deqp_irindex4_u1_*`, `deqp_irindex_mat4_pair_unread`,
  `deqp_highpfs_m4_{add_lowp_float,sub_float,postinc,postdec}`, are refused
  by name with `FsOperandForm` ("a fragment shader operand of a form or in
  a place no reference draws (a lane alone first in a sum, a uniform
  first)"). The one-lane sum `lane.h00 + uniform.h00` is that family's
  form (`mali-highpfs-lowering.md` PT2, `mali-opform-lowering.md`). The
  minimal pairs of section 5 compile with the candidate, so the remaining
  refusal is the column sum's one-lane trees, not the dead lane.

### R2: the load placement counts one source of a two-lane `F2f16` (18)

- **Shape.** A fragment shader that reads a `mat3` varying (`varying mat3
  in0` or `out0`, the shader library's `isOk` of a `mat3`) into a colour of
  booleans. The link packs the nine lanes into three loads: slot 0 holds
  column 0 and column 1's `x`, slot 1 holds column 1's `yz` and column 2's
  `xy`, slot 2 holds column 2's `z`.
- **Measured.** `src32` reads `lv.raw` of load 1 and finds
  `[None, None, None, None]` (`loc=1 c=1 k=1 l=0`, `nvar=3`). The events of
  `select_highp` are, in order: load 0, `F2f16(Lane(0,0), Lane(0,1))`,
  `F2f16(Lane(0,2))`, **`F2f16(Lane(1,0), Lane(1,1))`**, load 1,
  `F2f16(Lane(1,2))`, ... The two-lane conversion of column 1's `x` and `y`
  stands before load 1, and its second source `Lane(1,1)` is slot 1's
  lane 0.
- **Why.** `convert_inputs16` and `vectorise_int_sources` make a conversion
  of two varying lanes one `F2f16` of width 2 with **two** sources
  (`V2F32_TO_V2F16`). `Alu::F2f16.arity()` is 1. The emitting walk of
  `select_highp` knows this:

  ```rust
  let arity = if op == Alu::F2f16 && nd.width == 2 { 2 } else { op.arity() };
  ```

  The code that places the loads does not. It reads `src[..op.arity()]`, so
  it never sees the second lane:
  - `move_loads`, the closure `reads`, arm `NODE | COND`:

    ```rust
    for v in &nd.src[..op.arity()] {
    ```

    takes the first reader of load 1 to be `F2f16(Lane(1,2))` and sinks the
    load to it, past the conversion that read it first (17 cases);
  - `select_highp`, the scan that sets `deferred` (and the one before it
    that sets `load_block` and `load_local`), each with

    ```rust
    Kind::Alu(op) => op.arity(),
    ```

    finds no reader at all for a load whose only read is a second source,
    and leaves the load out (`conversions.matrix_to_matrix.mat3_to_mat2_fragment`:
    `mat2(in0)` reads column 1's `y` alone from slot 1; the load has no
    event).
- **Fix site.** `nir_fs.rs`: `move_loads` (the line above) and the two
  `Kind::Alu(op) => op.arity(),` arms of `select_highp`. Each takes the
  arity the emitting walk takes: 2 for an `F2f16` of width 2. One helper
  for the three and the walk keeps them from drifting again.
- **After the candidate fix** (`move_loads` and the `deferred` scan
  changed). No `Defect(IrIndex)` is left. 15 cases compile, with other
  words than Mesa's: `deqp_irindex_load_mat3` is 34 words against Mesa's
  30. Two things differ, and both are the lowering's, not the defect's:
  - Mesa converts the lanes in the pairs of the **packed slots**
    (`V2F32_TO_V2F16 r1, r2^, r3^` is slot 0's lanes 2 and 3, that is
    column 0's `z` with column 1's `x`) and joins a column's two halves
    across slots with `MKVEC.v2i16 r1, r1^.h1, r2.h0`. Ours converts by
    declared column, so a lane alone is `FADD.f32 rN.h0`. The place is
    `convert_inputs16`.
  - the end of `all(lessThanEqual(diff, vec3(eps)))`: Mesa reduces the
    three differences with `FMAX.v2f16` and makes one
    `FCMP_OR.v2f16.ge.f1`; ours makes two compares and two `LSHIFT_AND`.

  `deqp_highpfs_l3_*` and `deqp_t4gap_highpfs_l3_*` then differ too (the
  `_vs` ones in `vs.varying` as well). The 3 `scalar_to_matrix.*_to_mat3_vertex`
  cases are refused by name, "two varying lanes of equal value (Mesa's link
  merges them)": `mat3(x)` writes one value to three lanes and zero to six.
  A step that only lifts the defect must therefore put these references in
  `DIFFERS`; they are not done until the two points above are lowered.

### R3: the colour keeps the lanes it had before `vectorize16` (2)

- **Shape.** `operator.bool_compare.not.{bvec3,bvec4}_fragment`: `color.xyz
  = vec3(not(greaterThan(v_in0.zxy, vec3(0.0))))`. Two `float(bool)` lanes
  of the colour come from one aligned pair of the varying, and they are not
  one word of the colour (colour lanes 1 and 2).
- **Measured.** `src32` finds no value for node 9, `Alu(B2f)` of
  `Lane(5, 1)`, 16 bits, width 1. The node has no reader among the nodes and
  is not in the order. The colour is
  `[Lane(7, 0), Lane(8, 0), Lane(9, 0), Const(1.0)]`, while node 8 is by
  then the `B2f` of width 2 that stands for the old nodes 8 and 9.
- **Why.** `select_highp` copies the colour once,

  ```rust
  let mut c = f.colour.ok_or(MaliError::NoColour)?;
  ```

  and pushes a `Store` node per lane. `vectorize16` joins two one-lane
  operations into one of two lanes and rewrites every node source and every
  `if` condition from `Lane(b, 0)` to `Lane(a, 1)`. That reaches the `Store`
  nodes, not the copy `c`. The copy is refreshed from the stores only under
  the `if multi16(f) {` whose body is

  ```rust
  *x = f.nir.nodes[store0 + k].src[0];
  ```

  (`select_highp` has a second `if multi16(f) {`, earlier, which is not
  this one). `vectorize16` also runs for
  `guarded16`, `kept16`, `masks16` and `inputs16` (`pairs16`); on those
  routes a colour lane that named the joined-away node stays stale. Two
  lanes that are one word of the colour are read through the pair and do
  not show it, which is why `not.bvec2` and the `deqp_irindex_b2f16_pair`
  cases compile.
- **Fix site.** `nir_fs.rs`, `select_highp`, the condition of that refresh:
  `c` is read back from the stores whenever `vectorize16` ran
  (`multi16(f) || pairs16`).
  This corrects `mali-deqp-irindex4.md` U2, which guessed that a pair's
  operation "sets no value for the one-lane nodes it stands for".
- **After the candidate fix.** Both cases compile and
  `deqp_irindex4_u2_not_bvec3` and `deqp_irindex4_u2_not_bvec4` are
  **byte-equal** to Mesa. This is the one root cause whose fix is complete
  in one line.

### R4: `op` makes no value for an `IntWide` operand (2)

- **Shape.** `random.scalar_conversion.{fragment,combined}.56`:
  `gl_FragColor = l - vec4(k, -0.5, -7, c) - vec4(int(j), i, float(h), g)`
  with `uniform mediump int j, i`. The two cases share the fragment shader.
- **Measured.** `operand` reads `val[1]` of
  `Leaf(IntWide { base: 0, comp: 0 })` and finds none, called from `op`.
- **Why.** `Leaf::IntWide` (two lanes of an int uniform's float) gets its
  value in `select`, in the loop over the colour's roots:

  ```rust
  if let P::Leaf(Leaf::IntWide { base, comp }) = pr.nodes[r as usize] {
  ```

  When the leaf is an operation's operand (here under the `fneg` of the
  subtraction), it is no root. `op` makes the values of the other leaves
  that have no instruction of their own (`Mk`, `Lanes`, `Wide`, `WideLane`,
  `Zext`, `Lane`, `Pack`) before it reads them, and has no arm for
  `IntWide`; `operand` then reads the empty value in its arm
  `| P::Op(..) => val[x as usize].ok_or(MaliError::Defect(Defect::IrIndex))?,`.
  This is cause 5.8 of `mali-deqp-irindex.md`, confirmed at the tip.
- **Fix site.** `nir_fs.rs`, `op`, the operand set-up, beside

  ```rust
  P::Leaf(Leaf::WideLane { base, comp }) if val[*y as usize].is_none() => {
  ```

- **After the candidate fix** (an `IntWide` arm that builds the value as
  the roots' loop does: two `S32_TO_F32`, one `V2F32_TO_V2F16`). Both cases
  compile, with other words than Mesa's: 10 against 12. Mesa keeps the
  subtraction of lane 0 at fp32 and narrows after it:
  `S32_TO_F32 r0, u2.w0`, `FADD.f32 r0, u3.w0, r0^.neg`, `S32_TO_F32 r1,
  u2.w1`, `FADD.f32 r1.h0, r1^.neg, 0x0.neg`, `FADD.f32 r0.h0, r0^, 0x0.neg`,
  `MKVEC.v2i16 r0, r0^.h0, r1^.h0`. Ours narrows the pair first and
  subtracts at fp16 (`FADD.v2f16 r0, u3.w0, r0^.neg`). So the arm alone is
  "compiled, not Mesa's". The shape needs the fp32 sum of an int uniform's
  float and a constant (the int and boolean lowering's, `mali-fsintres-lowering.md`);
  until then the arm should refuse by name (`IntValue`), not compile.

### R5: a look-up of an unrolled loop pass is placed before its computed coordinate (2)

- **Shape.** `shaders.discard.static_loop_texture` and
  `function_static_loop_texture`:

  ```glsl
  for (int i = 0; i < 2; i++)
      if (i > 0)
          if (texture2D(ut_brick, v_coords.xy*0.25+0.5).x < 0.7) discard;
  ```

  A mediump shader, one look-up with a computed coordinate, inside a loop
  the walk unrolls.
- **Measured.** `operand` reads `val[6]` of `Op(Ffma, [2, 3, 5])`, the
  coordinate, called from the `TEX` arm of `select`'s event loop. The
  events are `LOAD` (key 1114122), `TEX` (1114127), `DISCARD` (1441814),
  `NODE` `Ffma` (1441816): the look-up is emitted before the operation that
  computes its coordinate.
- **Why.** `select` places the look-up at the key of the IR instruction it
  was written at:

  ```rust
  events[ne] = (key_of(t.at)?, 0, TEX, j as u8);
  ```

  The nodes of an unrolled pass all stand where the loop's last instruction
  does (`walk_loop`), and the coordinate's operation and the discard
  (`f.keys[f.origin[id] as usize]`) are placed there, after the look-up's
  own key. `select_highp` has the rule for this:

  ```rust
  let unrolled = |n: u16| f.origin[n as usize] != f.look_up_of(n).map_or(u16::MAX, |j| f.look_ups[j].at);
  ```

  (such a look-up is an event among the pass's nodes). `select` has no such
  rule. Outside a loop the coordinate's key is below the look-up's and the
  order is right.
- **Fix site.** `nir_fs.rs`, `select`, the line that makes the `TEX` event:
  a look-up of an unrolled pass (`unrolled`, as `select_highp` tests it)
  stands after the operation of its coordinate, and a discard that tests
  its texel after it.
- **After the candidate fix** (the look-up moved after its coordinate, the
  discard after the look-up). Both cases are refused by name, "a texture
  coordinate other than a vec2 varying read whole or two constants is not
  lowered yet". That is what the same statement without the loop gets
  (`shaders.discard.basic_texture`, `function_texture`) and what the board
  had for all four. The texture coordinate item owns the text;
  `deqp_irdef_loop_tex_discard{,_fn}` are its references for the loop
  forms. Mesa's fragment program is 17 words: one `.v4` load for both
  varyings, `FMA.v2f16 r2, r0, 0x34000000.h11,
  0x38000000.h11`, two `F16_TO_F32`, `TEX_SINGLE`, `DISCARD.f32.lt`.

### R6: a product of compare results loses its value when its chain has no model (1)

- **Shape.** `uniform_api.random.99`, the vertex shader:

  ```glsl
  v_vtxOut = 1.0;
  v_vtxOut *= compare_bool(u_var0[0], false);
  v_vtxOut *= compare_mat4(u_var2[0], mat4(0.00, ...));
  v_vtxOut *= compare_mat4(u_var2[2], mat4(0.00, ...));
  ```

- **Measured.** `vs_variant` (`select.rs`) finds no value for the source
  `Lane(214, 0)` of `Alu(Fmul)` node 215. Node 214 is `Alu(B2f)` of
  `Lane(213, 0)`, the float of `compare_mat4`'s product. It is marked live
  and is **not in `vs.order`** (nor is node 426, the second product's).
- **Why.** `vs_chain_step` (`nir.rs`) follows a product of compare results
  as a `MaskChain`. When a statement multiplies by an expression's product,
  it takes that product's value nodes out of the order, because the chain's
  own select will stand for them:

  ```rust
  right.drop_prov(vs);
  ```

  (and `c.drop_prov(vs);` for the chain's last value). `drop_prov` keeps the
  nodes if another node reads them; at that moment none does. Only after
  that does the function decide whether the chain has a model. This chain
  has none: its first factor is a scalar `bool == false` (`odd`), so the
  chain is poisoned and, with two factors, takes the pairwise arm:

  ```rust
  return if n > 3 || c.vector { Err(MaliError::IntValue) } else { Ok(None) };
  ```

  `Ok(None)` tells the caller to make the plain `fmul(x0, x1)`. `x1` is the
  value that was just taken out of the order, so the `fmul` reads a node
  that selection never visits.
- **Fix site.** `nir.rs`, `vs_chain_step`: the two `drop_prov` calls move
  after the model is known (below `let Some(natural) = model else { ... };`),
  or the pairwise return puts the order back.
- **After the candidate fix** (the order restored on the pairwise return).
  The case compiles, with other words than Mesa's: `vs.varying` is 43
  words against 41. Mesa tests the `bool` last, on the 16-bit mask of the
  two matrices (`LSHIFT_AND.v2i16`, `S16_TO_S32`, `CSEL.u32.eq`), where ours
  makes its select first (`MOV.i32 r0, 0x3F800000`, `CSEL.u32.eq r0, u5.w1,
  ..`) and multiplies. The function's own comment says the pairwise arms
  have no reference beside such a factor; `deqp_irdef_chain_bool_mat4` is
  one now. Until the chain's model holds a `bool == false` factor before a
  product, this return should refuse by name (`IntValue`) for a chain that
  holds a product, not compile.

## 4. The references and the test

`tools/mali/testdata/deqp_irdef_<shape>.{vert,frag,expect.json,nir.sha}`,
with a `.license` beside each shader that names its case. All ten are
refused with exactly `Defect(IrIndex)` at the tip.

| Reference | Case (`dEQP-GLES2.functional.`) | Root cause | `fs.fragment` words | Why it is new |
|---|---|---|--:|---|
| `m4_add_mat4` | `shaders.matrix.add.dynamic_mediump_mat4_mat4_fragment` | R1 | 35 | `deqp_irindex3_mat4_mat4` is hand-written with two varyings; dEQP has one varying and a uniform |
| `m4_sub_mat4` | `shaders.matrix.sub.dynamic_mediump_mat4_mat4_fragment` | R1 | 35 | no reference |
| `m4_addassign` | `shaders.matrix.add_assign.dynamic_mediump_mat4_fragment` | R1 | 35 | `deqp_irindex3_mat4_addassign` is hand-written |
| `m4_subassign` | `shaders.matrix.sub_assign.dynamic_mediump_mat4_fragment` | R1 | 35 | no reference |
| `m4_preinc` | `shaders.matrix.pre_increment.dynamic_mediump_mat4_fragment` | R1 | 38 | `deqp_irindex3_mat4_preinc` is hand-written |
| `m4_predec` | `shaders.matrix.pre_decrement.dynamic_mediump_mat4_fragment` | R1 | 38 | no reference |
| `intwide_combined_56` | `shaders.random.scalar_conversion.combined.56` | R4 | 12 | `deqp_irindex2_op_val` is the `fragment.56` program; this is the `combined` case's vertex shader with it |
| `loop_tex_discard` | `shaders.discard.static_loop_texture` | R5 | 17 | a new shape |
| `loop_tex_discard_fn` | `shaders.discard.function_static_loop_texture` | R5 | 17 | a new shape |
| `chain_bool_mat4` | `uniform_api.random.99` | R6 | 10 | a new shape (the defect is in `vs.varying`, 41 words) |

Not drawn again, because a reference of the case's own program exists:

| Cases | Root cause | References |
|---|---|---|
| `matrix.{add,sub}.dynamic_{mediump,lowp}_mat4_float`, `matrix.post_{increment,decrement}.dynamic_mediump_mat4` | R1 | `deqp_irindex_mat4_pair_unread`, `deqp_highpfs_m4_{add_lowp_float,sub_float,postinc,postdec}` |
| `matrix.div.dynamic_mediump_mat4_mat4`, `matrix.div_assign.dynamic_mediump_mat4` | R1 | `deqp_irindex4_u1_{div,divassign}_mediump` |
| the 18 `mat3` cases | R2 | `deqp_irindex_load_mat3`, `deqp_highpfs_l3_*` (7), `deqp_t4gap_highpfs_l3_*` (10) |
| `operator.bool_compare.not.{bvec3,bvec4}` | R3 | `deqp_irindex4_u2_not_{bvec3,bvec4}` |
| `random.scalar_conversion.fragment.56` | R4 | `deqp_irindex2_op_val` |

The lowp cases of R1 have no reference: the lowp sources differ from the
mediump ones in the precision names only.

`tests/mali_deqp_irdef.rs`:

- `refusals_pinned` (runs): each reference is refused with exactly the
  whole `Defect(IrIndex)` text, and `LOWERED`, `DIFFERS` and `REFUSED` cover
  every `deqp_irdef_*` reference on disk.
- `minimal_pairs` (runs): per root cause, the smallest program that meets
  the defect and a neighbour that does not (section 5). R2 and R3 have no
  `deqp_irdef` reference, so this is where this file pins them.
- `references_parse` (runs): every reference parses, has its `.license`
  files and `.nir.sha`, and its `fs.fragment` has the count above.
- one `#[ignore]`d byte-compare per reference.

```text
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_irdef
```

The fix of a root cause flips `refusals_pinned` and `minimal_pairs` for its
rows. It moves each reference to `LOWERED` or `DIFFERS`, drops the
`#[ignore]` of a byte-equal one, and removes or rewrites the row of
`MINIMAL`, in the same commit.

## 5. Minimal pairs

Each first program meets `Defect(IrIndex)`; the second differs only in what
the root cause needs. `m` is a mediump `vec4` varying unless said.

| | Meets the defect | Neighbour | Neighbour's outcome |
|---|---|---|---|
| R1 sum | `vec4((m + u).zwx, 1.0)` | `vec4((m + u).xyz, 1.0)` | compiles |
| R1 product | `vec4((m * u).zwx, 1.0)` | `vec4((m * u).xyz, 1.0)` | compiles |
| R2 | `varying mat3 m; uniform mat3 r;` `d = max(max(abs(m[0]-r[0]), abs(m[1]-r[1])), abs(m[2]-r[2]))`, `all(lessThanEqual(d, vec3(0.05)))` | `all(lessThanEqual(abs(m[0]-r), vec3(0.05)))` of a `vec3 r` (column 0 alone: one load) | compiles |
| R3 | `vec4(float(m.x > 0.0), float(m.y > 0.0), 0.0, 1.0)` | `vec4(float(m.x > 0.0), 0.0, 0.0, 1.0)` | compiles |
| R4 | `vec4(1.0) - vec4(j, i, 0.0, 0.0)` of two `uniform mediump int` | `vec4(1.0) + vec4(j, i, 0.0, 0.0)` | compiles |
| R5 | `for (int i = 0; i < 1; i++) { if (texture2D(t, q.xy*0.25+0.5).x < 0.7) discard; }` | the `if` without the loop | "a texture coordinate other than a vec2 varying read whole or two constants" |
| R6 (vertex) | `v = 1.0; v *= compare_bool(u_b, false); v *= compare_vec4(u_v, vec4(0.0));` | the same with `compare_bool(u_b, true)` | compiles |

With all six candidate fixes on the scratch copy, every first program of
this table compiles, except R5's, which gets its neighbour's text.

## 6. Against the earlier notes

- **5.2 and U1 are one root cause (R1).** `mali-deqp-irindex.md` 5.2 and
  `mali-highpfs-lowering.md` M4 give the fix as "`split_lanes` answers
  `Ok(false)`"; `mali-deqp-irindex4.md` U1 gives the guards of `vectorise`.
  Measured: with `split_lanes` changed, the 20 sums fail at U1's guard.
  The fix is one level up, in `lane_tree`, and removes both. M4's forecast
  of what follows (`ColourForm` or the PT2 form) is confirmed as the PT2
  family's text `FsOperandForm`.
- **5.3 and L3 (R2).** They say "emit the load where `src32` first reads a
  lane whose raw value is not there". The load has an event already; it is
  placed after its first reader (or has no event) because the scans that
  place loads count one source of a two-lane `F2f16`. A load emitted
  inside `src32` would leave those scans as they are.
- **U2 (R3).** Corrected: no value is missing. The colour's copy is stale.
- **5.8 (R4).** Confirmed, with the measurement that the arm alone gives
  other words than Mesa's.
- **`deqp_irindex4_*` sources.** That note reconstructed its four pairs
  from dEQP's generators without a `.qpa` and asked for a check. Checked:
  all four are byte-equal to the pairs of this measure's `.qpa`.
- R5 and R6 are in none of the earlier notes.

## 7. Order and forecast (HOST-ONLY)

| Step | Root cause | Cases that leave `Defect(IrIndex)` | Cases that then compile byte-equal | Next |
|---|---|--:|--:|---|
| 1 | R3 | 2 | 2 | none: done in one line |
| 2 | R1 | 24 | 0 | the one-lane trees of `FsOperandForm` (PT2, opform) |
| 3 | R2 | 18 | 0 | slot pairs in `convert_inputs16`, the `all()` reduction; 3 cases the varying merge |
| 4 | R5 | 2 | 0 | the texture coordinate text |
| 5 | R4 | 2 | 0 | the fp32 sum of an int uniform's float |
| 6 | R6 | 1 | 0 | a chain model for `bool == false` before a product |

All 49 cases leave the defect with six small changes. Two of them then
pass the byte-compare. For R2, R4 and R6 the candidate change makes
programs that are not Mesa's; the project's rule forbids shipping those,
so each of these steps either lowers the shape to its reference in the
same commit or turns the defect into a refusal by name. R1 and R5 end in a
refusal by name without further work. Whether a case passes on a board is
the board rerun's question.

## 8. Caveats

- HOST-ONLY: compile and link outcomes only.
- The candidate fixes were compiled against the 49 cases, the minimal pairs
  and the references named here, not against the other tests. R1's and
  R2's touch the pair builder and the load order that many byte-compares
  pin (`tests/mali_fs_arith.rs`, `mali_glmark2_corpus.rs`,
  `mali_deqp_arith.rs`, `mali_deqp_opform.rs`, `mali_deqp_highpfs.rs`).
- The measure ran the cases the iMX95 slices list as refused (5,677), not
  the whole tree. A case that passed on the board at `e63ab28e` and meets
  `Defect(IrIndex)` at the tip would not be here.
- The plan's 207 lines are of a run whose slices are not in the tree; the
  216 of this note are the `e63ab28e` slices'.
- A case with several programs is measured by its first refused one.
