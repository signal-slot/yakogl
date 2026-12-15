<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): a colour an `if` selects (FRAGCOLOR_LANE) and arithmetic on it under a later `if`

**Status: gm2_fcsel_1..5 byte-equal; cel fs fea0 still refused, at
CMP_PAIR** (plan #367 lower-train-3 step 8, from proto-fragcolor-lane;
issues #32/#33). glmark2's cel shader (fs fea0, scene 8) sets a local colour
to constants under `if`s on its lighting and then blends it under a third
`if`. The compiler refused the colour at FRAGCOLOR_LANE ("a gl_FragColor
lane other than the varying's own lane or a constant") and the blend at
FS_OPERAND. The references are Mesa 26.2.1 on drm-shim,
`tools/mali/testdata/gm2_fcsel_1..5` (original reductions, drawn with
`--uniform-values`); the host test is `tests/mali_fragcolor_lane.rs`.

## 1. What Mesa draws

Every case compares a computed fp16 lane (`dot(Normal, Normal) >= 0.1`,
`Normal.z * Normal.z > 0.5`), so the mask is an `FCMP_OR.v2f16 .. .m1` of
one lane, read through its low half.

| Case | Shape | Mesa |
|---|---|---|
| gm2_fcsel_1 | gl_FragColor written in both arms, the colours apart in one lane | the output's per-lane stores fold the lanes the arms agree on; the one select left is a lane alone beside a constant: `MUX.v2i16 r0, u2.w0, u2.w1, r0^.h00` of the splat words 0x34CD34CD and 0x38CD38CD, then `MKVEC.v2i16 r0, 0x0.h0, r0^.h0` |
| gm2_fcsel_2 | a local colour of constants set again under an `if`, written with its alpha replaced (fea0's form) | `nir_opt_peephole_select` makes one vector `bcsel` of the local's phi, a lane the arms agree on included; `nir_lower_alu_width` splits it into lane pairs only after the last `bcsel(a, b, b)` fold: `MUX.v2i16 r1, u2.w0, u2.w1, r0.h00` of the xy words 0x34CD0000 and 0x38CD0000, and `MUX.v2i16 r0, 0x0, 0x0, r0^.h00` of z |
| gm2_fcsel_4 | a chain of two such `if`s (fea0's diffuse and outline steps) | each `if` is one vector select, its sides the constants and the earlier select: `MUX.v2i16 r2, r2^, 0x0, r1.h00` |
| gm2_fcsel_3 | the colour of _2 blended with a constant colour under a second `if` (fea0's specular step) | the blend's xy pair is `FMA.v2f16 r3, u3.w1, r2, r3^` on the local's select, then `MUX.v2i16 r2, r2^, r3^, r0.h00`. The z lane, beside the alpha, has its arithmetic folded into each side of the local's select (`fadd(bcsel(a, #b, #c), #d)` is `bcsel(a, fadd(b, d), fadd(c, d))`), that select is paired with the local's own (`MUX.v2i16 r0, u3.w0, u3.w0, r0^.h00` of 0x399A0000), and the second select reads the pair's two halves (`MUX.v2i16 r0, r0^.h00, r0^.h11, r1^.h00`) |
| gm2_fcsel_5 | the chain of _4 blended under a third `if` (fea0's colour whole) | over a chain the z lane's blend is an operation of its own, `FMA.v2f16 r2, u3.w0, r3.h00, u3.w1`, then `MUX.v2i16 r2, r3^.h00, r2^.h00, r0.h00`. The lanes of a vector select are not CSE'd with each other |

A scalar local is different: `nir_opt_vectorize` leaves its `bcsel`s one
lane each (`tools/shaders/es100/cond_sequence.frag`: `MUX.v2i16 r1, 0x0,
0x3C000000.h11, r0.h00`, `MUX.v2i16 r0, 0x3C000000.h11, 0x0, r0^.h00`, then
`MKVEC.v2i16`), which the compiler already made.

## 2. The lowering (`nir_fs.rs`)

- **The walk (`walk_if16`).** A local vector whose two sides are float
  constants (or lanes an earlier such `if` selected), apart in at least one
  lane, under an fp16 compare, becomes one select per lane, also for a lane
  the sides agree on. Those lanes are recorded in `Fs::vsel` (`is_vsel`)
  and are not CSE'd with each other. Guards: only a compare of sums and
  products of varying lanes and constants (`plain_cmp`); not a boolean's
  lanes, not a constant that is no normal fp16 value (an int's), and not a
  scalar local.
- **`vectorise`, five arms:**
  1. a constant, then a select of two constants, as a word of the colour
     (`const_select`): the select a lane alone, its constants the splat
     words, `Leaf::Lane { first: true }` (gm2_fcsel_1);
  2. two lanes of a local's select of constants (`vsel_select`): one select
     of two lanes on the compare's mask, its sides the constants' words
     (gm2_fcsel_2, _4);
  3. a second `if` that sets the local again from arithmetic on it: one
     select of two lanes, the then side the arithmetic's pair, the else
     side the local's select (gm2_fcsel_3's xy);
  4. the lane beside a constant whose arithmetic folds into each side of
     the local's select (`sides_folded`, each operation rounded to fp16 as
     `nir_opt_constant_folding` folds a 16-bit one): the pair of the two
     folded selects, then the second select of its halves (gm2_fcsel_3's z);
  5. the "computed lane then a constant" arm also takes a `vsel_select`
     lane and a `vsel_operand` lane, the one-lane blend over a chain
     (gm2_fcsel_5's z).
- **`mask_node`** makes the mask of a computed fp16 compare as a node of
  one lane, placed where its select stands (`nir_move_comparisons`).

## 3. Results

gm2_fcsel_1..5 are byte-equal in every region (words, FAU words, work
registers, preload). The five references were redrawn on a Mesa 26.2.1
drm-shim for this step and carry the words proto-fragcolor-lane reported.
Over every reference of `tools/mali/testdata`
(`tests/mali_corpus_diff.rs`, before and after) the five are the only rows
that change; `tools/mali/corpus-verdicts.txt` and
`tests/fixtures/mali_glmark2_verdicts.txt` do not move. The forms were
checked together with the varying-lane branch of step 7
(mali-varying-branch.md): a bare varying lane counts as plain in
`plain_cmp`, and vbranch_1..9 keep their verdicts.

No glmark2 scene changes: fea0 is the only glmark2 shader with an
`if`-selected vec4 colour, and its compares read lit arithmetic, which
`plain_cmp` keeps out.

## 4. Left

- **CMP_PAIR (no owner).** Mesa pairs the operands of two `if`s' compares
  (`nir_opt_vectorize` across the `if`s: gm2_nonfin_5's `max(dot(N, L),
  0.0)` as one `FADD.v2f16.clamp_0_inf` of two lanes), and two compares on
  one operand become one `FCMP_OR.v2f16`. The lone lanes of `mask_node` do
  not draw that, so such a select keeps its refusal: admitted for every
  compare, fea0 compiled (80 words) but gm2_nonfin_5 came out with one
  fusion and two `MOV`s that are not Mesa's. This is what stops fea0
  (scene 8) and ideas fs c565; gm2_nonfin_5 is its reference and
  `tests/mali_fragcolor_lane.rs` pins its refusal.
- A computed lane both arms keep, which Mesa keeps in the vector select;
  no reference draws it yet.
- Scalar locals selected on a computed compare (`cond_sequence.frag`)
  would compile Mesa's way if `cmp_node` took computed compares through
  `mask_node`; no reference case is committed for it.

## 5. ideas fs 1aca: a lone lane of a flattened early-return chain

Designed in plan #508 study-lane-ideas, lowered in fix-lane-ideas (5.5).
glmark2's ideas scene (scene 20) has a lit-lamp fragment shader, fs 1aca. It
is refused at FRAGCOLOR_LANE ("a gl_FragColor lane other than the varying's
own lane or a constant"). Its INT_VALUE step is in docs/notes/mali-ideas.md
section 4. Its whole text is `gm2_ideas_3`. The references for this step are
the original reductions `tools/mali/testdata/gm2_ideaslane_1..7`: Mesa 26.2.1
panfrost on drm-shim with `--uniform-values`, each with its `.nir.sha`. All
seven share one vertex shader, which hands over `v_eye` (a vec4 whose w can be
0.0), `v_nrm` and `v_dir`. The fragment shaders call one function of two
vec4s with three early returns (`p.w == 0.0 && q.w == 0.0`, `p.w == 0.0`,
`q.w == 0.0`, else `q.xyz / q.w - p.xyz / p.w`). This is the function c565 and
1aca share.

### 5.1 The form

After inlining and unrolling, each colour lane reaches one IR `bcsel` per
lamp and lane, nested three deep:

```text
bcsel(iand(feq(p.w, 0), feq(q.w, 0)), q.x - p.x,
      bcsel(feq(p.w, 0), -p.x,
            bcsel(feq(q.w, 0), q.x, q.x * rcp(q.w) - p.x * rcp(p.w))))
```

Here `p` is the varying `v_eye` and `q` is a uniform vec4 (in 1aca, a lamp's
position, which the struct array copies from a uniform). The masks are
16-bit fp16 compares, and the outer one is BOOL_AND's 16-bit `iand`. In our IR
all three selects are 16-bit nodes. 1aca's colour reads each lane of the chain
**alone**: normalize's dot, the reflect, and the diffuse and specular dots read
one lane at a time. So `lane_tree` (`nir_fs/lane_tree.rs`) meets the outer
`Bcsel` as a lone lane. It has an arm for a `Bcsel` on an fp16 `Fcmp` mask
(any sides) and an arm for one on an `Iand` mask whose sides are both
constants. This node has an `Iand` mask and computed sides, so it falls to the
last arm, `_ => ColourForm`.

The reductions locate it. An instrumented scratch build (not committed) gave
these verdicts:

| reference | shape | our first refusal |
|---|---|---|
| gm2_ideaslane_6 | the chain dotted with `v_nrm`: each lane read alone | FRAGCOLOR_LANE, the outer `Bcsel` in `lane_tree` (1aca's place) |
| gm2_ideaslane_7 | three lamps of a local array set from three uniforms, a loop with a constant bound, the clamped diffuse sum of each normalised chain | FRAGCOLOR_LANE, the same node |
| gm2_ideaslane_5 | _7 with the specular term (`reflect`, `pow(max(0.0, dot(r, v_dir)), 12.0)`): 1aca without its struct | FRAGCOLOR_LANE, the same node; the refused node's IR tree is 1aca's node for node |
| gm2_ideaslane_2 | the chain as the colour's rgb | FS_OPERAND: `lane_tree` → `pair_node` → `vectorise` → `cmp_node` of the `iand` mask |
| gm2_ideaslane_3, _4 | _2 normalised, a diffuse term (and a specular one) of one lamp | FS_OPERAND, the same place |
| gm2_ideaslane_1 | one early return only (`p.w == 0.0`), the colour's rgb | FRAGCOLOR_LANE in `divided_pair` (`lanes.rs`): the quotient pair as a colour, another form |

In _2.._4 the chain's x and y lanes are reached as a pair, and the pair route
refuses the `iand` mask (`cmp_node` takes only an `Fcmp`). That is ideas fs
c565's family (FS_OPERAND, study-op-ideas, docs/notes/mali-ideas.md) and not
this item's.

### 5.2 What Mesa draws

Mesa's precision differs by level of the chain (gm2_ideaslane_2's
`NIR_DEBUG=print_fs`). The function's return value is an fp32 out-parameter:
every `return` stores `f2f32` of an fp16 value, and the caller narrows the
result with `f2fmp`.

1. The first `nir_opt_peephole_select` of `gl_nir_opts` has
   `gl_nir_linker.c:94-99` limit 8. It flattens the two inner `if`s, whose
   blocks are small, into **32-bit** `bcsel`s of the `f2f32` sides. The outer
   `if` stays: its else block holds the inner selects and the divisions, more
   than 8 instructions.
2. `nir_opt_phi_precision` (`gl_nir_linker.c:101`) narrows the outer `if`'s
   phi, because its only use is the caller's `f2fmp`. The then side drops its
   `f2f32`, and the else side gets an `f2fmp` of the inner fp32 select.
3. Bifrost's peephole (`bifrost_nir.c:234-239`, limit 64) flattens the outer
   `if` into a **16-bit** `bcsel` on the 16-bit `iand`.

The NIR at selection, one lane (gm2_ideaslane_2's fs):

```text
32  %31 = i2i32 %11                    q.w == 0.0, widened (one per select, CSE'd at selection)
32  %32 = bcsel_pan %31, %3, %28       %3 = f2f32 q.x, %28 = f2f32 (q.x * rcp(q.w) - p.x * rcp(p.w))
32  %38 = bcsel_pan %37, %17, %32      %17 = f2f32 (-p.x), %37 = i2i32 (p.w == 0.0)
16  %43 = f2f16 %38
16  %46 = bcsel_pan %12, %15.x, %43    %12 = iand (16-bit), %15 = q.xy - p.xy (fp16 pair)
```

Selection, per lane (gm2_ideaslane_6's fs):

```text
FCMP_OR.v2f16.eq.m1 r4, u2.w1.h11, 0x0, 0x0        q.w == 0.0
F16_TO_F32 r5, u2.w1.h0                             q.z widened
S16_TO_S32 r6, r4.h0                                the mask widened, once for three lanes
CSEL.u32.eq r3, r6, 0x0, r3^, r5^                   inner select, fp32: q.z if q.w == 0.0, else the quotient
...
FCMP_OR.v2f16.eq.m1 r7, r2.h11, 0x0, 0x0            p.w == 0.0
S16_TO_S32 r8, r7.h0
CSEL.u32.eq r3, r8, 0x0, r3^, r6^                   middle select, fp32, else side the inner one
LSHIFT_AND.v2i16 r4, r7^.h00, 0x0.b00, r4^          the && (BOOL_AND)
FADD.v2f16 r2, u2.w1.h00, r2^.neg.h00               q.z - p.z
FADD.f32 r3.h0, r3^, 0x0.neg                        the fp32 chain narrowed
MUX.v2i16 r2, r3^.h00, r2^.h00, r4.h00              outer select, fp16, one lane
```

The facts the lowering must reproduce:

- **Arms.** `-p` and `q.xy - p.xy` are fp16 pairs (`FADD.v2f16 r6, r0.neg,
  0x0.neg`; `FADD.v2f16 r0, u2.w0, r0^.neg`), and z is a lane alone
  (`.neg.h00`). Each division is the fp16 `FRCP.f16` of the w lane, then an
  `FMA.v2f16` by its `.h00` (one per quotient pair), and the difference is the
  second quotient's `FMA.v2f16 .., r1^.neg`. Each fp32 side is `F16_TO_F32` of
  its half (`.h0` / `.h1`). A uniform side is widened straight from the FAU
  word (`F16_TO_F32 r5, u2.w1.h0`).
- **Inner selects.** These are `CSEL.u32.eq mask32, 0x0, else, then`, one per
  lane. The mask is `S16_TO_S32` of the fp16 compare's low half, one per
  compare, shared by the three lanes of that level (`select_highp.rs`'s
  `i2i32` of a 16-bit mask under a 32-bit `bcsel_pan` is the same rule,
  fbload_predif_fs_coord).
- **Outer select.** The fp32 result is narrowed with `FADD.f32 rN.h0, rN^,
  0x0.neg`. Then comes one `MUX.v2i16 dst, narrowed.h00, then.hXX, iand.h00`
  per lane. It is **not** vectorised: x, y and z are three MUXes. The then
  side is a half of the `q - p` pair (`r0.h11` for y, `r0^.h00` for x).
- **Readers.** A reader that wants pairs gets them with `MKVEC.v2i16` after
  the MUXes (gm2_ideaslane_2: the colour words; gm2_ideaslane_5:
  normalize's `MKVEC.v2i16 r4, r4^.h0, r7^.h0`). Readers that take lanes
  alone (dots, `FRSQ.f16` of a dot) read the MUX's `.h00`.
- **Several lamps (_5, _7, 1aca).** Mesa CSEs what the lamps share: `p.w ==
  0.0`, its `S16_TO_S32`, `-p`, and `p.xyz * rcp(p.w)`. Each lamp keeps its
  own `q.w == 0.0`, its quotient and its `LSHIFT_AND`. The three chains are
  scheduled side by side: all the inner CSELs, then the middle ones, then
  each lamp's narrowing and MUXes.

### 5.3 The rule (fix-lane-ideas)

1. **Mark the levels.** When the walk flattens a function's early-return
   chain whose result is a returned value (an fp32 out-parameter at the
   front end), the selects that Mesa's first peephole round makes (inner
   `if`s whose sides fit `PEEPHOLE_LIMIT_GL`) are **fp32**: a `bcsel` of
   widened sides on the `i2i32` of the fp16 mask. The outermost `if` of the
   chain is **fp16** when the first round leaves it (its side over the limit)
   and `nir_opt_phi_precision` narrows it. That is the case when its only
   reader is the caller's narrowing, which a mediump caller always does.
   Today all three are 16-bit nodes. They need a width the walk records, or a
   rewrite in the fragment pipeline, before `lane_tree`. A chain whose outer
   `if` also fits the limit is fp32 at every level and narrowed once
   (gm2_ideaslane_1: three `CSEL.u32.eq`, then `FADD.f32 r.h0`).
2. **A `lane_tree` arm** for a lone lane of the fp16 outer `Bcsel` on a
   16-bit `Iand` mask with computed sides: the mask `LSHIFT_AND.v2i16` (the
   existing `iand` arm's two `Fcmp` nodes), the then side's lane, the else
   side as the fp32 chain narrowed (`FADD.f32 .h0`), `P::Op(Bcsel, ..)` of
   one lane. Extend the existing constant-sides `Iand` arm rather than adding
   a parallel one.
3. **A one-lane fp32 select** below it: `CSEL.u32.eq` of `S16_TO_S32` of the
   compare, with `F16_TO_F32` of each fp16 side. Take this from
   `select_highp.rs`'s widened-mask code, so the mask is widened once per
   compare and CSE'd over the lanes and lamps.
4. **Pairs of the arms.** `-p`, `q - p` and the quotients stay fp16 pair
   operations. Each lane of the chain reads its half; it does not get an
   operation of its own.

The checks are byte-equality of gm2_ideaslane_6 first (one lamp, lone lanes),
then _7 and _5. `tests/mali_int_value_ideas.rs` pins 1aca's and
gm2_cf_constloop_struct_fs's FRAGCOLOR_LANE, so the fix moves those pins and
regenerates 1aca's line of `tests/fixtures/mali_glmark2_verdicts.txt` in its
own commit.

### 5.4 What stays refused (at design time)

- gm2_ideaslane_2..4 (a pair of the chain's lanes through `vectorise`) stay
  FS_OPERAND. That is c565's form, study-op-ideas. The arm of 5.3 takes the
  lone lane only.
- gm2_ideaslane_1: the quotient pair as the colour (`divided_pair`) is a
  form of its own, with no owner.
- A chain whose outer `if` is under another kept `if`, a chain with no
  `iand` at the top, and a select whose fp32 result is read at fp32 (a
  highp caller) have no reference here.
- 1aca's struct array and loop add no form: once unrolled, they are 1aca's
  node for node in gm2_ideaslane_5.

### 5.5 The lowering (`nir_fs/early_return.rs`)

- **Where.** `lane_tree`'s arm for a `Bcsel` on a 16-bit `Iand` of two fp16
  compares takes computed sides when `early_return_chain` holds: the else
  side is `bcsel(a, .., bcsel(b, .., x))` on the `&&`'s own two compares,
  `x` no select, the then side not a constant. The walk is unchanged: the
  three selects stay 16-bit IR nodes, and the widths of 5.3 step 1 are
  made in the pair graph.
- **The fp32 chain (`wide_side`).** Pair nodes marked `Pairs::wide`, one
  lane each, CSE'd among themselves (`wide_node`): `I2i32` of the
  compare's node (`S16_TO_S32 .h0`), `F2f32` of each side's fp16 lane
  (`F16_TO_F32`, the half the operand names: `u2.w0.h1`, `r1.h1`), the
  32-bit `Bcsel` (`CSEL.u32.eq`), and the outer else side's `F2f16`
  (`FADD.f32 r.h0`). `op` (`operands.rs`) emits them through `wide_row`.
  The mask is widened once per compare, shared by the lanes and lamps.
- **Pairs under the chain.** `-p`'s x and y are one vector negation
  (`neg_pair`: `FADD.v2f16 r6, r0.neg, 0x0.neg`, z alone once the unread w
  is dropped); a uniform's aligned pair is a quotient's dividend
  (`early_return_quotient` in `divided_pair`: `FMA.v2f16 r1, u2.w0, r4^.h00,
  r1^.neg`); a vector lane whose partner is `Undef` is an operation of its
  own (`undef_partner`, the shared quotient of _7). These two hold only
  once a chain's node is in the graph; elsewhere the refusals stay
  (deqp_fcr4_mat3_mat3_mul_* keep theirs).
- **`mates`.** A lane of a mated pair that the pair's own `vectorise`
  builds alone is its own tree (`mate_open`), not the pair again (1aca's
  `dif` products, which were a `LaneCycle` defect once the lanes compiled).

Results, over every reference of `tools/mali/testdata` (`tests/mali_corpus_diff.rs`,
before and after; only these rows move):

| reference | before | after |
|---|---|---|
| gm2_ideaslane_6 | FRAGCOLOR_LANE | byte-equal |
| gm2_ideaslane_7 | FRAGCOLOR_LANE | compiles, differs: each lamp's quotient difference `q.xy / q.w - p.xy / p.w` is two lone `FADD.v2f16` of halves, where Mesa fuses one `FMA.v2f16 r4, u3.w0, r4^.h00, r1.neg`; the normalize and dot tail differs after that |
| gm2_ideaslane_5 | FRAGCOLOR_LANE | FS_OPERAND: an operation second in a sum (`Op` at `AddB`) |
| gm2_ideas_3 (1aca) | FRAGCOLOR_LANE | the pair graph's 255 nodes (`MAX_PAIR_NODES`) |

The glmark2 fixture moves 1aca's line the same way. The test is
`tests/mali_gm2_ideas_lane.rs`.

### 5.6 Left after the lowering

- **1aca: more than 255 pair nodes.** Three lamps, each with three lanes
  of chain, normalize, reflect and pow, fill the pair graph before the
  colour's last words (only four of its 255 nodes are dead). The graph's
  node index is a `u8` in every pair node and leaf (`P::Op(_, [u8; 3])`,
  `Leaf::Part { x: u8 }`, ...): widening it is its own change, across the
  pair-graph files. No owner yet.
- **Then FS_OPERAND.** gm2_ideaslane_5 (1aca without its struct) stops at
  an operation second in a sum, the lamps' terms summed; 1aca is expected
  to meet it once the graph is wider. That is the family of c565's
  FS_OPERAND (fix-op-ideas, docs/notes/mali-ideas.md).
- **_7's quotient pairs.** Fusing `q.xy * rcp(q.w) - p.xy * rcp(p.w)` into
  one `FMA.v2f16` per lamp (the pair route of `lane_tree` does not take a
  lane of the loop's shared quotient) would make _7 byte-equal and save
  pair nodes.
- gm2_cf_constloop_struct_fs keeps FRAGCOLOR_LANE at another form
  (`vectorise`'s last arm); gm2_ideaslane_1..4 keep their refusals (5.4).

