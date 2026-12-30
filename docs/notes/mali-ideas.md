<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali Valhall: glmark2's ideas scene (plan #367 lower-ideas)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `22c527cb`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

glmark2 22c527cb's `ideas:speed=duration` (scene 20) links nine programs
(`tests/mali_glmark2_corpus.rs` `PROGRAMS`). At the integration tip
`31cdaefc`, four of its shaders were refused (`tests/fixtures/
mali_glmark2_verdicts.txt`):

| shader | what it is | refusal at 31cdaefc | after this item |
| --- | --- | --- | --- |
| fs df64 | the alpha-tested glyph: `texture2D(tex, gl_FragCoord.xy / 32.0)`, `if (c.w < 0.5) discard;` | TEX_COORD | `ok`, byte-equal (gm2_ideas_1) |
| vs 51b2 | the logo and lamp vertex shader: `unitvec(v1, v2)` with three early returns, called with `vec4(0.0, 0.0, 0.0, 1.0)` | CONTROL_FLOW | `ok`, vertex programs byte-equal (gm2_cf_earlyret_vs) |
| fs c565 | the logo: the same function of a varying and a uniform, `pow(.., 30.0)` | INT_VALUE | INT_VALUE (open; FS_OPERAND after section 4) |
| fs 1aca | the lamp: three `Lamp` structs in a global array, a counted loop calling the function | INT_VALUE | INT_VALUE (open; FRAGCOLOR_LANE after section 4) |

