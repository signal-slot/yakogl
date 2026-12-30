<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): the CONTROL_FLOW kept-loop shapes (cflow2): what Mesa draws and how the lowering is shaped

The fragment shapes of the CONTROL_FLOW and kept-loop host refusals whose
Mesa 26.2.1 references are `tools/mali/testdata/deqp_cflow2_*`, and the
lowerings in `src/shaderc/online/mali/nir_fs.rs` that give Mesa's words for
the kept-loop ones (with the loop cap's words, below). Plan #435 item
`cflow2-lower` (issue #11251, ROADMAP stage 5), following the design read
`cflow2-design`; the letters A to L are that read's.

**HOST-ONLY.** The references are the G610 drm-shim's (item `cflow2-refs`,
`tools/mali/deqp_ref.sh`). The tests are `tests/mali_deqp_nir/mali_deqp_cflow2.rs` (through
the GL entry points) and `src/shaderc/online/mali/cflow2_tests.rs` (word by
word with `CapEdit`). No board ran for this note and it states no board
result.

## 1. The shapes

| | Reference | Source shape | State |
|---|---|---|---|
| A | `dw_uncont` | `do { res = res.yzwx; continue; } while (++i < n);` | lowered (section 3) |
| B | `ubreak_dw` | `do { res = res.yzwx; if (i == m) break; } while (++i < n);` | lowered (section 4) |
| H | `kept_for_nested` | `for (i < a) for (j < b) res = res.yzwx;` | lowered (section 5) |
| I | `kept_while_nested` | H with `while (i++ < a)` loops | lowered (section 5) |
| K | `dw_tricky1` | `do { res = coords; do res = res.yzwx; while (++j < a); } while (++i < b);` | lowered (section 6) |
| C | `struct_condassign` | `if (u > 0.0) s = S(..);` of a struct with an `int` member | refused (section 7) |
| D | `fo_basic10` | an `if` whose sides read varyings | refused (section 7) |
| E | `rnd_cond79` | nested `if`s, the colours differ under a 32-bit mask | refused (section 7) |
| F | `rnd_cond12` | an `if` on `ivec2 != ivec2` | refused (section 7) |
| G | `kept_idx_struct` | a kept `for` carrying a struct local | refused (section 7) |
| J | `kept_dw_seq` | two inner do-whiles in sequence in an outer one | refused (section 7) |
| L | `kept_idx_tmparr` | a kept loop reading a 40-element local array | blocked (section 7) |

All of them are mediump fragment shaders: the vertex shaders compile as
before and are Mesa's words.

## 2. The loop cap and how the kept shapes are compared

Every lowered shape is a loop Mesa keeps. The walk adds its pass counter to
each kept loop (`loop_cap_limit`: the pre-header's `IADD_IMM.i32.reconverge
rc, 0x0, #0x1000`, the header's `IADD_IMM rc, rc^, #0xFFFFFFFF` and
`ICMP_OR.s32.lt.m1 rs, rc, 0x0, 0x0`, OR-ed into the head test). That is a
deliberate deviation from Mesa (`docs/notes/mali-loop-board-failures.md`), so
these programs cannot be byte-equal to the expect.json. They are compared
the way `deqp_loops_*` are: `check_deqp_loop` with a `CapEdit` list, which
inserts the cap's words into Mesa's and rewrites the words the cap moves
(a register, a branch offset, the `.reconverge` the counter's start takes,
the third source of the head compare). Every other word, and the vertex
regions, the FAU words and the facts, are compared as they are.
`tests/mali_deqp_nir/mali_deqp_cflow2.rs` checks through the GL entry points that the
only difference is the fragment program's length.

## 3. A: a body-level `continue`

The front end ends a `do .. while` body's `continue` with a copy of the test
(`Lower::lower_continue`) and then still puts the test after the body, so
the body is: the work, the test, `continue`, the test again. The second test
never runs. `walk_kept_loop` refused at the bare `continue` (no unrolled loop
was open).

Mesa's NIR has the test once and no `continue`: one kept do-while, the words
of `deqp_loops_fs_dowhile_uni` with the bound's `IMUL.i32`.

The lowering: `live_body` cuts a kept loop's body at its first body-level
`continue`. What follows it cannot run, so this is exact for every loop
form. The same cut gives the `for` and `while` forms (`deqp_loops2_fs_*_
unconditional_continue`, step LP1 of `docs/notes/mali-loops2-lowering.md`),
where the copy before the `continue` is the `for` step.

## 4. B: `if (c1) break;` before the tail test

`do { ..; if (c1) break; ..; } while (c2);` has two exits. Mesa's
`opt_loop_merge_terminators` (nir_opt_loop.c) makes them one terminator at
the tail, `ior(inot(c2), c1)`, the later condition first:

```text
ICMP_OR.u32.eq.m1   c1 = i == one*ui_one
IADD_IMM.i32        ++i
ICMP_OR.s32.ge.m1   !c2 = i >= one*ui_three
LSHIFT_OR.i32       !c2 | c1
BRANCHZ             to the exit
MKVEC.v2i16 x2      res on the back edge
```

`kept_loop` refused to keep the loop (the break was not its only control
node), so the walk unrolled it and refused the break's ladder.

The lowering:

- `break_before_tail` takes a body of instructions, one `if (c1) break;`,
  instructions, and the tail test, nothing else. It refuses when an
  instruction between the two stores a local that something outside the
  loop reads: after the merge those instructions run before either exit,
  so the exit would see the stored value.
- `kept_loop` keeps such a loop when neither condition folds.
- `walk_nodes` walks the break's `if` as the merged terminator: the
  instructions between, the tail's inverse compare, then `ior(!c2, c1)`.
- The cap's stop is OR-ed into `c1`: `ior(compare, x)` is the condition
  form the selection takes. So the cap costs one more `LSHIFT_OR` here, a
  word the `CapEdit` list adds.

The same shape is `deqp_loops2_fs_do_*_conditional_break` and
`deqp_res_fs_unrolled_break`.

## 5. H, I: one mediump kept loop in another

`walk_kept_loop` refused any mediump kept loop that was nested, or came
after another (step S6 of `docs/notes/mali-deqp-loops.md` section 9.5). The
highp walk already nests kept loops (`intloop_divnest`), and the mediump
phis are pairs (`Fs::pair16`). With the refusal lifted, Mesa's form comes
out. The tests stand at the top. The inner counter's start and the
`MOV.i32` copy of `res.zw` are in the outer header, and the copy back is on
the outer back edge.

The rule, `walk_kept_loop`'s `nested`, is narrow:

- The outer loop holds exactly one loop, at its body's level, and that loop
  holds none.
- Its body stores no float local outside the inner loop. Where it does
  (`deqp_loops2_fs_*_nested_tricky_dataflow_*`, a `for` outer loop setting
  `res = coords` after its head test), Mesa's words have a `U16_TO_U32` of
  the pair and other copies. The walk gives other words there, so that
  stays refused.
- Every float local the inner loop stores is a `vec4` stored whole
  (`floats_whole`). Scalars' lone fp16 phis are another form: Mesa pairs
  them across locals (`deqp_idxloc_fs_struct_uni_nested_array`). Refused.
- The inner loop is the first loop since the outer one, and no unrolled
  loop is open around it.

Loops in sequence (two top-level kept loops, or two inner ones) stay
refused.

## 6. K: a do-while opening with its inner loop

`kept_loop` read a body's first control node as its head test, so an outer
do-while whose body opens with the inner loop was not kept. The walk
unrolled it and refused its tail `if`. Now a mediump do-while is kept when:

- its body is instructions and exactly one loop, then the tail test
  `if (c) {} else break;`,
- `c` is a run-time value.

The nesting rule of section 5 allows a float stored before the inner loop
in this form only (K's `res = coords`, which Mesa also leaves before the
inner loop). The outer tail test is then the usual head-test path (`BRANCHZ
+1` over the back edge, `BRANCHZ -16`). The `do_while` nests of loops2
(`fs_do_*_nested`, `fs_do_uni_nested_tricky_dataflow_1`) are the same shape.
`fs_do_*_nested_tricky_dataflow_2` set `coords = res` after the inner loop
and stay refused.

## 7. What is left

- **C, D, E, F: a 32-bit select at the join.** Mesa selects the colour's
  fp32 lanes with `CSEL.u32.eq` (a varying lane as loaded, an `int`
  uniform, an fp32 constant), widening a 16-bit compare mask with
  `S16_TO_S32` first and converting an fp16 side with `F16_TO_F32` (F). It
  narrows at the colour store with `FADD.f32 rX.h0, r, 0x0.neg`, then
  `MKVEC`. `walk_if16`'s `sel` has only the `MUX.v2i16` route on 16-bit
  lanes. Also missing:
  - D needs a varying load to pass the "ALU work only" peephole test.
  - E needs a 32-bit mask accepted as the condition when the colours
    differ.
  - F needs the any-of over `ivec2 !=` as chained `ICMP_OR`s.
  - The narrowing at the store is the colour program's (`Leaf::MkInt` /
    `Leaf::WideInt` already narrow a struct local's int lane,
    `deqp_fclres_struct_local_int`). This is one design across those
    pieces and the colour program, not done here.
