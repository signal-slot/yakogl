<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): vertex-shader uniform-type shapes no reference covers

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #402 item `ref-vsunif3`. Refusal: vertex shader "a uniform other than a
float, vec2, vec3, vec4 or mat4" (371 Fail at `8ff01055`, 362 at `37305608`).
Existing references: `deqp_vsunif_*`, `deqp_unitype_*`, `deqp_unif2_*`,
`deqp_t3gap_vsunif_*` and the rest of `deqp_*` (no `deqp_vsunif2_*` exists).

## 1. HOST-ONLY re-measure at `14e7a7421`

`tools/mali/deqp-host-measure.sh` (features osal-linux, gpu-mali,
shaderc-online, no-shader-table, report-es2; VK-GL-CTS 93bca01 from
`$CONNECTED_DEPS_DIR/VK-GL-CTS-host`) over the 463 cases of
`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055/refusals.tsv` whose text is
the vertex refusal (texts matched with and without `Valhall: `). Host first
refusal per case: 211 compile and link and now stop nowhere on the host (the
render is black, which the host cannot judge), 8 Pass, and 244 refuse:

| first refusal at the tip | cases |
|---|---:|
| vertex `ARITH` (arithmetic other than +, -, *, dot) | 110 |
| `varylink` (varying unwritten, vertex) | 53 (52 NotSupported) |
| fragment refusals (`FRAGCOLOR_LANE` 13, `unitype` fs 8, `ARITH` 8, `CONTROL_FLOW` 7, `mixprec` 5, `intval` 2, `CONST_FOLD` 2) | 45 |
| vertex `loops` | 20 |
| vertex `FMA` 5, `CONTROL_FLOW` 5, `CONST_FOLD` 3, `ATTR_FOLD` 1 | 14 |
| **vertex uniform type or precision (`unitype`)** | **2** |

So `lower-vsunif` has taken the refusal almost whole: two cases still stop at a
vertex uniform text. Both are `vs_mediump_struct`, the same
`UniformPrecision` refusal ("a vertex shader uniform that is not highp ...
that is neither an array nor a struct member,"):
`shaders.struct.uniform.nested_struct_array_vertex` and
`...nested_struct_array_dynamic_index_vertex`.

## 2. Shapes and coverage

| shape | cases | covered by |
|---|---:|---|
| `uniform S s[2]` (`S` holds `T b[3]`), constant indices | 1 | `deqp_unif2_arr_struct_array` (same source as the case, verbatim) |
| the same uniform read at `uniform int` indices | 1 | none |

The uncovered one is `deqp_vsunif3_struct_arr_dynidx` (source verbatim from the
`.qpa`, `.license` names the case). The nearest neighbours are different:
`deqp_t3gap_vsunif_nested_struct_array_dynidx` builds the struct in a local
from attributes and `uniform mediump float`s, and `deqp_vsunif_struct_dynidx`
and `deqp_unitype_vsstruct_*` hold single structs.

## 3. The reference

Mesa 26.2.1 drm-shim (`tools/mali/deqp_ref.sh ... --instrument shim`, with
`--uniform-values`). The test is `tests/mali_deqp_e/mali_deqp_vsunif3.rs`:
`refusals_pinned` runs and holds the `UniformPrecision` text; the byte-compare
`struct_arr_dynidx` is `#[ignore]`d. A lowering that takes it moves it to
`MATCHED`, removes the `#[ignore]` and the pin in the same commit.

## 4. For the planner

- The 110 cases that reach vertex `ARITH` and the 53 `varylink` ones are other
  refusals' work, as is every fragment case.
- Nothing else of this refusal needs a reference; the 371 count is a board
  count at `8ff01055`, and at the tip the host sees 2.
- The generated `.nir.sha` files of other prefixes (`nir_refs.sh`) were not
  made: the contract of this item names references, test and note only.

## 5. Lowering status (plan #402 item `lower-vsunif3`, at `b2b495b8`)

`struct_arr_dynidx` stays `DIFFERS` and `#[ignore]`d. The reason:

- **The `UniformPrecision` refusal is already gone.** `lower-vsuniarr`
  (nir.rs `vs_is_member32`) made the reference compile. So the item's
  premise, "the fp16 uniform handling", has no work left. What remains is
  addressing, not precision.
- **Mesa loads the struct array from the UBO; ours selects among pushed
  words.** Mesa (`vs.varying`, 100 words) gives each dynamic read one
  `LD_PKA.i32` at a byte offset that NIR computes and simplifies. Ours
  (122 words) pushes all 42 block words to the FAU and picks each value
  with an `ICMP_OR.u32.eq` / `CSEL.u32.eq` tree.
  - This also changes the FAU words of `vs.position`. Mesa's push (an
    `bi_opt_push_ubo` analogue) takes only the constant-offset words: the
    three ints (block words 0 to 2, `u5.w1`, `u6.w0`, `u6.w1`) and
    `s[0].b[0].a` (`u7.w0`).