The references are `tools/mali/testdata/gm2_ideas_1..3` (study-ideas,
`7f730a6d`: df64 under mediump, c565 and 1aca whole, each paired with vs
51b2's text) and `gm2_cf_earlyret_vs` (vs 51b2 itself, ref-control-flow).
All are Mesa 26.2.1 panfrost on drm-shim with `--uniform-values`.
`tests/mali_ideas.rs` checks them. `tools/mali/testdata/cases.txt` lists
gm2_ideas_1 and gm2_cf_earlyret_vs with pan_shc's verdicts.

## 1. fs df64: a two-lane mediump coordinate of gl_FragCoord

gl_FragCoord is mediump in GLSL ES 1.00, so `gl_FragCoord.xy / 32.0` is fp16
arithmetic in a mediump shader (docs/notes/mali-fragcoord-mediump.md). Mesa
narrows x and y to one word and multiplies the pair by (1/32, 1/32). The
look-up's coordinate is fp32, so each half is widened into the staging words:

```text
U16_TO_F32 r0, r59.h0 / U16_TO_F32 r1, r59^.h1 / FADD_IMM.f32 +0.5 (x, y)
FMA.f32 r1, r1^, u2.w0, u2.w1               y through the flip
FADD.f32 r0.h0, r0^, 0x0.neg / FADD.f32 r1.h0, ...   / MKVEC.v2i16
FMA.v2f16 r0, r0^, u3.w0, 0x0.neg           u3.w0 = 0x28002800, 1/32 twice
F16_TO_F32 r1, r0.h0 / F16_TO_F32 r0, r0^.h1 / MOV.i32 r2, r1^ / MOV.i32 r3, r0^
TEX_SINGLE.slot0.skip.reserved.16.2d.computed @r0:r1, @r2:r3
DISCARD.f32.lt r1.h1, 0x38000000.h1         c.w < 0.5 on the texel's half
```

The lowering is in `nir_fs.rs` `select`, the mediump pair route:

- A lone look-up's computed coordinate with two different lanes is
  vectorised into one pair, as a cube direction's x and y already were
  (`vectorise`). At the look-up, each half is `F16_TO_F32` into its staging
  word. Before this item, only one lane in both (case 121's `vec2(c.w *
  0.5)`) was taken.
- `frag_coord_tree` keeps this to the measured shape: operations on
  gl_FragCoord's word (`Leaf::Frag`) and constants. A varying's lanes plus a
  constant (desktop blur's lone taps, gm2_constfold_5 and 6), a uniform, or
  anything else stays TEX_COORD.
- `cmp_leaf`, the operand of a mediump discard's compare, now takes a texel of
  the look-up's fp16 result: its half of the word (`Leaf::TexLane`).

## 2. vs 51b2: early returns with a constant argument

The front end inlines `unitvec` as three nested `if`s (the run form of
`lower.rs`: the code after a returning `if` goes into its `else`):

```text
if (v1.w == 0.0 && v2.w == 0.0) r = v2 - v1
else if (v1.w == 0.0)            r = -v1
else if (v2.w == 0.0)            r = v2
else                             r = v2.xyz / v2.w - v1.xyz / v1.w
```

With `v2` the constant `(0, 0, 0, 1)`, the first and third conditions fold
to false (`iand(x, false)`, `1.0 == 0.0`), and so do `v2.xyz / v2.w` (0.0)
and `0.0 - q` (`-q`). Mesa removes the dead `if`s and flattens the one left
(`nir_opt_peephole_select`) into a select of `-v1.xyz` and `-(v1.xyz *
rcp(v1.w))`. The reference shows that select made of the operands, with the
negation once, after `normalize`'s product, at each store:

```text
FRCP.f32 r1, r0                     1 / v_eye.w
FCMP_OR.f32.eq.m1 r0, r0^, 0x0, 0x0
FMA.f32 r2, r7, r1, 0x0.neg / CSEL.u32.eq r2, r0, 0x0, r2^, r7^    (z, then y, x)
FMA.f32 r1, r2, r2, 0x0.neg / FMA ... / FRSQ.f32 r1, r1             the dot of the select
FMA.f32 r0, r0^, r1, 0x0.neg / FADD.f32 r0, r0^.neg, 0x0.neg / STORE
```

The vertex walk (`nir.rs`) now does three things:

- `vs_steps` takes an `if` whose sides hold `if`s (`vs_side`, at most
  `VS_IF_DEPTH` = 4 deep).
- The walk keeps a stack of `VsIf` frames. An `if` whose condition folds is
  the side it picks. One that does not is joined by selects (`vs_join`) only
  when no enclosing `if` was kept too, and only when each side walked at most
  `PEEPHOLE_LIMIT_GL` operations, counted on the sides the folds left. Two
  kept `if`s nested, or a side over the limit, stay CONTROL_FLOW: no
  reference draws them.
- `vs_join` makes two negations one negation of the select. The dot product
  of two all-negated vectors is that of the vectors (`fdot(fneg a, fneg b)`,
  nir_opt_algebraic.py:4237-4239), so `normalize` reads the select and the
  existing `fmul(fneg(a), b)` rule moves the negation to the product.

gm2_cf_earlyret_vs's own fragment shader (`vec4(v_nrm + v_dir, v_eye.w)`,
mediump) is refused at FS_VARYING_LOAD, a family with no item. The test
compares the vertex programs with a fragment shader that reads every lane,
and the link then keeps the reference's layout (v_eye whole at 0x0, v_nrm at
0x10, v_dir at 0x1c). An `if` of a constant condition (`if (false)`,
`vs_const_cond`, b5ed279e: `deqp_ctrlflow_vs_nested`) is still its taken side
inline in any side, before the walk sees it; the walk's fold covers the
conditions that only become constant there (51b2's `v2.w == 0.0`).

## 3. Open: fs c565 and 1aca

Both call the same function with two run-time vec4s (`v_eye` and a uniform,
or the lamp's position from a struct array). No condition folds, and Mesa
flattens the whole function in the fragment shader (gm2_ideas_2's
fs.fragment, 87 instructions):

- The function's return value is fp32 (a function's return is not lowered to
  mediump), so the three inner `if`s become fp32 selects of widened fp16
  values (`F16_TO_F32` of each lane, `S16_TO_S32` of the 16-bit mask,
  `CSEL.u32.eq`), narrowed again (`FADD.f32 r.h0`).
- The outer `a.w == 0.0 && b.w == 0.0` is the `iand` of two fp16 masks
  (`LSHIFT_AND.v2i16 r4, r7^.h00, 0x0.b00, r4^`). Its select of `b - a` is
  fp16 (`MUX.v2i16 .., r4.h00`).
- `pow(max(0.0, dot), 30.0)` is the fp32 `FLOGD`/`FEXP` route with
  `FMA_RSCALE`.

The fragment walk refuses the `iand` (INT_VALUE, the first refusal) and
would then need the mixed fp32/fp16 selects of a flattened `if` chain whose
values cross precisions. fs 1aca adds the counted loop of three passes over a
global struct array (gm2_cf_constloop_struct_fs is its smaller form, refused
at INT_VALUE too). Neither fits this item; they are named in its report.

## 4. INT_VALUE of fs c565 and 1aca: the `&&` of two fp16 masks

Measured at `9a74631a` (plan #367 lower-train-2, from proto-int-value-ideas)
over the corpus of `tools/hostharness/glmark2/run.sh` (glmark2 22c527cb).
Both shaders reached INT_VALUE at one form, the only one either has:
`v1.w == 0.0 && v2.w == 0.0` in `unitvec`, the `&&` of two
`FCMP_OR.v2f16.eq.m1` masks. 1aca's loop counter (`k < 3`, a constant bound)
unrolls before the walk and adds no integer form.

BOOL_AND (`docs/notes/mali-bool-and.md`, `Fs::and16`) already takes the
16-bit `iand` of two fp16 masks, but refused two compares sharing an
operand in the same place unless they were nir_opt_algebraic.py:1158's
`flt(a, #c) && flt(b, #c)` (`and_masks`' `fmax` fold). The two `== 0.0`
share their constant. This step widens `and16`:

- `feq && feq` and `fneu && fneu` sharing an operand: nir_opt_algebraic has
  no rule for them, so the 16-bit `iand` stays, as in Mesa (gm2_ideas_2's
  fs.fragment: `LSHIFT_AND.v2i16 r4, r7^.h00, 0x0.b00, r4^`).
- `flt(a, b) && flt(a, c)`, `b` and `c` not constants: `flt(a, fmin(b, c))`
  (nir_opt_algebraic.py:1157, `nnan`, which holds in a GL shader with no
  `precise`), a new fold in `and_masks`.

| reference | before | after | verdict |
| --- | --- | --- | --- |
| deqp_intval3_opfs_logical_and_bool (`v_in0.z > 0.0 && v_in1.x > 0.0`) | INT_VALUE | ok | byte-equal: `FMIN.v2f16 r0, r0^.h00, r1^.h00`, `FCMP_OR.v2f16.lt.f1` |
| gm2_ideas_2 (c565), gm2_cf_earlyret_fs | INT_VALUE | FS_OPERAND | not comparable yet |
| gm2_ideas_3 (1aca), gm2_cf_constloop_struct_fs | INT_VALUE | FRAGCOLOR_LANE | not comparable yet |

A sweep of all 1,810 `tools/mali/testdata` pairs (`tests/mali_corpus_diff.rs`)
moves nothing else. The `||` of two fp16 masks (deqp_intval4_logical_or_fs,
Mesa's `fmax` rewrite) stays INT_VALUE.

What stops c565 and 1aca next: the selects of the flattened function
(section 3: fp32 `CSEL.u32.eq` of widened lanes for the return value, the
fp16 `MUX.v2i16` of the `&&`), seen as FS_OPERAND in c565 and as
FRAGCOLOR_LANE in 1aca, and the fp16 `frcp` of a run-time value
(`b.xyz / b.w`, gm2_ideas_2: `FRCP.f16 r1, r2.h11`) behind them.

The tests are `tests/mali_int_value_ideas.rs` (the pins, the 16-bit `iand`,
the `fmin` fold, `||` still refused) and `tests/mali_deqp_c/mali_deqp_intval3.rs`
(`opfs_logical_and_bool` in `LOWERED`).

## 5. FS_OPERAND of fs c565: a select on the `&&` mask (plan #508 study-op-ideas)

A host-only design with Mesa references. Citations are `<file>:<line>`
under `src/shaderc/online/mali/nir_fs/` at `2bbc72c63`. Mesa's words are the
`text` of the references' `.expect.json`, and Mesa's NIR is from the
`nir_refs.sh --texts` dumps (`fs.select`).

### 5.1 The production

c565 (gm2_ideas_2) is refused in `cmp_node` (`lane_tree.rs:200`): the
condition of a flattened `if`'s selects is not an `Fcmp`. It is the 16-bit
`iand` of the two `FCMP_OR.v2f16.eq` masks of `a.w == 0.0 && b.w == 0.0`,
`a` the varying and `b` the uniform. Section 4 lets the `iand` through
`Fs::and16` (`fs_bool.rs:1377`, the `feq && feq` arm at `:1399`). The
pair of that `if`'s selects reaches `vectorise`'s arm for two selects of one
compare. Its last branch calls `cmp_node` (`vectorise.rs:630`), which takes
only a compare of leaves: a varying's half, a uniform's half or a constant.
The select's sides do not matter here. All the reductions below that hold
the `&&` (gm2_ideasop_1..4, 6, 8, 9) stop at this same raise.

### 5.2 What Mesa does

nir_opt_algebraic.py:1213 rewrites `iand(feq(a, 0.0), feq(b, 0.0))` as
`feq(fadd(fabs(a), fabs(b)), 0.0)`. The rule needs `feq(is_used_once)`, and
the search tries both orders of the commutative `iand`. So the `iand` stays
only when **both** compares have another reader. In c565 they do: the
`if (a.w == 0.0)` and `if (b.w == 0.0)` that follow read the same compares
after `nir_opt_cse`.

- **One compare read once** (gm2_ideasop_1..3): the fold applies.
  `FADD.v2f16 r1, r2.abs.h11, u2.w1.abs.h11`, then
  `FCMP_OR.v2f16.eq.m1 r1, r1^.h00, 0x0, 0x0`. In a mediump local
  (gm2_ideasop_1) the selects are pairs:
  `MUX.v2i16 r2, r2^, r3^, r1.h00`. When the value is a function's return
  (gm2_ideasop_2, 3), it is fp32: `S16_TO_S32` of the mask, `CSEL.u32.eq`
  of widened lanes, then `FADD.f32 r.h0` and `MKVEC.v2i16`.
- **Both compares read again, every side fp16** (gm2_ideasop_8, 9: a
  mediump local set by three `if`s):

  ```text
  FCMP_OR.v2f16.eq.m1 r1, u2.w1.h11, 0x0, 0x0        b.w == 0.0
  FADD.v2f16 r3, u2.w1, r2.neg / MUX.v2i16 r3, r3^, u2.w1, r1.h00
  FCMP_OR.v2f16.eq.m1 r4, r2.h11, 0x0, 0x0           a.w == 0.0
  ...
  LSHIFT_AND.v2i16 r1, r4^.h00, 0x0.b00, r1^         the `&&`
  FADD.v2f16 r2, r2^, u2.w1
  MUX.v2i16 r2, r3^, r2^, r1.h00                     a select of pairs
  ```

- **c565's function** (gm2_ideasop_4 is the function alone, gm2_ideas_2 the
  whole shader). The two inner `if`s are fp32 `CSEL.u32.eq` of widened
  lanes, because a function's return is not lowered. The `&&`'s select is
  fp16. Its then side is the fp16 `b - a`. Its else side is the narrowed
  chain:
  `nir_opt_phi_precision` (gl_nir_linker.c:101) moves the `f2f16` that
  `normalize` reads onto the phi's sources, and the then side's
  `f2f16(f2f32(x))` folds to `x` (nir_opt_algebraic.py:3148). NIR at
  selection: `16 %46 = bcsel_pan %12, %15.x, %43`, with `%43 = f2f16 %38`
  of the fp32 chain. The selects are one lane each:

  ```text
  LSHIFT_AND.v2i16 r4, r7^.h00, 0x0.b00, r4^
  FADD.v2f16 r2, u2.w1.h00, r2^.neg.h00              z of b - a
  FADD.f32 r3.h0, r3^, 0x0.neg                       the chain's z narrowed
  MUX.v2i16 r2, r3^.h00, r2^.h00, r4.h00
  FADD.v2f16 r0, u2.w0, r0^.neg                      x, y of b - a
  FADD.f32 r3.h0, r5^, 0x0.neg / FADD.f32 r1.h0, r1^, 0x0.neg
  MUX.v2i16 r3, r3^.h00, r0.h11, r4.h00              y
  MUX.v2i16 r0, r1^.h00, r0^.h00, r4^.h00            x
  FMA.v2f16 r1, r2.h00, r2.h00, 0x0.neg ...          normalize's dot
  MKVEC.v2i16 r0, r0^.h0, r3^.h0                     (x, y) for the product
  ```

  gm2_ideasop_6 has the same function with an undivided last return
  (`n.xyz - m.xyz`). There `b - a` is also that return's value (one
  `fadd` after CSE) and is read widened by the chain. The `&&`'s select
  then stays fp32 too: `S16_TO_S32 r2, r2^.h0` of the `LSHIFT_AND` result
  and three `CSEL.u32.eq`, narrowed after.

### 5.3 The rule (fix-op-ideas)

The scope is one form: **the `&&` mask of a select of lanes, when it is
the `iand` Mesa keeps**.

1. `cmp_node` takes a 16-bit `iand` of two 16-bit `Fcmp`s when:
   - each compare is one `cmp_node` already takes (leaves only);
   - both compares have another live reader besides the `iand`. That is
     `!f.used_once(p) && !f.used_once(q)` (`fs_rules.rs:474`), checked at
     selection, where the inner `if`s' selects are in the graph. `and16`
     runs before they are built and cannot decide it.

   The node is the two leaf compares (`cmp_node` of each, shared by CSE
   with the inner selects' compares), then `P::Op(Alu::Iand, ..)`. It is
   the mask node the one-lane arm of `lane_tree` already emits
   (`lane_tree.rs:846`, gm2_nbshrf_2's `LSHIFT_AND.v2i16`).
2. In `vectorise.rs:633`, sides other than uniforms are allowed for such a
   mask when either compare is a varying's (`varying_cmp` of `p` or `q`),
   as for a varying's single compare. Without that condition, vbranch_8
   (a compare of two lanes of one varying, which Mesa folds back to fp32)
   compiles with other words. The guard must stay keyed on the `iand` mask.
3. `Fs::and16`'s comment at `fs_bool.rs:1395` ("the 16-bit `iand` stays, as
   in Mesa") holds only for compares that are both read again. The comment
   is corrected to say so.

Measured with a throw-away copy of the tree (`cmp_node` given the `iand`
arm of item 1 without its reader check, and item 2 without its `iand`
condition):

- gm2_ideasop_8 and _9 become byte-equal.
- gm2_ideasop_1, _2 and _3 compile with other words. Mesa's :1213 fold
  is absent, and so are the fp32 function selects. With item 1's reader
  check they stay at FS_OPERAND.
- vbranch_8 compiles with other words. Item 2's condition keeps it
  refused.
- gm2_ideas_2 (c565) and gm2_ideasop_4 move to the ColourForm text ("a
  gl_FragColor lane other than the varying's own lane or a constant") at
  `divided_pair` (`lanes.rs:456`).
- gm2_ideasop_6 moves to the same text at `lane_tree`'s last arm
  (`lane_tree.rs:1023`).
- A sweep of every `tools/mali/testdata` pair through
  `tests/mali_corpus_diff.rs` moved nothing else.

The fix's test pins:

- gm2_ideasop_8 and _9 byte-equal;
- gm2_ideasop_1..3 still FS_OPERAND;
- gm2_ideas_2, gm2_ideasop_4 and _6 at the ColourForm text;
- gm2_ideasop_7 byte-equal.

As landed (fix-op-ideas), with one correction to item 2. The condition
"either compare of the `&&` is a varying's" on the `&&`'s own select is
not enough for gm2_ideasop_8 and _9: the chain's third `if` selects on the
uniform's compare alone (`u_q.w == 0.0`) between `u_q` and `u_q - v_p`
(`FADD.v2f16 r3, u2.w1, r2.neg`, `MUX.v2i16 r3, r3^, u2.w1, r1.h00`), a
side that is not a uniform. The guard is `and_varying_cmp`
(`lane_tree.rs`): sides other than uniforms are allowed for the kept `&&`
with a varying's compare in it, and for a compare that such an `&&` reads.
It stays keyed on the `iand` mask, and vbranch_8 stays refused. `and_cmp`
is item 1's test. gm2_ideasop_8 and _9 are byte-equal with it. The
references with c565's function go on to 5.4, which moves the third pin
above: gm2_ideas_2 and gm2_ideasop_4 are byte-equal, and gm2_ideasop_6
keeps the ColourForm text. The test is `tests/mali_gm2_ideas_operand.rs`.

### 5.4 The return chain (fix-op-ideas): c565 compiles

After 5.3 c565 read the ColourForm text. The same change lowers the rest
of its function, and gm2_ideasop_4 (the function alone) and gm2_ideas_2
(c565 whole) are byte-equal to Mesa. The order below is Mesa's NIR at
selection (`nir_refs.sh --texts`, `fs.select` of gm2_ideasop_4), which the
pre-RA scheduler starts from.

- **The walk** (`walk_if16`) records the selects it makes of an inlined
  call's return slot (a compiler temporary of a module with inlined
  calls): `Fs::retsel`. A mediump local's selects (gm2_ideasop_8, _9) are
  not recorded and stay 5.3's pairs.
- **The form** (`ret_chain`, `nir_fs/ret_chain.rs`), lane by lane:
  `bcsel(iand(p, q), t0, bcsel(c0, t1, bcsel(c1, t2, e2)))`, the `iand`
  one Mesa keeps (5.3), `c0` and `c1` its two compares. The two inner
  `if`s are the GL linker's peephole's (limit 8): 32-bit selects of
  widened sides. The outer one is over that limit, its phi is narrowed
  (`nir_opt_phi_precision`) and bifrost's peephole makes it a 16-bit
  select of one lane. The limit is not modelled. The form is taken where
  the references draw it: `e2` holds a divide (an `frcp`), which puts the
  outer else side over the limit, and `t2` is a uniform's lanes.
- **The nodes** (`ret_chain_lane`), all lanes of the chain at the first
  one asked for:
  1. `t2`'s lanes widened where the uniform is loaded, before everything
     (`32 %3 = f2f32 %2.x`; `F16_TO_F32 r5, u2.w1.h0`);
  2. the two compares and the `iand` where they stand;
  3. `t0`'s lanes (x and y a pair, z alone), then `t1`'s widened. A
     vector negation's x and y are one `fneg` of the pair, each lane
     widened from its half (`F16_TO_F32 r9, r6.h1`);
  4. `e2`'s lanes, then those widened. The uniform's divide is fused into
     the difference (`FMA.v2f16 r1, u2.w0, r4^.h00, r1^.neg`) by the
     existing arms;
  5. at the call's join: `S16_TO_S32` of `c1`'s mask and its
     `CSEL.u32.eq` per lane, the same for `c0`, each lane narrowed
     (`FADD.f32 r.h0`), then each lane's `MUX.v2i16` on the `iand`.
  A pair of the chain's lanes is the `vec2` of the two selects where it is
  read (`MKVEC.v2i16 r0, r0^.h0, r3^.h0` before `normalize`'s product).
  The 32-bit nodes are `Pairs::fp32`.

Moved with it, by the sweep of every `tools/mali/testdata` pair
(`tests/mali_corpus_diff.rs`): gm2_ideaslane_3 and _6 become byte-equal.
gm2_ideaslane_4 and gm2_cf_earlyret_fs compile with other words than
Mesa's after the chain: the operand order of `dot(n, l)` and of
`reflect`'s dot, and where `v_nrm`'s load stands. Those are the dot
product's and the loads' rules (docs/notes/mali-lower6-dot.md), not the
chain's. Nothing else moves.

These stay refused:

- a chain whose outer `if` fits the GL limit, 32-bit at every level
  (gm2_ideasop_6, gm2_ideaslane_1); 5.6 lowers gm2_ideasop_6's form;
- the chain's lanes as the colour's own words (gm2_ideaslane_2) and the
  difference of quotients alone as the colour (gm2_ideasop_5): forms of
  the colour's words, with no item;
- more than one call's chain in a shader (ideas fs 1aca, gm2_ideas_3,
  gm2_ideaslane_5 and _7): Mesa sets the chains side by side, every inner
  select before any middle one. That is 1aca's item (FRAGCOLOR_LANE,
  docs/notes/mali-fragcolor-lane.md 5);
- an `iand` with a compare read once. Mesa's :1213 fold
  (`FADD.v2f16 .abs.h11, .abs.h11`, `FCMP_OR.v2f16.eq`) is not in the
  walk; the references are gm2_ideasop_1..3;
- an `iand` of compares whose operands are computed (not leaves);
- `ior` masks (section 4).

### 5.5 References

Mesa 26.2.1 panfrost on drm-shim, drawn with
`tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/gm2_ideasop_<n>
--instrument shim` (`--uniform-values`). The `.nir.sha` files are from
`tools/mali/nir_refs.sh 'gm2_ideasop_*'`. The sources are original
reductions, not glmark2 text. Each pairs a pass-through vertex shader
(`a_val` into `v_p`) with a mediump fragment shader that reads `v_p` and
`uniform vec4 u_q`.

| reference | fragment shader | Mesa's form | at `2bbc72c63` |
| --- | --- | --- | --- |
| gm2_ideasop_1 | mediump local, `if (v.w == 0.0 && u.w == 0.0) r = u - v` | :1213 fold, `MUX.v2i16` of pairs | FS_OPERAND |
| gm2_ideasop_2 | function, two returns | :1213 fold, fp32 `CSEL` | FS_OPERAND |
| gm2_ideasop_3 | function, three returns | :1213 fold, fp32 `CSEL` chain | FS_OPERAND |
| gm2_ideasop_4 | c565's four-return function, normalized | `LSHIFT_AND`, one-lane fp16 `MUX` over the fp32 chain, `FRCP.f16` divides | FS_OPERAND |
| gm2_ideasop_5 | `u.xyz / u.w - v.xyz / v.w` | `FRCP.f16` of each `w`, fused | ColourForm (`divided_pair`) |
| gm2_ideasop_6 | gm2_ideasop_4 with an undivided last return | `LSHIFT_AND`, all selects fp32 | FS_OPERAND |
| gm2_ideasop_7 | `pow(max(0.0, dot(v.xyz, u.xyz)), 24.0)` | fp32 `FLOGD`/`FEXP` | ok, byte-equal |
| gm2_ideasop_8 | three `if`s on a mediump local, the `&&` first | `LSHIFT_AND`, fp16 `MUX` of pairs | FS_OPERAND (5.3: byte-equal) |
| gm2_ideasop_9 | the same, the `&&` last | `LSHIFT_AND`, fp16 `MUX` of pairs | FS_OPERAND (5.3: byte-equal) |

The references' test is `tests/mali_gm2_ideas_operand.rs` (gm2_ideasop_5
is in no test). The table's last column is the state before
fix-op-ideas; 5.4 has the state after it.

### 5.6 The `&&`'s select 32-bit too (plan #508 ideas-c565-andsel)

gm2_ideasop_6 is c565's function with the last return `n.xyz - m.xyz`.
After CSE that is the first return's `vec3(n - m)`, one `fadd`, read
widened by the chain. The outer `if` then fits the GL peephole's limit,
and its select is 32-bit as well: Mesa draws `LSHIFT_AND.v2i16` of the
two kept masks, `S16_TO_S32` of it, one `CSEL.u32.eq` per lane between the
inner chain and the widened `b - a`, and only then each lane's narrowing
(`FADD.f32 r.h0`).

`ret_chain` takes this form beside 5.4's. Which one it is follows the
last return: a divide in it (an `frcp`) is 5.4's outer `if` over the limit,
none is this one (`RetChain::wide`). `ret_chain_lane` makes 5.4's nodes in
the same order up to the inner selects, then `I2i32` of the `iand` and the
32-bit select of each lane on it, its then side the last return's widened
node, then the narrowing. The first return and the last must be one node
per lane; otherwise the lane is refused with the ColourForm text as
before, since no reference draws that. The limit itself is still not
modelled.

gm2_ideasop_6 is byte-equal (`tests/mali_gm2_ideas_andsel.rs`, which also
keeps gm2_ideasop_4 and gm2_ideas_2 on 5.4's form). A sweep of every
`tools/mali/testdata` pair (`tests/mali_corpus_diff.rs`) before and after
moves only gm2_ideasop_6 (REFUSED to EQUAL). gm2_ideaslane_1 keeps its
refusal.