- **G**: a struct local's float lane gets a 16-bit phi though its value
  before the loop is fp32 (`walk_kept_loop`'s phi width). Mesa keeps all
  of them 32-bit, then selects with C's 32-bit `CSEL`. It needs the walk
  to know that a lane is a struct member's, which nothing records yet
  (the front end lays struct locals out in `lower.rs`).
- **J**: two inner loops in sequence in the outer do-while, `j` carried
  from the first into the second (`MOV.i32.reconverge` between them).
  With the sequence allowed, the walk's words differ from Mesa's in the
  copies between the inner loops, so it stays refused.
- **L**: Mesa keeps the 40-element array in scratch memory (`STORE.i16` and
  `LOAD.i16` at `thread_local_pointer`, the FAU's scratch word). The frame
  builder has no scratch (`LocalStorage::default()`), and the compiler has
  no scratch load or store and no scratch size in its record. That is its
  own item (compiler plus frame builder), shared with
  `deqp_loops2_fs_idx_tmp_vec4_cd`.

## 8. Re-measuring

`src/shaderc/online/mali/cflow2_tests.rs` builds the expect.json compare
with `CapEdit` lists. A changed walk shows up there as a word list with both
disassemblies. Classify each differing word first: a cap word, or a word
the cap moved (a register, an offset, a `.reconverge`, the head compare's
third source). Only then rewrite the list. A difference of any other kind
is a real one. The lists in that file were made that way and checked
against the reference text one word at a time.