- **The select tree comes from the shared front end, not from Mali.**
  `src/shaderc/online/lower.rs` `uniform_leaf` (`Expr::Index` arm, about
  :7680-7698) and `chain_read_at` (:3780-3808) turn every run-time index of
  a uniform struct array into a load per element plus `select_among`. The
  IR has no op for "a struct member at base + Σ index·stride". Mali never
  sees an address (`IrOp::LoadUniformIdx` has one index and one stride).
  - Changing that is outside this item's paths. Every back end uses
    `lower.rs`, and V3D, PowerVR and Vivante have byte-compared references
    of their own.
  - Rebuilding the address in Mali by pattern-matching nested select trees
    over pushed words is possible in principle. But with three run-time
    indices per read, it is a project of its own.
- **Matching the bytes needs more than the address.** Mesa's offsets
  (block: `ui_zero`, `ui_one`, `ui_two` at words 0 to 2, `s` at word 3,
  `S` 17 words, `T` 5 words, `vec2` 2) come out of `nir_opt_algebraic`
  in a specific shape:
  - A lone `imul` then `ishl 2` folds into one `IMUL` by the byte stride:
    `IMUL.i32 r3, u6.w1, 0x17161514.b0` is `ui_two * 20`;
    `0x44000000.b3` is `* 68`.
  - A sum of terms is shifted once (`IADD.s32` chain, then
    `LSHIFT_OR.i32 ... 0x3020100.b22`).
  - Two `imul`s of the same index combine.
    `s[ui_two-1].b[ui_two-2].b[ui_zero].y` gives `ui_two * 22`
    (`0x17161514.b2`), and the constants fold to `#0xFFFFFFAC` (-21 words).
    An `imul` and an `ishl` of the same index do not combine
    (`ui_one * 5 + (ui_one << 1)` at [0..3]).
  - Multiplications by a power of two become `LSHIFT_OR` by
    `0x1000000.b33`.
  - Terms are CSE'd across reads (`r0 = ui_one * 5` is reused at [37] and
    [42]; `r3 = ui_one * 68` at [32] and [48]).
  - The rest:
    - each fp32 word is narrowed with `FADD.f32 rN.h0, rN, -0`;
    - the arithmetic is `v2f16`;
    - the alpha chain (`float(s[..].c) + .. - ..`) stays fp32;
    - every load is scheduled after its own address, in source order.

  None of this exists in the VS path today. The integer index arithmetic
  in it is `ishl`/`iadd` of one int uniform (select.rs `ubo_offset`,
  `vec4_offset`, `idx16_offset`).

The simpler neighbour `deqp_vsunif_struct_dynidx` (`uniform S s[3]` at one
run-time index) has been `DIFFERS` for the same reason since plan #387. It
should go first: it needs the front-end address op, the partial push and
`LSHIFT_OR`/`IADD_IMM` addressing, but none of the algebraic combining.

For the planner: one design item should cover these. (1) An IR op for a
uniform struct-array member at a run-time address. The other back ends
would keep the select tree, through a back-end switch in `lower.rs`.
(2) Mali's push of only the constant-offset words of a block that is also
read indirectly. (3) The VS integer address arithmetic with the
`nir_opt_algebraic` rules listed above. Then lower `struct_dynidx` and,
after it, `struct_arr_dynidx`.

## 6. `struct_dynidx` lowered (plan #402 item `lower-vsunif-dynidx`, at `aa1a2644`)

`deqp_vsunif_struct_dynidx` is byte-equal (`MATCHED` in
`tests/mali_deqp_nir/mali_deqp_vsunif.rs`). No new IR op was needed, and `lower.rs` is
untouched; the Mali back end rebuilds the address from the select tree:

- glsl.rs `Tree::struct_array_reads` (vertex shaders only, before
  `rebalance`) finds `Bcsel(Ieq(i, 0), s[0].m, Bcsel(Ieq(i, 1), s[1].m,
  ... s[n-1].m))`, where `i` is an `int` uniform read directly and every
  `s[k].m` is a row of its own named `v[k].member` with a constant stride,
  and replaces it with `IrOp::LoadUniformIdx { base_dw, stride_dw, .. }`.
- nir.rs `uniform_idx_at` makes it `Kind::UniformIdx { stride }`, with
  `stride` in front-end dwords. 0 means an array's own element, as before.
- select.rs `struct_offset` emits Mesa's addressing: `ishl` by log2 of the
  byte stride (an `imul` otherwise), then `iadd` of the member's byte offset.
  The load is deferred to its first reader, as a vec4 element's is. The
  struct's words are no longer pushed, so the FAU words match too.

`struct_arr_dynidx` stays `DIFFERS` and `#[ignore]`d: 125 words against
Mesa's 100. Only its reads indexed directly by an `int` uniform now use
`LD_PKA`. Its computed and nested indices (`s[ui_two - 1].b[..].b[..]`) keep
the select tree, because the pass refuses any index that is not a plain `int`
uniform. Without that guard the reference was refused (`UniformIndexed`),
which would have moved its pin backwards. What it still needs, from §5:

1. Walking nested select chains (`s[i].b[j].b[k]`) into one byte address.
   The hook is the `int_uniform` and `element` checks in
   `struct_array_reads`.
2. Mesa's offset arithmetic: combining multiplies of the same index,
   constant folding, and CSE across reads.
3. Pushing only the words read at constant offsets (ours 38 FAU words,
   Mesa's 16).
4. fp16 narrowing of each loaded word, and the `v2f16` arithmetic.
