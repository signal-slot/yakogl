<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): the shader NIR, step 1 (straight-line float shaders in Mesa's pass loop, shadow mode)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `193e8cae7`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**Status: built, and the default of a `gpu-mali` build** (issue #11251).
The cfg `mali_snir` (`src/shaderc/mali_snir_cfg.rs`, `MALI_SNIR_DEFAULT`)
puts the path in every `gpu-mali` build that does not name the cargo feature
`mali-old-walks` (`mali-shader-nir` turns it on whatever else is named).
The old walks are the fallback: a program the path refuses is compiled by
them, and a `mali-old-walks` build has them alone (sections 7.1 and 7.4).
This note began as the design of step 1 (issue #11253), and where it says
"shadow mode" or "step 1" it tells that design: the data structure, the
generated tables, the translation from the front end's IR, the pass list,
the bridge to the existing back half and the cut into steps for the first
item of recommendation (C) in `mali-compiler-road-to-es2.md` (its section
4.4, item 2).

- **Tip:** origin/main `92b2601d5` (2026-11-23). Our `file:line` sites are at
  that commit, under `src/shaderc/online/mali/` unless the path says
  otherwise.
- **Mesa:** 26.2.1, paths relative to the Mesa tree (`src/...`), the tree
  `tools/mali/build_pan_shc.sh` makes (`MESA_PAN_TREE`). Sizes are `wc -l`
  of the file, comments included.
- **Measured here:** only counts made with `grep` and with Mesa's own Python
  (`nir_opcodes.py`, `nir_algebraic.py`, read through
  `tools/mali/gen_blend_nir_rules.py`'s loader). Nothing was built or run.
  Every size in lines or days for our code is an **estimate**, marked so.
- **The goal of the whole front half** (M1 to M5) is in the road note. This
  note is about step 1 only, but section 2 fixes the structure in its final
  form so that M2 (int and bool), M3 (precision) and M4 (control flow) add
  passes and translation rules, not a second structure.

## 0. Decisions in brief

1. **A new module, `src/shaderc/online/mali/snir/`** ("shader NIR"). It is
   compiled only with `cfg(any(test, feature = "host-test"))` until a stage
   class moves to it (section 7.4), so the product binary does not change
   before then.
2. **The structure is Mesa's**: SSA defs with bit size and component count,
   ALU (with `fp_math_ctrl`), `load_const`, `undef`, intrinsic, tex, phi and
   jump instructions, blocks in a control-flow tree, and **use lists as
   intrusive doubly linked lists in Mesa's order** (section 2). Indices into
   arena vectors, never pointers.
3. **One generator, `tools/mali/gen_nir_tables.py`**, replaces
   `gen_blend_nir_rules.py`. It writes the opcode table, the three algebraic
   passes' tables and the constant folding of every reachable opcode, all
   from Mesa's own Python files, and the gate compares the committed output
   with a fresh run (section 3).
4. **`blend_nir.rs` is the seed and is then replaced**: its passes and its
   nir_search port move to `snir/`; blend shaders become the first user of
   `snir/` (4,103 keys byte-equal before the old files are deleted).
5. **The translation** takes `ir::Module` after only the two GLSL-IR passes
   (`do_rebalance_tree`, `reassociate_constant` without its fold), with the
   precision tables kept through them (#11266). It undoes the front end's
   early lowerings where Mesa does them later, from a small per-value
   **origin table** the front end adds (section 4.4), and it refuses any
   value whose class is `Prec::Unknown`. For M3 it makes Mesa's `f2fmp` /
   `f2f32` conversions from the per-value classes on each edge (section 4.6,
   from #11254's answer in `docs/notes/mali-precision-frontend.md`).
6. **Pass order is Mesa's**, from `preprocess_shader` in the GLSL linker to
   the start of `bi_compile_variant_nir`. A pass step 1 does not port is
   replaced by a **guard**: the shader is refused (not compiled differently)
   when the pass's trigger is present (section 5).
7. **The bridge** is a new selector `snir/select.rs` that transcribes
   `bi_emit_instr` and calls the existing `emit.rs` rows. Four early BIR
   passes Mesa runs and the back half lacks (`bi_lower_swizzle`,
   `bi_opt_copy_prop`, `bi_opt_constant_fold`, the first `bi_opt_cse`) are
   ported and run only for the new path (section 6).
8. **Shadow mode** compiles every committed reference through both paths in
   a host test. The rule is **"equal or refused, never differ"** for the new
   path, at two checkpoints: the NIR at selection (against Mesa's printed
   NIR) and the words (against `*.expect.json`). A stage class moves when the
   criteria of section 7.3 hold (section 7). A test's REFUSED list checks
   only that rule (`tests/mali_ref/mod.rs` `unlowered_change`): it never
   pins which gap refuses a program, nor that a program is still refused.
   Such a pin is a fact two parallel compiler changes share, and main was
   red several times when one change moved a program the other's
   test pinned (issue #33791).
9. **19 steps** of 2 to 6 days (estimate), 5 to 7 lanes in parallel after
   the first week (section 8). The first engine number is the 4,103 blend
   keys (step S8); the first shader number is "vertex shaders whose NIR at
   selection is Mesa's" (step S12 once S7, S9a and S10a are in).

## 1. Step 1: what it covers

**The class.** A stage is in step 1's class when all of these hold. The
classifier (`snir/scope.rs`, step S10a) reads `ir::Module`
(`src/shaderc/online/ir.rs:860-935`):

| Condition | Why |
|---|---|
| `m.body` holds only `Node::Instr` (no `If`, `Loop`, `Break`, `Continue`, `Return`, `ir.rs:556-570`) | one block; control flow is M4 |
| every value is float (`ValueKind`, `ir.rs:361`); no `ConstI32`, `ConstBool`, compare, `B2f`, `Bcsel`, int op | int and bool are M2 |
| no `LoadUniformIdx`, no `LoadLocal`/`StoreLocal` with an index (`ir.rs:476-505`) | indirect access is M2/M4 |
| `m.has_prec()` and every float value and local is `Prec::High` (`ir.rs:839-856`, `:965-1016`); no uniform declared `mediump` or `lowp`; no value `Prec::Unknown` | precision is M3; `Unknown` is always a refusal (section 4.6) |
| no `Tex`, `TexSize`, `Discard` | look-ups are step S14 (after step 1); discard is M4 |
| no `gl_FragCoord`, `gl_FrontFacing`, `gl_PointCoord` | sysval lowering comes later; an invariant output is taken (`exact`, section 4.3) |

The link is no condition: `nir_opt_varyings` is ported (`snir/opt_varyings.rs`)
and the pipeline links the two translated stages itself
(`pipeline/link.rs` `link_stages`), so its motion and constants are its own, not
facts taken from the old path (#25284).

**The structure is still the final one.** Step 1 builds one block (plus the
empty end block Mesa always has), no phis, no derefs with an index. But the
types and lists of section 2 hold blocks, phis, jumps, 1-bit and 16-bit
values and every opcode from the first commit, so M2 to M4 only add code.

**How many references are in the class (estimate).** A `grep` over the
committed pairs at the tip (each `tools/mali/testdata/<name>.expect.json`
with a `.vert` and a `.frag`; comments stripped; the patterns are a rough
classifier, not the real one):

| Pairs | Count |
|---|--:|
| committed reference pairs | 1,575 |
| no control flow, `?:`, int, bool, struct or dynamic index in either stage | 691 |
| of those, vertex shader without `mediump`/`lowp` | 405 |
| of those, both stages without `mediump`/`lowp` | 100 |
| of those, and no `texture` call | 79 |

So step 1's number is mostly vertex shaders (about 400). A fragment shader
of dEQP-GLES2 is usually `mediump`, and Mesa computes it at 16 bits; that
waits for M3. These counts are an upper bound: the regular expressions do
not see gl_FragCoord, invariance or link facts.

## 2. The data structure

### 2.1 What Mesa has, and what of it decides the words

| Mesa | `src/compiler/nir/nir.h` | What the order of the words depends on |
|---|---|---|
| `nir_instr`: list node, block, type, `pass_flags`, `index` | `:1004-1022`; the types `:991-1002` | instruction order in the block list |
| `nir_def`: `uses` list, `index`, `num_components`, `bit_size`, `divergent` | `:1056-1080` | the use list order; `index` is set when the instruction is inserted (`impl->ssa_alloc++`, `nir.c:1241-1256`) |
| `nir_src`: tagged parent (instruction or `nir_if`), `use_link`, `ssa` | `:1082-1092` | an `if` condition is a use in the same list |
| `nir_alu_src` (src + swizzle), `nir_alu_instr` (def, op, `no_signed_wrap`, `no_unsigned_wrap`, `fp_math_ctrl`, srcs) | `:1250-1262`, `:1609-1643` | `fp_math_ctrl` excludes and feeds rules (`nir_search.c:332-335`, `:423`) |
| `nir_intrinsic_instr`, `nir_tex_instr`, `nir_load_const_instr`, `nir_jump_instr`, `nir_undef_instr` | `:2059-2082`, `:2624-2773`, `:2904-2910`, `:2975-2981`, `:2985-2988` | const indices (base, range, align, wrmask, io semantics, ...) are printed and select words |
| `nir_phi_instr`: def + list of `nir_phi_src` (pred block, src) | `:2990-3011` | phi sources in list order |
| `nir_cf_node`, `nir_block` (instr list, successors, **predecessors as an ordered `util_dynarray`**, idom, dominance), `nir_if`, `nir_loop`, `nir_function_impl` | `:3393-3472`, `:3652-3662`, `:3754-3776`, `:3907-3949` | block order; predecessor order |

The use-list rules, which every pass that walks uses inherits:

- **Insert** (`nir_instr_insert`, `nir.c:1265`): `add_defs_uses`
  (`nir.c:1258-1262`) appends each source, in source order, to the **tail**
  of its def's list (`add_use_cb`, `nir.c:1231-1238`), then numbers the defs.
- **Rewrite one source** (`nir_src_rewrite`, `nir.h:4873-4880`): unlink, then
  append at the tail of the new def's list.
- **Rewrite all uses** (`nir_def_rewrite_uses`, `nir.c:1739-1745`): walk the
  old list in order (if-uses included) and rewrite each, so they arrive at
  the new list's tail in the old order.
- **Remove** (`nir_instr_remove_v`, `nir.c:1369`; `remove_defs_uses`,
  `:1363`): unlink each source.

`nir_search` visits uses in list order (`add_uses_to_worklist`,
`nir_search.c:603-615`), and so do copy_prop, the vectoriser, `opt_move` and
the use-count conditions (`is_used_once`). This is why the order must be
Mesa's.

### 2.2 Ours: `snir/mod.rs` and `snir/shader/`

The types are in `snir/mod.rs`; the methods of `Shader` and `Builder` are in
`snir/shader/`, one file per topic (creation, use lists, insertion,
control-flow editing, dominance, ...).

Rules from the crate (`src/shaderc/online/arena.rs:3-17`, `ir.rs:30-34`): no
heap, everything in the scratch arena (4 MiB, `store.rs:87`), indices not
pointers, running out of scratch is a refusal (`MaliError::OutOfScratch`).

```text
DefId(u32), InstrId(u32), SrcId(u32), BlockId(u32), CfId(u32), VarId(u32)

Def    { instr: InstrId, index: u32, comps: u8, bits: u8,   // bits: 1, 8, 16, 32, 64
         first_use: SrcId, last_use: SrcId }                // doubly linked, Mesa's order
Src    { def: DefId, parent: Parent, prev_use: SrcId, next_use: SrcId,
         swizzle: [u8; 16] }                                // ALU sources only read the swizzle
Parent = Instr(InstrId) | If(CfId)
Instr  { block: BlockId, prev: InstrId, next: InstrId, pass_flags: u8,
         kind: Kind, srcs: (first SrcId, count), def: Option<DefId> }
Kind   = Alu { op: NirOp, fp_math_ctrl: u8, nsw: bool, nuw: bool }
       | LoadConst { values: (first, count) }               // u64 per component, as nir_const_value
       | Undef
       | Intrinsic { op: NirIntrinsic, const_index: [i32; 9] } // Mesa's 9 slots (nir.h:2031), by nir_intrinsic_info order
       | Tex { op, dim, dest_type, texture_index, sampler_index, src_types: (first, count), ... }
       | Phi                                                // srcs in Mesa's list order; each with its pred
       | Jump { kind: Break | Continue | Return | Halt | Goto | GotoIf }
       | Deref { .. }                                       // var and array derefs; step 1: var only
Block  { cf: CfId, first: InstrId, last: InstrId, succ: [BlockId; 2],
         preds: (first, count) /* ordered, as util_dynarray */, idom: BlockId, index: u32 }
Cf     = Block(BlockId) | If { cond: SrcId, then_: CfList, else_: CfList }
       | Loop { body: CfList, cont: CfList, control, do_while, partially_unrolled, .. }  // do_while: section 4.7
Var    { mode: FunctionTemp | ShaderIn | ShaderOut | Uniform, comps, bits, precision, location, name }
Impl   { body: CfList, end_block: BlockId, ssa_alloc: u32, valid_metadata: u32 }
```

What each choice answers:

- **Use lists are linked lists, not sequence numbers.** `blend_nir.rs`
  stamps each source with a sequence number and rebuilds a list by scanning
  the whole block and sorting (`blend_nir.rs:193-198`, `:291-357`). That is
  exact but O(n) per query, and it caps a value at 48 uses
  (`MAX_USES`, `:67`). A shader has thousands of values; Mesa's list is O(1)
  per insert and remove. The linked list also holds `if` uses, which a
  per-block scan cannot see.
- **`Def::index` is Mesa's**: given at insertion from `Impl::ssa_alloc`
  (`nir.c:1241-1256`), renumbered only where Mesa calls
  `nir_index_ssa_defs` (`bifrost_compile.c:4420`). The printer renumbers for
  comparison anyway (section 7.2), but #11255 may find a pass that reads it.
- **`fp_math_ctrl` per ALU instruction.** `glsl_to_nir` sets it per
  expression (`glsl_to_nir.cpp:2145-2614`: `fneg`, `fabs` and the compares
  add `preserve_inf`, `fsat`/`fmin`/`fmax`/`feq`/... add `preserve_nan |
  preserve_inf`) and to `exact | preserve_nan | preserve_inf` for an
  assignment to an invariant or precise variable (`:1899-1902`). nir_search
  skips a pattern whose `fp_math_ctrl_exclude` meets it and carries it into
  the replacement (`nir_search.c:332-335`, `:423`). The blend engine ignores
  it, which is right only because a blend shader has none
  (`gen_blend_nir_rules.py:31-35`).
- **No precision field per value.** Mesa has none either: `lower_precision`
  works on GLSL IR before NIR, and NIR sees 16-bit values, `f2fmp`/`i2imp`
  conversions, a variable's `precision` and `io_semantics.medium_precision`.
  M3 therefore adds translation rules (section 4.6) and the pass
  `nir_lower_mediump_io`, not a field (`Var::precision` is there from the
  start; `nir_lower_mediump_vars` does not run on panfrost, 4.6).
- **Booleans are 1-bit defs** (M2): `bits == 1`, as `nir_def::bit_size`.
- **Opcodes are a generated enum `NirOp`** (all 446 of `nir_opcodes.py`,
  counted with Mesa's Python), with a generated info table (section 3). A
  hand enum like `blend_nir.rs:73-94` (17 opcodes) does not scale.
- **Intrinsics are a generated enum `NirIntrinsic`** of the subset the
  translation and the ported passes make (from `nir_intrinsics.py`), with
  the const-index slots in `nir_intrinsic_info` order, so the printer prints
  them as Mesa does.
- **Derefs exist but stay small.** Step 1 needs a variable deref only, for
  function-temp locals (constructors, section 4.5). Array derefs come with
  M2/M4.

The API is Mesa's, by name, so that a ported pass reads like its C:
`instr_insert(cursor, i)`, `instr_remove(i)`, `src_rewrite(s, d)`,
`def_rewrite_uses(old, new)`, `def_rewrite_uses_after(old, new, after)`,
`foreach_use(d)`, `foreach_use_including_if(d)`, `def_is_unused`,
`Cursor::{Before, After}{Instr, Block, CfNode}`, a `Builder` with
`fp_math_ctrl` and the cursor. Capacities grow (arena vectors), so the fixed
`MAX = 256` of `blend_nir.rs:63` goes away.

**The printer (`snir/print.rs`)** writes `nir_print_shader`'s instruction
lines (`32x4   %1 = @load_input (...) (base=..., ...)`, as in
`tools/mali/testdata/fbload_fbload.stderr:21-50`), normalised as in section
7.2. It is part of step S1 because every later test compares through it.

### 2.3 What step 1 builds of it

One `Impl`, body = one block, the end block, no `If`/`Loop`, no phis, no
jumps. Function-temp variables and var derefs exist only until the
one-block `nir_lower_vars_to_ssa` (step S6b) removes them. `NirOp` values
outside the reachable set (section 3.3) are a refusal when a builder makes
one.

## 3. The blend engine and the generator: kept, widened, replaced

### 3.1 What exists

- `blend_nir.rs` (2,902 lines): one block, 17 opcodes (`:73-94`), use order
  by sequence numbers (`:193-357`), and transcriptions of copy_prop
  (`:745`), dce (`:784`), cse (`:842`), vectorize (`:989`), lower_alu_width
  (`:1187`), constant_folding (`:1239`, with `eval` for its opcodes at
  `:1064`), opt_move (`:1256`), shrink_vectors (`:1518`),
  load_const_to_scalar (`:1535`), the fp class analysis
  (`:1566-2048`, a subset of `nir_range_analysis.c`), nir_search
  (`:2102-2655`: items, conditions, matching, replacement, worklist) and the
  pass order (`:2666-2738`).
- `blend_nir_rules.rs` (2,246 lines, generated): 179 + 24 + 4 = 207
  transforms.
- `tools/mali/gen_blend_nir_rules.py` (319 lines): loads Mesa's
  `nir_opt_algebraic.py` and `bifrost_nir_algebraic.py` with Mesa's parser
  (`:127-147`), keeps the automaton items built only of `SHADER_OPS`
  (`:43-47`), evaluates rule conditions from a string table (`CONDITIONS`,
  `:61-...`), fails on what Rust does not hold (`:26-35`).
- The gate re-runs it and compares (`tools/check.sh:3186-3190`).

### 3.2 What happens to each

| Piece | Fate | Where it goes |
|---|---|---|
| `blend_nir.rs` structure (`Instr`, `Src.seq`, `Nir`) | **replaced** by section 2 | `snir/mod.rs` |
| its passes (copy_prop ... load_const_to_scalar) | **widened**: all opcodes, structure-aware, Mesa's use lists | `snir/opt_*.rs` (steps S6a, S6b) |
| its nir_search port and fp class | **widened**: all generated items and conditions, bit-size rules of `construct_value`, the comm-expression limit | `snir/search.rs`, `snir/fp_class.rs` (step S5) |
| its pass order `optimize` | **replaced** by the full pipeline; the blend shader runs the same functions | `snir/pipeline/` (S7) |
| `blend_nir::build` (the blend NIR) | **kept**, rewritten onto `snir::Builder` | `blend_nir.rs` shrinks to the builder (S8) |
| `blend.rs` (selection, `finish`) | **kept**, reads `snir` | S8 |
| `blend_nir_rules.rs`, `gen_blend_nir_rules.py`, the check.sh row | **deleted** in the commit that switches blend to `snir` (S8b); the new generator's row replaces the row | `tools/check.sh` |

### 3.3 The new generator: `tools/mali/gen_nir_tables.py`

One script, one loader (the existing `load`, `gen_blend_nir_rules.py:127-147`),
four outputs, all committed, all `#![cfg_attr(rustfmt, rustfmt_skip)]` with
the generated-file header the old one has (`:283-299`):

| Output | From (Mesa) | What |
|---|---|---|
| `snir/opcodes.rs` | `src/compiler/nir/nir_opcodes.py` (2,158 lines) | `NirOp` (446), per op: name, `num_inputs`, `output_size`, `input_sizes`, output and input `nir_alu_type`, algebraic properties (commutative, associative, selection, ...), and the search-op mapping of `nir_search.c:76-147` (unsized conversions) |
| `snir/rules_opt.rs`, `rules_late.rs`, `rules_bifrost.rs` | `nir_opt_algebraic.py` (4,458 lines) `optimizations`, `late_optimizations`; `src/panfrost/compiler/bifrost/bifrost_nir_algebraic.py` (233 lines) `algebraic_late`; parsed by `nir_algebraic.py` (1,669 lines) | per pass: items, item-to-rules, rules in Mesa's order, search/replace node trees with `fp_math_ctrl` exclude/add, expression and variable conditions |
| `snir/fold.rs` | the `const_expr` of each op in `nir_opcodes.py`, rendered as `nir_constant_expressions.py` (686 lines) renders C | `fn eval(op, bit_size, srcs) -> Option<[u64; 16]>` for every reachable op |
| `snir/intrinsics.rs` | `src/compiler/nir/nir_intrinsics.py` | `NirIntrinsic` subset and its index slots (section 2.2) |

**Sizes measured with Mesa's parser (all transforms, before any filter):**

| Pass | Transforms | Automaton items | Search opcodes | Distinct condition strings | Conditions the old table does not know (transforms) | Max comm. expressions |
|---|--:|--:|--:|--:|--:|--:|
| `nir_opt_algebraic` | 2,935 | 1,973 | 224 | 176 | 158 (640) | 61 |
| `nir_opt_algebraic_late` | 487 | 477 | 92 | 53 | 31 (165) | 5 |
| `bifrost_nir_lower_algebraic_late` | 98 | 75 | 41 | 3 | 0 | 2 |

Search and replace trees together are 29,875 + 5,269 + 822 nodes. Mesa's
generated `nir_opt_algebraic.c` in the build tree is 51.9 MB, nearly all of it
transition tables. That decides the next points.

**Widening rules:**

1. **Conditions are evaluated, not looked up.** The widened script reads
   the option values of `bifrost_compile.h:80-160` for arch 10 (the
   `bifrost_nir_options_v9` table that `pan_compiler.c:94-97` returns for
   arch 9 and 10) into a dict. A tiny evaluator of C boolean expressions
   (`!`, `&&`, `||`, `&`, `==`, `!=`, `>=`, parentheses, `options->x`,
   `gpu_arch`, `is_kraid`, `info->stage`, and the float-controls helpers with
   GL's execution mode 0) then gives each rule's condition. An expression it
   cannot parse stops the generation (exit 1), as today. This replaces the
   per-string table (`gen_blend_nir_rules.py:61-108`), which knows 18 of 176
   strings. Stage-dependent conditions (`info->stage`) become a per-rule
   stage mask, not a constant.
2. **Pruning by a reachable opcode set.** A committed list
   `tools/mali/snir_ops.txt` names the opcodes the translation and the ported
   passes may create. The generator closes it under every enabled rule's
   replacement and keeps only items built of reachable opcodes (the blend
   script's rule, `:165-178`, made general). The closure is emitted as
   `REACHABLE`, and `snir::Builder` refuses an opcode outside it, so a pruned
   item can never be missing a match. M2 to M4 add names to the list.
3. **States are item bitsets, not Mesa's state numbers.** An instruction's
   state is the set of items it matches; nir_search revisits uses only when
   the state changes (`nir_algebraic_update_automaton`,
   `nir_search.c:617-639`). Mesa's numbered states are distinct item sets, so
   "the number changed" is "the set changed". The blend engine already relies
   on this (`blend_nir.rs:2164-2166`, 256 bits). With up to 1,973 items the
   set is 31 `u64` words a def (about 250 bytes; 2,000 defs make 0.5 MB of
   scratch, an estimate). No transition table is emitted. Mesa's own, made
   by our generator from the same rules, is about 3 MB for
   `nir_opt_algebraic` (4,361 states, 1.2 million entries). Instead the
   table lists each operation's items in groups by their first child
   (`Pass::key_groups`, a few kilobytes), and the automaton passes over a
   group whose child the first source is not. What is left of the automaton
   then is a small part of a compile's instructions, the most the 3 MB
   could save; the matching of the rules, which no table shortens, is more.
4. **Mesa's limits, not ours.** `NIR_SEARCH_MAX_COMM_OPS` is 8
   (`nir_search.c:32`): an expression with `comm_expr_idx >= 8` is never
   swapped (`:364`) and a search tries `1 << min(comm_exprs, 8)` orders
   (`:658`). The old script refused more than 8 (`:26-31`); the new one
   emits the index and the engine applies Mesa's rule.
   `NIR_SEARCH_MAX_VARIABLES` is 24 (`nir_search.h:32`), so `Match::vars`
   becomes 24, not 32.
5. **Conditions map to enums.** The expression conditions (6 new names in
   `nir_opt_algebraic`, 1 in `_late`) and variable conditions (29 and 6 new
   names) become `Cond`/`VarCond` variants. A condition the engine does not
   evaluate yet stays `Unknown`: a match that reaches it refuses the shader,
   as in `blend_nir.rs:2111-2135`.
6. **Constant folding of every reachable opcode.** For each op and bit size
   the generator renders the `const_expr` into Rust the way
   `nir_constant_expressions.py` renders C: typed `src0..src3`, `dst`,
   `bit_size`, with GL's execution mode 0 folded in
   (`nir_is_rounding_mode_rtz(...)` and `nir_is_denorm_flush_to_zero(...)`
   are false). 151 of the 446 const expressions are statement blocks
   (`fadd`, `fmul`, `ffma`, `f2f16`, `f2i32` among them) and they call about
   100 distinct helper names. A small translator for the C subset (`if`,
   `else`, assignment, `? :`, casts, calls) is part of the script; helpers
   are hand-written once in `snir/fold_helpers.rs`, reusing
   `src/shaderc/online/mesa_fold.rs` (Mesa's libm bits,
   `mali-libm-fold.md`) and `select::f16_rtne`. `f2i32` sets `poison` for
   out-of-range inputs; the fold keeps that flag as Mesa's
   `nir_opt_constant_folding` reads it (not checked how, see section 9).
   An op whose expression the translator cannot render gets `None`, and
   folding it refuses the shader.
   **Rule for the libm functions the folds call** (`snir/fold_libm.rs`,
   issue #11929): translate each one from an MIT original (CORE-MATH, or
   Arm's optimized-routines, release v26.07) and name it in `NOTICE`
   entry 14; run glibc 2.44 for the bits the result must equal, never
   translate a glibc file that carries only the LGPL-2.1-or-later header.

**How the gate proves the committed files are the generator's.** The new
row replaces `tools/check.sh:3186-3190` and runs on `MESA_PAN_TREE`:
`python3 -I tools/mali/gen_nir_tables.py "$MESA_PAN_TREE" --out <dir>`, then
`cmp` of each output with the committed file. A second check proves the
folds: a C file `tools/mali/nir_fold_vectors.c`, built inside the Mesa tree
like `pan_shc.c`, calls Mesa's `nir_eval_const_opcode` for every reachable
op on a fixed grid of inputs (zeros, signed zeros, ones, denormals, NaN,
infinities, a seeded random set) and prints `op bits inputs -> output`. The
committed `tools/mali/testdata/nir_fold_vectors.txt` must equal its output,
and a Rust test (`snir/fold.rs` tests) must give the same outputs. The
existing pattern for both is the blend reference row (`check.sh:3170-3185`).

## 4. The translation from `ir::Module`

### 4.1 Mesa's chain before `bifrost_preprocess_nir`

For an ES 2 GLSL program on panfrost, in order (the SPIR-V twin of this chain
is transcribed in `tools/mali/pan_shc.c`, `:124-338`):

1. **GLSL IR** (`src/compiler/glsl/glsl_parser_extras.cpp`):
   `do_common_optimization` (`:2577-2614`: `do_tree_grafting`,
   `do_rebalance_tree`, `do_algebraic`, ...), `lower_precision` (`:2491`),
   then `glsl_to_nir` (`:2539`; `glsl_to_nir.cpp:175`).
2. **The linker** (`gl_nir_link_glsl`, `gl_nir_linker.c:3738`):
   `gl_nir_inline_functions` (`:3961`, body `:142-151`), `prelink_lowering`
   (`:4111`, body `:1394-1466`) with `preprocess_shader` (`:1310-1391`:
   `nir_lower_global_vars_to_local` and `nir_lower_var_copies` `:1359-1360`,
   `nir_lower_mediump_vars` `:1364`, `nir_opt_constant_folding` `:1390`),
   `gl_nir_link_varyings` (`:4115`), which runs `gl_nir_opts` per shader
   (`gl_nir_link_varyings.c:4175`; the loop is `gl_nir_linker.c:46-130`),
   `nir_link_varying_precision`, then the varyings' final places:
   `remove_unused_shader_inputs_and_outputs` (`gl_nir_link_varyings.c:3917-3935`:
   a varying not paired becomes a local), the first stage's unused inputs
   (`:4224-4225`), and `assign_final_varying_locations` (`:3769-3915`, called at
   `:4299-4303`): the varyings, paired at temporary places by
   `assign_initial_varying_locations` before the SSA point (VAR0 + the pair's
   index, component 0), are sorted (packing class, then vec4, vec2, scalar,
   vec3) and packed by component, and `gl_nir_lower_packed_varyings`
   (`:3895-3911`, with `nir_lower_pack`) rewrites a varying that shares a slot
   it cannot keep into `packed:` variables. None of these is a `NIR_PASS`, and
   the packing comes after the SSA point, not before it. Then
   `gl_nir_lower_optimize_varyings`
   (`gl_nir_link_varyings.c:4331`; body `gl_nir_linker.c:1480-1527`):
   `nir_lower_io_passes` (`nir_lower_io.c:1418-1476`: outputs to temporaries
   `:1453`, `nir_lower_io` `:1468`, constant folding `:1474`) and
   `nir_opt_varyings_bulk` with `gl_nir_opts` as its clean-up callback.
3. **st/mesa** (`src/mesa/state_tracker/st_glsl_to_nir.cpp`):
   `st_link_glsl_to_nir` (`:438`): dead variables (`:529`),
   `st_nir_lower_wpos_ytransform` (`:554`), `nir_lower_system_values`
   (`:559`), `st_glsl_to_nir_post_opts` (`:569`, body `:236-366`:
   `st_nir_lower_builtin` `:285`, `nir_opt_intrinsics` `:366`),
   `st_finalize_nir` (`:374`, body `:723-760`: `nir_lower_tex` `:739`,
   `st_nir_lower_uniforms` `:701-720` = `nir_lower_io` of uniforms with the
   packed layout and `nir_lower_uniforms_to_ubo`).
4. **The driver at create time** (`panfrost_create_shader_state`,
   `src/gallium/drivers/panfrost/pan_shader.c:500`): `nir_lower_fragcolor`
   (`:555-562`), `pan_preprocess_nir` (`:566`; `src/panfrost/compiler/pan_compiler.c:111-130`:
   `bifrost_preprocess_nir` then `nir_lower_tex`),
   `nir_lower_indirect_derefs_to_if_else_trees` (`:568`), `nir_lower_io`
   (`:570`), constant folding (`:577`), the vertex varying layout
   (`:583-591`).

Then section 5 (`bifrost_preprocess_nir` onward).

### 4.2 What our front end has already done that Mesa does later

Each must not be done twice; where the front end did it early, the
translation puts back what Mesa has at that point, or step 1 refuses.

| Done early by our front end | Where | Mesa does it at | Rule for the translation |
|---|---|---|---|
| `a - b` is `fadd(a, fneg(b))` | `lower.rs:6210-6216` | `fsub` from `glsl_to_nir.cpp:2382-2384`, lowered by `(('fsub', a, b), ('fadd', a, ('fneg', b)))` (`nir_opt_algebraic.py:2379`) in the first `nir_opt_algebraic` | emit `fsub` where the origin table says "subtraction" (4.4) |
| `a / b` is `fmul(a, frcp(b))`; `a / literal` is `fmul(a, 1/literal)` folded | `lower.rs:5934-5961`, `:6225-6232` | `fdiv` from `glsl_to_nir.cpp:2423-2425`, lowered by `nir_opt_algebraic.py:1905` (`lower_fdiv`), then folded | emit `fdiv(a, b)` (with the literal, unfolded) where the origin table says "division" |
| `m * v` is `fmul` + `ffma` chain in Mesa's column order (`MatOrder::MesaGlsl`) | `ir.rs:195-209` | `lower_mat_op_to_vec.cpp:165-178` gives `mul` + `add`; the fusion is `nir_opt_algebraic_late` | emit `fmul` and `fadd` in that order (no `ffma`): GLSL ES 1.00 has no `fma()`, so every `Ffma` of the IR is a front-end fusion |
| built-ins expanded its own way (`mix` as `ffma(t, b - a, a)`, `step` as `b2f(!(x < e))`, `smoothstep`, `normalize`, ...) | `builtin_call.rs:860-1000` (`mix` `:954-961`, `step` `:977-986`) | `builtin_functions.cpp` (9,685 lines) bodies, inlined in GLSL IR; `mix` is `lrp` (`glsl_to_nir.cpp:2576-2577`), lowered by `nir_lower_flrp` | expand from the origin table with Mesa's bodies (step S10c); the walks recognise shapes instead (`nir.rs:4985-5100`: `is_mix`, `is_cross`, `is_reflect`, `vs_smoothstep_tail`), which is the fragile route this design leaves |
| constant expressions folded (`eval.rs`, `fold.rs`, `mesa_fold.rs`) | front end | GLSL `ast_to_hir` folds constant expressions; NIR folds the rest in `nir_opt_constant_folding` | keep the front end's folds of GLSL constant expressions; anything else it folded is an open question (Q1, section 9) |
| functions inlined | `ir.rs:26-27` | `gl_nir_inline_functions` at link | nothing: one `main` either way (parameter copies vanish in `nir_lower_vars_to_ssa`) |
| `do_rebalance_tree`, `reassociate_constant` | `glsl.rs:187-188` | GLSL IR (`glsl_parser_extras.cpp:2604-2605`) | keep: run before the translation |
| `reassociate_constant`'s fold "in place, fp32 as NIR computes it" | `glsl.rs:24-30` | the swap in GLSL IR, the fold in NIR | the new path's entry does the swap only (a flag on `glsl::passes`) |
| three NIR rules on negated constants (`neg_products`, `neg_compares`, `neg_zero_compares`) and the `ilt` ladders (`ilt_trees`) | `glsl.rs:150`, `:190-192` | `nir_opt_algebraic`; `nir_lower_indirect_derefs_to_if_else_trees` | not run for the new path: the generated rules do them at Mesa's time |

### 4.3 What the IR has lost

| Lost | Effect | Step 1 answer |
|---|---|---|
| the built-in call (name and arguments) behind an expansion | Mesa's body and its fp_math_ctrl cannot be rebuilt from the expansion in general | origin table (4.4) |
| `-` and `/` as operators | see 4.2 | origin table |
| the GLSL expression tree, as `lower_precision` reads it | M3 | not lost for precision: #11254 found that the front end applies the class rule on the syntax tree and records it per instruction and per slot (`docs/notes/mali-precision-frontend.md` section 0); the conversions are not in the IR and the translation makes them (4.6) |
| precision tables after `mali/glsl.rs` | `glsl::passes` empties `Module::prec`/`local_prec` when it rewrites, and rebalances trees Mesa leaves alone (Mesa rebalances after `lower_precision`) | dependency: #11266 (being fixed) keeps the tables through the passes; the translation reads the module after `glsl::passes` and assumes it landed |
| invariance spread to temporaries (`propagate_invariance`, `glsl_parser_extras.cpp:2597`, `:2612`) and so `exact` (`glsl_to_nir.cpp:1899-1902`) | wrong `fp_math_ctrl` on an invariant output's tree | rebuilt on the translation's output (`src/shaderc/online/nir/from_ir/invariant.rs`): the propagation over the assignments' variables, `do_mat_op_to_vec`'s temporaries left fast math, then `exact` on each assignment to an invariant variable; refused beside a user-defined function call |
| which GLSL variable a local was (a user variable or a constructor's temporary) | none in one block: both become SSA | none |
| when a constant appeared (folded early vs folded by NIR) | instruction positions during the loop | Q1 |
| that a loop is a GLSL `do`/`while` | `nir_opt_loop` peels a do/while loop's initial break, which Mesa does not | not lost: `ir::Node::Loop::do_while` (4.7) |

### 4.4 The origin table (front end change, step S10b)

A new optional per-value table in `ir::Module`, beside `prec` and `lanes`
(`ir.rs:884-930`), with the same rule for passes that rebuild the module
(empty table = unknown = the new path refuses):

```text
Origin = Plain
       | Sub                         // this Fadd is `a - b`; src[1] is the Fneg
       | Div { literal: Option<u32> } // this Fmul is `a / b`; the literal before its reciprocal
       | MatVec                      // this Ffma/Fmul is a matrix product's term
       | Builtin { id: BuiltinId, args: (first, count) }   // the call's result; args are ValueIds
```

- Other back ends do not read it, so their words cannot move. Their gate rows
  prove it (the rule of #11251).
- Three shapes are lowered in a form of their own when the table is asked
  for, because Mesa keeps what the shared form drops: a structure returned
  by a function (`UserCall::ret_run`), a void function's return before its
  end (`UserCall::ret_flag`), and a run-time index into a uniform array of one
  structure (a select between two reads of it). The front end's test
  `the_table_moves_nothing_else_on_the_reference_pairs` names every
  reference stage that moves.
- #11254 found that precision needs no such table (the classes are already
  recorded, `docs/notes/mali-precision-frontend.md` section 0), so the
  origin table serves only the operator and built-in identity. Its rows
  must not disturb `Module::prec`: an origin is a second property map by
  the same `ValueId`, under the same rebuild rule.
- Fallback if the front end change is refused: recognition of the front
  end's expansions in the translation (as the walks do). It is listed as
  risk R2 because it is lossy.

### 4.5 Translation rules (step S10a)

The translation walks `m.body` in order. That order is the GLSL source order
Mesa's front end emits too (`nir.rs:12-14`).

| IR | Shader NIR |
|---|---|
| `ConstF32` | `load_const`, 32-bit, the IR's lane count, at the place of the value's first use (Q1) |
| `Alu(op, srcs)` | the `nir_op` of `glsl_to_nir.cpp`'s case for the GLSL operation (`fadd`, `fmul`, `fdot2..4` for `Fdot*` `:2557-2558`, `frcp`, `frsq`, `fsqrt`, `fexp2`, `flog2`, `fsin`, `fcos`, `ffloor`, `fceil`, `ftrunc`, `ffract`, `fsign`, `fmin`, `fmax`, `fneg`, `fabs`), each source an ALU source with the IR swizzle, `fp_math_ctrl` as `glsl_to_nir.cpp:2145-2614` sets it for that case; `Sub`/`Div`/`MatVec`/`Builtin` origins as 4.2 says |
| `LoadInput { Attrib }` (VS) | `load_input` with Mesa's io semantics and `dest_type` (the form after `nir_lower_io`; Q3 is whether the deref form must exist first) |
| `LoadInput { Varying }` (FS) | `load_interpolated_input` + `load_barycentric_pixel`, as `nir_lower_io` with `nir_lower_io_use_interpolated_input_intrinsics` makes it (`pan_shader.c:570-571`) |
| `LoadUniform { dword_off, comps }` | `load_ubo(0, offset)` as `st_nir_lower_uniforms` + `nir_lower_uniforms_to_ubo` make it (packed storage, `PackedDriverUniformStorage`), with the offsets of `select::UboLayout` (`select.rs:290-470`) |
| `StoreOutput` | `store_deref` to the output variable; the outputs are copied at the end of `main` by the `nir_lower_io_vars_to_temporaries` model (`nir_lower_io.c:1453`), then `store_output` |
| `LoadLocal`/`StoreLocal` (no index) | `load_deref`/`store_deref` of a function-temp variable; a masked store first swizzles its value as `glsl_to_nir.cpp:1934-1947` does; a whole store of a deref or constant is a copy (`:1903-1913`) lowered as `nir_lower_var_copies` does (`gl_nir_linker.c:1360`) |

The constructor is the case that needs locals in step 1: the front end
builds `vec4(v.xyz, 1.0)` as a local with one masked store per argument
and a load (`lower.rs:5667-5700`), as Mesa's GLSL IR does. Mesa's
`nir_lower_vars_to_ssa` then makes a `vec4` of the new and old lanes at each
masked store (`nir_lower_vars_to_ssa.c:736-750`), an `undef` standing for a
lane never written. The one-block port of that pass (S6b) gives the same
`vec`s and `undef`s.

`glsl::passes` gets an entry for the new path: `ilt_trees` and the three
negated-constant rules off, `reassociate` without its fold (4.2). The old
entry does not change. Both entries keep the precision tables once #11266
has landed.

### 4.6 Precision: what the translation does now (step 1) and for M3

From #11254 (`docs/notes/mali-precision-frontend.md`, not yet on main at the
tip; branch `issue/11254`):

- **`Prec::Unknown` is a refusal**, in step 1 and after, as `ir.rs:850-853`
  asks. Five front-end sites record it on purpose (that note's section 2.2):
  the folded reciprocal (`lower.rs:5937-5958`), a shared pinned constant
  (`lower.rs:5990-6000`), a constant passed into `pow`/`asin`/`acos`, a
  run-time index into a folded mediump constant array, and an unevaluated
  `?:` condition. A module without tables (`has_prec()` false) is refused
  whole.
- **Step 1** takes only stages whose float values and locals are all
  `Prec::High` (section 1), so it makes no conversion.
- **M3**: Mesa's conversions are not in the IR; they follow from the classes
  on each edge. For each source edge whose producer and user classes differ,
  the translation emits what `lower_precision` leaves in GLSL IR and
  `glsl_to_nir` turns into NIR: `f2fmp` into a Medium tree and `f2f32` out of
  it, with the 16-bit arithmetic in between. The edge rules (constants,
  built-in results, temporaries, calls, storage) are that note's section 1
  table, one row each, and become translation rules one by one.
- **NIR-level precision passes for panfrost**: `nir_lower_mediump_vars` does
  not run (it needs `int16`, which panfrost has off;
  `gl_nir_linker.c:1362-1365`, `pan_screen.c:591`), and panfrost calls no
  `nir_fold_16bit_*`. `nir_lower_mediump_io` (`bifrost_nir.c:914-916`) does
  run; its output-store rule was only read in #11254, not probed. So M3
  ports `nir_lower_mediump_io` and the 16-bit paths of the passes already in
  section 5 (vectorize width 2, `nir_lower_bit_size`, `pan_nir_fuse_io_cvt`),
  not `nir_lower_mediump_vars`.

### 4.7 The do/while flag of a loop

Mesa's `nir_loop` has a `do_while` flag (nir.h:3766). It changes no
semantics: the loop's body already ends in its test. But one pass reads
it:

- **The writers.** `ast_to_hir` sets `ir_loop::do_while` for a GLSL
  `do B while (c)` and for nothing else (ast_to_hir.cpp:7418-7421; a
  `for`, a `while` and the loop around a `switch`, :7032, keep it
  false: an `ir_instruction` is zero-allocated, ir.h:119); glsl_to_nir copies it to the `nir_loop` (glsl_to_nir.cpp:793).
  `nir_opt_loop` sets it on the loop it has peeled
  (`opt_loop_peel_initial_break`, nir_opt_loop.c:492, ported in
  `snir/opt_loop.rs`). `nir_clone` and `nir_serialize` copy it
  (nir_clone.c:619, nir_serialize.c:1894/1911; `snir/clone.rs` copies
  it, the line has no serialize). spirv's `vtn_structured_cfg.c:1234`
  is not on our path.
- **The one reader.** `should_peel_initial_break` returns false for a
  do/while loop (nir_opt_loop.c:366-368). Without the flag, a do/while
  whose body starts with `if (c) break;` looks like a `for` loop's head
  test and is peeled (intloop_contloops, #25249). No other pass of Mesa
  26.2.1 reads the flag (a grep of `do_while` over `src/compiler` and
  `src/panfrost`).

How the flag travels:

1. **Front end.** `ir::Node::Loop` has `do_while: bool`. `lower.rs` sets
   it for `Stmt::DoWhile` only; the `while`, `for` and `switch` loops set
   false. A pass that rebuilds a loop keeps the flag (`cfdead.rs`,
   `mali/glsl.rs`, `lodkey.rs`, `vivante/wide128*.rs`,
   `powervr/unroll.rs`); a pass that only reads loops ignores it. No old
   walk and no other back end reads it, so their words do not move (the
   powervr, vivante and v3d corpus and library tests are the check).
2. **Translation.** `CfKind::Loop::do_while` is the flag in the shader
   NIR. The translation (`src/shaderc/online/nir/from_ir/`) still refuses control flow; when
   M4 builds a `Node::Loop` it sets `do_while` from the node, as
   glsl_to_nir.cpp:793 does.
3. **The reader of Mesa's prints.** `nir_print.c` `print_loop` does not
   print the flag, so `parse.rs` reads every loop with `do_while` false
   and cannot know better from the text: after
   `nir_lower_continue_constructs` (glsl_to_nir.cpp:192) a do/while loop
   prints the same as `while (true) { B; if (!c) break; }`. A path that
   reads loops only from Mesa's print (the stream tools without a source,
   `parse::check` cases) has the flag false; a case that needs it sets it
   on the shader read (`Shader::loop_flags_mut`).
4. **The measure.** The pipeline tests read Mesa's `ssa` print, but they
   also compile the pair's sources with our front end (for the link,
   `pipeline_tests.rs` `link_places`). From that module they take the
   loops in preorder with their depths (`loops_of`). Preorder is the
   order glsl_to_nir visits the `ir_loop`s, and so the order of the
   `loop`s in the print; both have the functions inlined. When the two
   lists have the same depths in the same order, each print loop gets
   the flag of its module loop (`mark_do_while`), before the pipeline
   runs, for both stages of a pair. When they do not match and the module
   has a do/while loop, the pair is refused by name ("the print's loops
   are not the front end's"): the flag would be a guess. When they do not
   match and there is no do/while loop, nothing is set. Over the 2,702
   pairs no stage had a mismatch (2026-12-06).

## 5. The pass list, in Mesa's order

Classes: **S1** step 1 ports it (it changes a straight-line float shader);
**N** it does nothing on step 1's class, so step 1 skips it, with a **guard**
that refuses the shader when the pass's trigger is present; **M2/M3/M4/L**
needed later (L = the link, `nir_opt_varyings`). A pass that appears again
later in the order is listed once, at its first place, with the other places.

### 5.1 Link and state tracker (section 4.1, items 2 and 3)

| # | Pass | Mesa file (lines) | On a straight-line float shader | Class |
|---|---|---|---|---|
| L1 | `nir_lower_global_vars_to_local`, `nir_lower_var_copies` | `nir_lower_global_vars_to_local.c` (106), `nir_lower_var_copies.c` (143) | copies of whole locals become load + store | S1 (in the translation, 4.5) |
| L2 | `nir_lower_mediump_vars` | `nir_lower_mediump.c` (895), `gl_nir_linker.c:1362-1365` | not called on panfrost (it needs `int16`, off: `pan_screen.c:591`; `mali-precision-frontend.md` section 3) | none, never ported |
| L3 | `gl_nir_opts` loop: `nir_lower_vars_to_ssa`, `nir_remove_dead_variables`, `nir_opt_find_array_copies`, `nir_opt_copy_prop_vars`, `nir_opt_dead_write_vars`, `nir_lower_alu`, `nir_lower_pack`, `nir_opt_copy_prop`, `nir_opt_remove_phis`, `nir_opt_dce`, `nir_opt_loop`, `nir_opt_if`, `nir_opt_dead_cf`, `nir_opt_cse`, `nir_opt_peephole_select` (limit 8), `nir_opt_phi_precision`, `nir_opt_algebraic`, `nir_opt_constant_folding`, `nir_opt_undef`, `nir_opt_peephole_select` (limit 0, discard), `nir_opt_loop_unroll` (32 iterations, `bifrost_compile.h:140`); after the loop `nir_lower_flrp`, `nir_lower_var_copies` | `gl_nir_linker.c:46-130` | vars_to_ssa makes the constructors' `vec`s; copy_prop, dce, cse, algebraic and folding change the code; the rest find nothing in one block (no phis, ifs, loops, arrays) | S1: vars_to_ssa (one block), copy_prop, dce, cse, algebraic, constant folding, undef, flrp. N with guards: the if/loop/phi/array passes (trigger: any `If`, `Loop`, phi or array deref). `nir_lower_alu` and `nir_lower_pack`: N, guard on `imul_high`/`umul_high` and pack ops |
| L4 | `nir_link_varying_precision` | `nir_linking_helpers.c` (1,599) | each varying takes the lower precision of its two declarations, at the temporary places | S7/S7b: ported (`io_link::link_varying_precision`, `_fs`) |
| L4b | `remove_unused_shader_inputs_and_outputs`, `assign_final_varying_locations` with `gl_nir_lower_packed_varyings` and `nir_lower_pack` | `gl_nir_link_varyings.c:3769-3935`, `gl_nir_lower_packed_varyings.c` (1,050) | an unpaired varying becomes a local; each varying moves from its temporary place to its final place (sorted vec4, vec2, scalar, vec3, packed by component); a varying sharing a slot it cannot keep is rewritten into `packed:` variables | S7d: ported (`link_varyings::assign_final_varying_locations`, places from `link_varyings::Placement::places`, S10e); S7e: the `packed:` rewrite ported (`snir/lower_packed_varyings.rs`) |
| L5 | `nir_lower_io_passes` (starting with `nir_sort_variables_by_location` of the stage's varying variables, `nir_lower_io.c:1448-1451`) + `nir_opt_varyings_bulk` (+ `gl_nir_opts` again on progress) | `nir_lower_io.c` (1,518), `nir_opt_varyings.c` (6,283) | the varying variables sorted by location; outputs copied at the end; dead outputs removed; constants and uniform expressions moved across stages | S1 for the sort (`io_link::sort_variables_by_location`), the IO form and dead-output removal (taken from the program's link facts, applied at this place, then the L3 loop again); L for the rest: ported (`snir/opt_varyings.rs`, run on the two translated stages by `pipeline/link.rs` `link_stages`); the classifier's guard on `moved` and vertex constants is gone (#25284) |
| L5b | `gl_nir_link_uniforms`: `update_array_sizes` | `gl_nir_link_uniforms.c:196-272, 1624-1662` (called `gl_nir_linker.c:4177`) | a 1D uniform array is shrunk to the last element the program's stages reference | S7f: ported (`link_uniforms.rs`); the other stage's table is a link fact |
| L6 | `st_nir_lower_wpos_ytransform`, `nir_lower_system_values` | `nir_lower_wpos_ytransform.c` (332), `nir_lower_system_values.c` (836) | nothing without gl_FragCoord, ddy or sysvals | ported (`lower_wpos_ytransform.rs`: gl_FragCoord gets +0.5 and the flip by the state uniform `gl_FbWposYTransform`, placed by `io_link::lower_uniforms` at the next vec4 after the uniforms; a `ddy` source times its x), `lower_system_values.rs`; gl_SamplePosition refused |
| L7 | `st_nir_lower_builtin`, `nir_opt_intrinsics` | `st_nir_lower_builtin.c` (262), `nir_opt_intrinsics.c` (768) | nothing without built-in uniforms (`gl_DepthRange`) or subgroup ops | N, guard: a built-in uniform |
| L8 | `nir_lower_tex` (st), `st_nir_lower_uniforms` (`nir_lower_io` uniform, `nir_lower_uniforms_to_ubo`) | `nir_lower_tex.c` (1,904), `nir_lower_uniforms_to_ubo.c` (168) | uniforms become `load_ubo` | S1 for uniforms (the translation's form, 4.5); tex N (no look-ups) |

### 5.2 Driver, create time (section 4.1, item 4), and `bifrost_preprocess_nir`

All in `src/panfrost/compiler/bifrost/bifrost_nir.c` (1,312 lines) unless
named.

| # | Pass | Mesa file (lines), call site | On a straight-line float shader | Class |
|---|---|---|---|---|
| D1 | `nir_lower_fragcolor` | `nir_lower_fragcolor.c` (101), `pan_shader.c:559` | gl_FragColor becomes `FRAG_RESULT_DATA0` store | S1 (FS) |
| P1 | `nir_split_var_copies` | `nir_split_var_copies.c` (109), `:404` | nothing (copies already lowered) | N |
| P2 | `nir_lower_terminate_to_demote` (FS) | `nir_lower_terminate_to_demote.c` (116), `:416` | nothing without discard | N, guard: discard (M4) |
| P3 | `nir_lower_halt_to_return`, `nir_lower_returns` | (28), `nir_lower_returns.c` (312), `:423-424` | nothing without return | N, guard: `Return` (M4) |
| P4 | `nir_lower_global_vars_to_local` | (106), `:427` | nothing | N |
| P5 | `bi_optimize_loop(allow_copies)` | `:202-276`, called `:429` | see 5.4 | S1 |
| P6 | `nir_lower_var_copies` | (143), `:431` | nothing | N |
| P7 | `nir_lower_tex` (pan) | `nir_lower_tex.c` (1,904), `pan_compiler.c:118-129` | nothing without look-ups | N, guard: tex (S14) |
| D2 | `nir_lower_indirect_derefs_to_if_else_trees` (io) | (258), `pan_shader.c:568` | nothing | N, guard: indexed IO (M2/M4) |
| D3 | `nir_lower_io`, `nir_opt_constant_folding` | (1,518), `pan_shader.c:570-577` | the IO form (already made by the translation) | S1 (translation) |
| D4 | varying layout (`pan_varying_collect_formats`, `pan_build_varying_layout_compact`) | `pan_shader.c:583-591`; `pan_nir_collect_varyings.c` (448) | the VS varying layout the FS takes | S1, reusing `select::generic_layout` (`select.rs:151`) |

### 5.3 Driver, compile time, and `bifrost_postprocess_nir` (`:864-1093`)

| # | Pass | Mesa file (lines), call site | On a straight-line float shader | Class |
|---|---|---|---|---|
| C1 | `panfrost_nir_remove_fragcolor_stores` | `pan_nir_remove_fragcolor_stores.c` (32), `pan_shader.c:141` | removes stores past `nr_cbufs` (1 for gl_FragColor) | S1 (FS) |
| C2 | `panfrost_nir_lower_res_indices` | `pan_nir_lower_res_indices.c` (269), `pan_shader.c:180` | UBO/texture indices to the driver's tables | S1 for UBO indices |
| C3 | image passes (`pan_nir_lower_image_64bit`, `nir_lower_image_atomics_to_global`, `pan_nir_lower_buf_image_access`) | `:873-882` | nothing | N |
| C4 | `nir_opt_sink`, `nir_opt_move` (const, ubo, comparisons, copies, ssbo) | `nir_opt_sink.c` (436), `nir_opt_move.c` (160), `:885-890` | moves `load_const` and `load_ubo` next to their first user | S1 |
| C5 | `pan_nir_resize_varying_io` | (115), `:901-902` | resizes IO to the layout's bit sizes | S1 if it changes 32-bit IO (Q4); else N with a guard |
| C6 | FS: `nir_lower_is_helper_invocation`, `pan_nir_lower_helper_invocation`, `pan_nir_lower_sample_pos`, `pan_nir_lower_noperspective_fs`, `nir_lower_frag_coord_to_pixel_coord`, `pan_nir_lower_var_special_pan` | `:905-911` (116, 31, 78, 233, 37, 48) | nothing in the class | N, guards: the sysvals of 5.1 L6; `noperspective` is not GLSL ES 1.00 |
| C7 | FS: `nir_lower_mediump_io` | `nir_lower_mediump.c` (895), `:914-916` | nothing at highp (inputs and outputs fp32) | N, guard: mediump IO; M3 |
| C8 | FS: `bifrost_nir_lower_load_output` | `:651-659`, `:918` | nothing (no framebuffer fetch) | N |
| C9 | FS: `pan_nir_lower_fs_inputs` | `pan_nir_lower_fs_inputs.c` (120), `:927-928` | varying loads become `load_var_pan`/`load_var_buf_pan` | S1 |
| C10 | FS: `pan_nir_lower_fs_outputs` | `pan_nir_lower_fs_outputs.c` (203), `:940` | colour store becomes `load_cumulative_coverage_pan`, `atest_pan`, `load_blend_descriptor_pan`, `blend_pan` | S1 |
| C11 | VS: `nir_lower_viewport_transform`, `nir_lower_point_size` | (121), (116), `:942-943` | the position's `ffma` by the viewport sysvals; point size clamp | S1 |
| C12 | VS: IDVS choice, `bifrost_nir_lower_vs_atomics`, `pan_nir_lower_noperspective_vs` | `:950-957` | IDVS on; nothing else | S1 (the flag only) |
| C13 | VS: `pan_nir_lower_vs_outputs` | `pan_nir_lower_vs_outputs.c` (345), `:958-960` | per output `lea_buf_pan` and `store_global` | S1 |
| C14 | `pan_nir_lower_tex`, `pan_nir_lower_image` | (1,122), (287), `:963-964` | nothing | N, guard: tex (S14) |
| C15 | scratch and local-variable lowering (`nir_lower_scratch_to_var`, indirect derefs, explicit IO) | `:973-1007` | nothing: no locals left | N, guard: a local left after vars_to_ssa |
| C16 | `nir_lower_mem_access_bit_sizes` | (586), `:1009-1017` | splits each vector `store_global` into 32-bit stores; splits UBO loads | S1 (the store and UBO cases) |
| C17 | `nir_lower_ssbo`, subgroups, `bi_lower_subgroups` | `:1022-1069` | nothing | N |
| C18 | `nir_opt_idiv_const`, `nir_lower_64bit_phis`, `nir_lower_int64`, `nir_lower_idiv` | `:1072-1081` | nothing (the 64-bit `iadd` of the store address is native on v10: `lower_int64_options = ~nir_lower_iadd64`, `bifrost_compile.h:119`) | N, guard: int division (M2) |
| C19 | `nir_lower_flrp`, `nir_lower_alu` | (618), (246), `:1083-1084` | `flrp` left by a built-in becomes `ffma`/`fadd` forms | S1 (flrp); `nir_lower_alu` N (mul_high) |
| C20 | `nir_lower_bit_size` (`bi_lower_bit_size`, `:34-99`) | (434), `:1087` | nothing at 32 bits | N, guard: an 8- or 16-bit ALU op (M3) |
| C21 | `nir_lower_alu_width` (`bi_vectorize_filter`, `:106-179`), `nir_lower_load_const_to_scalar`, `nir_lower_phis_to_scalar` | (511), (90), (298), `:1088-1090` | vector ALU ops become scalar; vector constants become scalars | S1 (phis N) |
| C22 | `bi_optimize_loop` | `:1092` | 5.4 | S1 |
| C23 | `panfrost_nir_lower_sysvals`, `nir_inline_sysval` | `pan_nir_lower_sysvals.c` (268), `pan_shader.c:185-194` | viewport scale/offset become `load_ubo` of UBO 1 | S1 (VS) |

### 5.4 `bi_optimize_loop` (`bifrost_nir.c:202-276`), run to a fixpoint

| Pass (order) | Mesa file (lines) | On a straight-line float shader | Class |
|---|---|---|---|
| `nir_split_array_vars`, `nir_shrink_vec_array_vars`, `nir_opt_deref` | `nir_split_vars.c` (1,811), `nir_deref.c` (1,640) | nothing | N, guard: array deref (M2/M4) |
| `nir_lower_vars_to_ssa` | (905) | nothing after the first run | S1 (one block) |
| `nir_lower_wrmasks` | (111) | nothing (no masked memory stores) | N |
| `nir_opt_find_array_copies` (first call only) | (684) | nothing | N |
| `nir_opt_copy_prop_vars`, `nir_opt_dead_write_vars`, `nir_opt_combine_stores` | (1,634), (322), (429) | nothing (no derefs left) | N, guard: a deref left |
| `nir_lower_alu_width`, `nir_opt_vectorize` (`bi_vectorize_filter`) | (511), (723) | splits; `vectorize` pairs nothing at 32 bits (filter width 1) | S1 (both: vectorize also runs on the blend shader's 16-bit code) |
| `nir_opt_copy_prop`, `nir_opt_dce`, `nir_opt_cse` | `nir_opt_copy_propagate.c` (194), (271), (115) + `nir_instr_set.c` (888) | yes | S1 |
| `nir_opt_peephole_select` (limit 64) | (628) | nothing (no if) | N, guard: `If` (M4) |
| `nir_opt_idiv_const` | (229) | nothing | N, guard: int division (M2) |
| `nir_opt_algebraic` | `nir_search.c` (916) + rules | yes | S1 |
| `nir_opt_constant_folding` | (633) | yes | S1 |
| `nir_opt_dead_cf`, `nir_opt_loop`, `nir_opt_if` (arch >= 9) | (459), (780), (1,594) | nothing | N, guard: `If`/`Loop` (M4) |
| `nir_opt_phi_to_bool`, `nir_opt_loop_unroll`, `nir_opt_remove_phis` | (235), (1,207) + `nir_loop_analyze.c` (1,598), (211) | nothing | N, guard: phi or loop (M4) |
| `nir_opt_undef` | (345) | `undef` lanes left by constructors | S1 |
| after the loop: `nir_lower_undef_to_zero`, `nir_remove_dead_variables` | (68), (206) | an `undef` left becomes 0 | S1 |

### 5.5 `bi_optimize_late` (`:279-397`) and the start of compilation

| Pass (order) | Mesa file (lines), call site | On a straight-line float shader | Class |
|---|---|---|---|
| `nir_opt_shrink_stores` | (132), `:283` | nothing (stores already scalar) | N |
| `bi_optimize_loop` | `:284` | 5.4 | S1 |
| `nir_opt_shrink_vectors` | (634), `:286` | narrows loads to the lanes read | S1 |
| `nir_opt_load_store_vectorize` (ubo, global, shared, ssbo) | (2,076), `:298-310` | joins the scalar UBO loads C16 split (the join `select.rs:455-530` models for the walks) | S1 (UBO loads with constant offsets) |
| `pan_nir_fuse_io_cvt` | (176), `:312` | nothing at 32 bits | N, guard: `f2f16` next to IO (M3) |
| `nir_opt_algebraic` until no progress | `:316-320` | yes | S1 |
| `nir_lower_int64` | (1,466), `:327` | nothing | N |
| `nir_lower_bit_size` | (434), `:330` | nothing | N, guard (C20) |
| late loop: `nir_opt_algebraic_late`, `nir_lower_alu_width`, folding, copy_prop, dce, cse | `:335-344` | yes: the `ffma` fusion happens here | S1 |
| `bifrost_nir_opt_boolean_bitwise` (arch < 9) | `:347-348` | not on v10 | none |
| `pan_nir_lower_bool_to_bitsize` | (318), `:350` | nothing without bools | N, guard: a 1-bit def (M2) |
| `nir_lower_alu_width`, `nir_opt_vectorize` | `:351-352` | as 5.4 | S1 |
| `bifrost_nir_lower_algebraic_late` until no progress | `:355-361` | `fsat`/clamp forms | S1 |
| late loop again if anything changed | `:363-371` | yes | S1 |
| `nir_opt_sink`, `nir_opt_move` (all) | `:375-381` | moves loads and constants to their users | S1 |
| `bi_lower_divergent_indirects` | `:385-396` | only with indirect IO | N |
| `nir_lower_load_const_to_scalar`, folding, `nir_lower_phis_to_scalar`, copy_prop, dce | `bifrost_compile_shader_nir`, `:1282-1287` | yes | S1 |
| IDVS variant: clone, `nir_inline_sysval(load_shader_output_pan)`, loop of folding, dce, dead_cf, cse | `bifrost_compile.c:4374-4400` | each VS variant keeps its own stores | S1 |
| `nir_index_blocks`, `nir_index_ssa_defs`, print | `bifrost_compile.c:4409-4420` | the NIR at selection | S1 (the checkpoint of 7.2) |

Step 1 ports, by this list, about 30 Mesa passes (most small). The guards
are the list of what M2, M3, M4, L and S14 must remove, one by one.

### 5.6 Arch 7 (Bifrost, the Mali-G31): the forks

Mesa 26.2.1 has one compiler for Bifrost and Valhall; it forks on
`pan_arch(gpu_id)`. The pipeline takes the arch (`pipeline::Options::arch`,
`FragmentOptions::arch`, kept in `Run::arch`) and follows every fork a
GLSL ES 1.00 program reaches. Arch 7 gets `bifrost_nir_options_v6`
(`pan_compiler.c:85-91`): it differs from the v9 table only in
`lower_int64_options` and the `has_*dot_4x8` flags, which change no
algebraic table (`gen_nir_tables.py --arch 7` makes the same tables; the gate
row `mali-snir-tables` checks it).

| Fork | Mesa (26.2.1) | Arch 7 in the pipeline |
|---|---|---|
| `nir_opt_if` with the phi flags in `bi_optimize_loop` | `bifrost_nir.c:259-265`, arch >= 9 only | not run (`loops.rs`) |
| `bifrost_nir_opt_boolean_bitwise` | `bifrost_nir.c:346-348`, arch < 9; rules `bifrost_nir_algebraic.py:22-27` | run, table `snir/rules_bool_bitwise.rs` |
| `pan_nir_lower_vertex_id` | `bifrost_nir.c:417-419`, arch <= 7 | guard: no `load_vertex_id` (no gl_VertexID in ES 2) |
| `pan_nir_lower_image_64bit` / `pan_nir_lower_image_ms` | `bifrost_nir.c:873, 879` | guards (no images) |
| `pan_nir_resize_varying_io` | `bifrost_nir.c:901-902`, arch >= 9 | not run |
| `bi_should_idvs` | `bifrost_nir.c:1181-1183`: no IDVS below 9 with gl_PointSize | refused (`bi_should_idvs` guard) |
| `panfrost_nir_lower_res_indices` | `pan_nir_lower_res_indices.c:263-269`: `mid_lower_res_indices` below 9 | guard: it moves only texel-buffer `txf` and images |
| `pan_nir_lower_vs_outputs` | `pan_nir_lower_vs_outputs.c:153-160`, `build_attr_desc_write` `:100-114` | `lea_attr_pan` and `store_global_cvt_pan` (`io_vs.rs`) |
| `pan_nir_lower_fs_inputs` | `pan_nir_lower_fs_inputs.c:56-100`: `LD_VAR` below 9 | `load_var_pan` / `load_var_flat_pan` of the `base`, the swizzle (`io_fs.rs`) |
| `pan_nir_lower_tex` | `pan_nir_lower_tex.c:1110-1121`, `bi_lower_tex_instr` | `texs_2d_pan`, `texs_cube_pan`, `texc0/1/2_pan` for 2D and cube `tex`/`txb`/`txl` (`pan_lower_tex.rs`) |
| `pan_nir_fuse_io_cvt` | `pan_nir_fuse_io_cvt.c:53-73`: `load_var_pan` (mediump), `load_var_flat_pan` | ported (`fuse_io_cvt.rs`) |

Left out, refused by name: a vertex shader writing gl_PointSize (its
single `BI_IDVS_NONE` variant), the texture forms ES 2 has not (fetch,
gather, gradient, LOD query, shadow, array, 3D, texel offsets) and a flat
integer varying whose uses all convert (the fusion changes the varying
layout's type). The Valhall selection (`snir/select.rs`) refuses a shader
the pipeline lowered below arch 9 (`Shader::lowered_for`): there is no
Bifrost back end.

Two facts of the shared path showed first on arch 7, where flat inputs
are `load_var_flat_pan` and the vertex outputs build their own
`load_instance_id`: `bi_fp32_varying_mask` holds the flat inputs as well
as the texture coordinates (`bifrost_nir.c:491-496`; a flat mediump input
stays 32-bit through `nir_lower_mediump_io`), and a system value's load
has `num_components` 0 when its size is fixed (`nir_load_system_value`,
`nir_builder.c:473-487`), so that `nir_opt_cse` joins it with the one
`build_attr_desc_write` makes.

The arch-7 references are `tools/mali/testdata/v7/`, drawn by
`tools/mali/nir_refs.sh --gpu g31` (the option set the G610's words pick, then
the two G31 draws); the pipeline's tests `the_pipeline_on_the_arch_7_references`
and `the_fragment_pipeline_on_the_arch_7_references` compare with them, and
the gate row `mali-nir-refs-v7` draws them again. `alu_ifphibool` is the
pair the `nir_opt_if` fork shows on: an `if` that keeps its look-ups and a
`bool` phi of `true` and `false`, which Mesa folds on the G610 and not on
the G31; with `nir_opt_if` run on arch 7 its fragment shader differs.
`SNIR_V7_TEXTS` points the two tests at another directory of such texts,
for a sweep over more pairs than are committed.

## 6. The bridge to `emit.rs` and the back half

### 6.1 What the back half takes today from the walks

- **Vertex:** `nir::build` (`nir.rs:4154`) makes a `nir::Nir` (`:719`):
  nodes `NirNode` (`:605-615`) with `Kind` (`:394-520`: `Input`, `Uniform`,
  `Sysval`, `Alu`, `Lea`, `Addr`, `Store`, ...) and `Val` sources
  (`:97-102`), plus varyings, masks, blocks and regions.
  `select::UboLayout::vs` (`select.rs:417`) reads which dwords it loads;
  `select::vs_variant` (`select.rs:831`) makes the BIR of each IDVS variant
  (`mod.rs:1439`, `:1450`); `emit::emit` makes each ALU row
  (`select.rs:1022`). Then `finish` (`mod.rs:886-899`).
- **Fragment:** `nir_fs::walk` (`nir_fs.rs:4389`), motion, `nir_fs::layout`,
  one of six selectors (`mod.rs:1543-1690`), `UboLayout::fs32/fs16`
  (`select.rs:541`, `:579`), then `finish`.
- **`emit.rs`** is keyed on `nir::Alu` (`emit.rs:12`) with 99 rows
  (`emit.rs:39`), each one `bi_emit_alu` case at one bit size and width.
- **`finish_passes`** (`mod.rs:901-945`) starts at `bi_opt_push_ubo` and then
  follows `bi_compile_variant_nir` from `mod_prop`. It does **not** run
  `bi_lower_swizzle`, `bi_opt_copy_prop`, `bi_opt_constant_fold` or the
  first `bi_opt_cse` + `bi_opt_dce` (`bifrost_compile.c:4442-4476`): the
  walks' selectors emit BIR that is mostly already in that form (for
  example "copy propagation takes the immediates into the COLLECT",
  `blend.rs:281-284`). Three forms of the walks' BIR are not, and Mesa's
  own selection never makes them, so Mesa's passes never see them; the
  early passes rewrite them as Mesa's passes would, and the product path
  keeps them (its words do not move):
  1. a source reads one half of a `MKVEC.v2i16` alone (`H00`/`H11`): the
     byte propagation reads the half where it was made
     (`bi_opt_copy_prop.c:288-321`); in Mesa's NIR `nir_opt_copy_prop`
     already gave the read the lane's own def
     (`nir_opt_copy_propagate.c:92-127`). Since the merge of main at
     `e21d9332f1` the vertex walk makes it for mediump uniforms (an fp32
     word narrowed by `FADD.f32` to a half, two halves joined by
     `MKVEC.v2i16`, each half read by a 16-bit op): 18 committed vertex
     shaders, all with other words on the two paths;
  2. a `MKVEC.v2i16` of two constants: folded to a move
     (`bi_opt_constant_fold.c:42-43`) and propagated; Mesa's NIR folds the
     `vec2` to a `load_const`, a move of the immediate
     (`bifrost_compile.c:2227`). One shader (deqp_posvaryres_rnd_basic70);
  3. a `SPLIT` of one destination: a move (`bi_opt_copy_prop.c:40-42`) the
     propagation removes; Mesa selects a move for it
     (`bifrost_compile.c:166-167`). 480 shaders (one-component
     `LD_ATTR_IMM`); the words differ in one,
     deqp_t4gap_highpfs_l3_bool_float_int_vec2_bool_bvec2_float_to_mat3_vs,
     where the missing node changes `bi_pressure_schedule`'s order.

  The test `opt::early::tests::the_walks_vertex_programs_finish_alike_through_the_early_passes`
  asserts equal words on both paths only for the shaders whose walk BIR
  holds none of the three (`walk_forms`); the others are compared and
  counted apart.
- **The record** (`StageCode`, `mod.rs:960-990`): attributes, varyings,
  samplers, colour outputs, `compacted`, `helper_threads`, `can_discard`,
  `rows`, `marks`, `prods`.

### 6.2 What changes

1. **`snir/select.rs`** transcribes `bi_emit_instr` (`bifrost_compile.c:3626-3659`)
   over the NIR at selection, block by block (`emit_block` `:3672-3695`,
   later `emit_if`/`emit_loop` `:3697-3770` and deferred phis
   `:3577-3624` for M4):
   - `load_const`: `bi_emit_load_const` (`:2227`);
   - ALU: a generated-op to `emit::Row` map (`snir/rows.rs`), then
     `emit::emit` unchanged. A (op, bits, width) with no row is a refusal
     (`MaliError::Arithmetic`), as today. `bi_emit_alu`'s source handling
     (swizzles to halves, `bi_alu_src_index`) is transcribed once here, not
     per shape;
   - intrinsics of step 1, each a case of `bi_emit_intrinsic` (`:1579`):
     VS `load_input`/`load_attribute_pan` (`:1594-1611`, via
     `select::ld_attr`, `select.rs:234`), `load_ubo` (`:1723`), `lea_buf_pan`
     (`:1966`, via `select::lea`, `select.rs:220`), `store_global` (`:1736`,
     via `select::store`/`address`, `select.rs:790-830`),
     `load_idvs_output_buf_index_pan`; FS `load_var_pan`/`load_var_buf_pan`
     (`:1612-1632`), `load_cumulative_coverage_pan`, `atest_pan`
     (`:1633`), `load_blend_descriptor_pan`, `blend_pan` (`:1658`). The
     `select.rs` helpers become `pub(super)`; nothing else in them changes.
   - the BIR value of a def is `bi_def_index`: Mesa numbers BIR values by the
     NIR index (`bifrost_compile.c:4419-4423`). `ra.rs` renumbers by first
     appearance before LCRA (`ra.rs:16`), so the numbering does not reach the
     registers; whether any other pass reads it is open (Q6).
2. **`select::UboLayout::from_loads(m, loads)`**: the uniform block layout
   from the list of `load_ubo` the NIR keeps, instead of from `nir::Nir`
   (`UboLayout::vs` and `fs32` stay for the old path). It feeds
   `fau::push_ubo` as today.
3. **`emit::Alu` moves out of `nir.rs`** into `emit.rs` (a pure move with a
   re-export), so `emit.rs` no longer depends on the walk it will outlive.
4. **Four early BIR passes in `opt.rs`** (step S11a): `bi_lower_swizzle`
   (`bi_lower_swizzle.c`, 271 lines), `bi_opt_copy_prop` (492),
   `bi_opt_constant_fold` (96), and the first `bi_opt_cse` (178) + dce, in
   `bifrost_compile.c:4442-4476` order. They run in a new
   `finish_passes_nir`, which then calls the shared tail of
   `finish_passes`. The old path's `finish_passes` keeps its order, so its
   words cannot move.
5. **The record** is filled from the NIR and the layout: attributes read
   (`load_input` locations), varyings written (VS `store_global` sections) or
   read (FS loads), colour outputs (`blend_pan`), and the `rows` mask
   (`emit::bit`).
6. **IDVS**: the two VS variants come from the NIR clone of 5.5, each
   selected and finished as today (`mod.rs:1436-1460`). `no_psiz_copy`
   (`mod.rs:947`) stays as it is.

### 6.3 Interfaces that later lowerings use

Three facts of the translation (`snir/builtins.rs`, `src/shaderc/online/nir/from_ir/call.rs`,
`snir/rows.rs`, `emit.rs`) decided results of the lowerings of built-in
bodies and of mediump arithmetic. They were stated only in commit messages.

**The translation constant against GLSL's constant.** A built-in's body is
built through the trait `Site` (`builtins.rs`), which has two ways to make a
float constant, and they are not interchangeable:

- `Site::imm` is GLSL's `ir_constant` (`IMM_FP`, builtin_functions.cpp). In
  glsl_to_nir an `ir_constant` that is not an operand of an `ir_expression`
  directly is copied into a `const_temp` variable and read back with
  `load_deref` (glsl_to_nir.cpp, the constant visit). It is a temporary, so
  the NIR holds a store, a load and a variable that later passes remove.
- `Site::nir_imm` is `nir_imm_floatN_t` of nir_builder.h: a `load_const`
  made by the translation itself, at the bit size of a given value (`like`):
  the double is rounded to a float and then, for a 16-bit value, to a half.
  glsl_to_nir uses it where Mesa's own C code builds the constant (the
  `nir_fmul_imm` family, the log/exp scale factors), never for a constant
  of the GLSL text.

Pick by who made the constant in Mesa: a constant of the GLSL source or of a
built-in's `ir_` body reads through a temporary (`imm`); a constant that
glsl_to_nir's C code adds reads as a `load_const` (`nir_imm`). The wrong one
changes instruction order and sometimes the words, even when the value is
equal. The two are to be one helper with a flag for where the constant
comes from.

**Rows per width.** `snir/rows.rs` maps a NIR opcode, its bit size and its
width (and a conversion's source bit size) to the `Row` that `emit.rs`
makes. The row's text is in `emit::ROWS` (rows of the old walks) or
`emit::NIR_ROWS` (rows only this selection makes). An opcode with no entry
is refused by its name at `bi_emit_alu`; no near row is used. After
`nir_lower_alu_width`, a mediump vec3 or vec4 is a 16-bit pair, so an
operation may have a row for the one-lane width and none for the pair. Then
the refusal says only that a row is missing, not that Mesa's selection is
unknown: if `bifrost_compile.c` has the case for that width and `emit.rs`
already makes the row (as for `fceil` of two 16-bit lanes, which is
`FROUND.v2f16.rtp`), the fix is one entry of the other width in `rows.rs`,
beside the first. Check `ROWS` and `NIR_ROWS` for the row before writing a
new one.

**Copies of the argument when a built-in is inlined.** When GLSL inlines a
function, opt_function_inlining.cpp replaces each read of a parameter with a
copy of the argument's whole expression (the clone at `:229-247`; for a
built-in the parameter is not a variable at all). A body that reads its
parameter twice therefore builds the argument twice, in the order of the
reads. The translation does the same: `Site::param` makes the copy at each
read, and `Tx::remake` makes again the values of the argument expression
through `Tx::instr`. This is valid only if the argument's values have no
other user: the check in `call.rs` (the walk over an argument's tree with
`uses[..] != 1`) refuses "a built-in's argument with a shared value", since
a value read elsewhere would be made once in Mesa's GLSL (a local, grafted
or not) but twice here. Constants are exempt (they are cloned freely). A
lowering of a body that reads its parameter more than once (`tan`, `asin`,
`refract`, `faceforward` and the like) must expect that refusal for an
argument held in a local read elsewhere; the way out is Mesa's own: do the
tree grafting first (`do_tree_grafting`, which moves a local written whole
and read once into the expression), not a relaxed check. Look-ups are the
one case done so far: a local read once in a non-projective look-up's
coordinate is grafted, and a projective coordinate, which the body reads
twice, is not.

A matrix product that is itself the argument (`normalize(vec3(M *
vec4(n, 1.0)))`, glmark2's cel vertex shader) is the other case. Its vector
is read once per column, which the check above would refuse. Mesa clones
the product at each read of the parameter (opt_function_inlining.cpp
:102-125, :159) and flattens each clone into a `flattening_tmp` ahead of
the statement (lower_mat_op_to_vec.cpp:96). The clones are equal, so
nir_opt_cse keeps only the first. The translation flattens the product once
ahead of the statement: `mark_arg` stops at the product's root,
`mat_vec_chains` takes a root that is an argument, and each copy reads the
one `flattening_tmp`. The words are the same; the NIR before
`nir_lower_vars_to_ssa` has one temporary where Mesa's has one per read.
A product deeper inside the argument (`vec3(M * v) + ..`) is still
refused, as "a matrix product outside an assignment's tree".

**Built-in calls inside an `if`'s condition.** Tree grafting moves a
`<name>_retval` into a condition only when the whole condition is the
variable's read (opt_tree_grafting.cpp:243-253), so Mesa makes each call
in the condition as a statement before the `if`, in the order of the
expression (ast_function.cpp `generate_call` inlines the call where it
makes it). A local read once inside such a statement is grafted into it
as into any assignment, nested grafts included: glmark2's cel fragment
shader computes `max(dot(N, L), 0.0)` inside `mix`'s statement, after
`dot(V, N)`'s. cf.rs `mark_condition` marks every call of an `if`'s own
condition `RETVAL` and `Tx::cond_retval` makes its statement ahead of the
condition's other values, in the walk's order. One exception: a mediump
call that a highp operation of the condition reads. lower_precision puts
`lowerp = f162f(<name>_retval)` right before the `if`
(lower_precision.cpp:1257-1290), and the graft moves the call's statement
into it, so that statement comes after every other one (dEQP's
`log2(..) != exp(vec2(h, exp(float(i))))`). Still refused by name: calls
of a look-up, an int or a bool, two calls in a condition of more than one
`if` (`&&` of a flattened nest, `!`), and two such mediump calls (the
order of their `lowerp` temporaries is not built).

### 6.4 Lowerings added in the snir-loopbrk, snir-discard, snir-aggsel, snir-mathfn and snir-tls round

Each entry says what the path builds, which Mesa pass it follows and where
it differs. Mesa paths are those of Mesa 26.2.1. The words of each are
checked against Mesa's drm-shim prints (`tools/mali/deqp_ref.sh --instrument
shim`); the tests are named in the entries. This section records designs,
not results. The source tree this section was written against has no
discard module and no built-in math module of the translation: the discard lowering
lives in `src/shaderc/online/nir/from_ir/cf.rs` and the built-in bodies in `nir/builtins/`; the
sections below say where each is read from.

#### 6.4.1 Kept loops with `break` or `continue`: `src/shaderc/online/nir/from_ir/loop_jumps.rs`

- **Mesa.** `glsl_to_nir` gives every loop a continue construct and builds
  the loop's continue instructions in it (a `for` step, a `do`-`while`
  test; `glsl_to_nir.cpp:790-799`). At its end (`:192`)
  `nir_lower_continue_constructs` visits each list's loops, inner loops
  first (`nir_lower_continue_constructs.c:292-328`) and, per loop,
  `lower_loop_continue_block` (`:264-290`): when the last block of the body
  ends in a jump, `nir_simplify_loop` of `continue` (`:224-262`) declares a
  1-bit register at the top of the impl and stores `false` to it at the head
  of the body; the continue block then has no predecessor and is deleted,
  each def of its instructions leaving an `undefined` at the top of the
  impl (`nir_control_flow.c`, `replace_ssa_def_uses`); otherwise the
  construct is moved to the end of the body. Because the register is never
  read, `nir_lower_reg_intrinsics_to_ssa` turns it into a dead
  `load_const false` that later passes remove.
- **What the translation does.** GLSL's `do_lower_jumps` has already
  removed `continue` (it becomes the `execute_flag` of lower_jumps.cpp), so
  the only jump that ends a body is a `break`. `Tx::walk` builds the
  continue instructions of such a loop in a continue construct of its own
  (`Tx::continue_construct`; `shader/cf_edit.rs` has
  `loop_add_continue_construct` and `loop_delete_continue_construct`), and
  `loop_jumps.rs` runs the pass's effects right after `t.initializers()`:
  the flag, the construct deleted, its `undefined`s placed after the
  initializers and before what `glsl_to_nir` made. A whole-variable copy
  (`copy_deref`, which the translation builds already lowered) leaves no
  undef.
- **Differs.** The translation builds the initializers after the walk (it
  reads the walk's derefs for their order), so the pass cannot run at
  Mesa's point inside `glsl_to_nir`; it runs after the initializers and
  reproduces the order they leave. Only a loop whose body ends in a jump
  gets a construct of its own; every other loop keeps the construct at the
  end of the body, where the walk already put it. A kept loop with a
  conditional `break` or `continue` needs no construct and is not special.
  Test: `tests/mali_snir_loopbrk.rs`.

#### 6.4.2 `discard`: `Tx::discard` in `src/shaderc/online/nir/from_ir/cf.rs`

- **Mesa.** `glsl_to_nir` makes `discard` with `nir_discard`
  (`glsl_to_nir.cpp:811-823`), which is `demote` where the driver sets
  `discard_is_demote` (panfrost does; `nir_builder.h:2367-2373`). A
  conditional `discard` is the `if` GLSL builds around it, which
  `nir_opt_peephole_select`-class passes may turn into `demote_if`; the
  back end selects `DISCARD.f32` or `DISCARD.b32` for them.
  `nir_lower_discard_if` and `nir_lower_terminate_to_demote` change
  nothing on this driver, and Mesa has no pass that turns a `discard` into
  a jump: the statement stays where GLSL put it.
- **What the translation does.** `Tx::discard` builds `NirIntrinsic::Demote`
  as a statement of its own (`statement_start`). The shapes the dEQP-GLES2
  `shaders.discard.*` programs add are about the place of the `discard`,
  not the intrinsic: a look-up in the condition (`if (texture2D(..).x <
  0.7) discard;`), for which `Tx::cond_retval` now makes the
  `texture2D_retval` statement ahead of the `if` as it does for a float
  built-in (GLSL's inlining leaves that assignment before the `if`); and a
  function whose body GLSL empties (`if (false) discard;` is removed
  before inlining), whose call then inlines nothing.
- **Differs.** Nothing in the intrinsic. The refusal list of `cf.rs` still
  names a look-up's, an int's or a bool's call in a condition that
  `cond_retval` does not build (the int and bool case was handed to
  snir-condint). Test: `tests/mali_snir_discard.rs`.

#### 6.4.3 Aggregate `?:` and whole copies: `src/shaderc/online/nir/from_ir/aggregate_select.rs`

- **Mesa.** A `?:` of structures, arrays or matrices is, in `ast_to_hir`,
  an `if` assigning a `conditional_tmp` whole; `glsl_to_nir` copies it with
  `nir_copy_deref`, and after `nir_lower_vars_to_ssa`
  `nir_opt_peephole_select` makes one `bcsel` per member. A copy of a whole
  structure between locals is changed before `glsl_to_nir` by GLSL's tree
  grafting (`opt_tree_grafting.cpp:346-399`, `try_tree_grafting`
  `:313-343`): a local written whole once (`assigned_count` 1) and
  dereferenced once more (`referenced_count` 2), not a global, has its
  right-hand side moved to that one other dereference when it is in the same
  basic block.
- **What the translation does.** For the copy: `graft_of` finds a structure
  local of `main` in that shape; when the assignment is a constructor and
  the copy follows it in the same block, `s = record_ctor` is not made, and
  the copy `t = s` (or the inlining's copy to a parameter, `func(s)`) is
  made as `t = record_ctor`, split field by field at the copy's place
  (`graft_source`, `ctor_grafted`). Whole copies between locals otherwise
  stay in `aggregates.rs` (`Tx::whole_store`, `Tx::split_copy`).
- **Differs.** The select itself is not built: no dEQP-GLES2 program has a
  `?:` of aggregates, so a matrix select and a structure select are refused
  by name and the old path takes the program. Of the graft only the
  constructor-then-one-copy shape in one basic block is built; another
  right-hand side (GLSL grafts the variable or the expression) and control
  flow between the two (the grafting walk ends at the block's end, GLSL
  keeps `s`) are refused by name. Test: `tests/mali_snir_aggsel.rs`.

#### 6.4.4 Built-in math: `nir/builtins/`

- **Mesa.** GLSL's built-ins are IR operations or inlined bodies
  (`builtin_functions.cpp`); `glsl_to_nir` makes each with the matching
  `nir_builtin_builder.c` helper (`nir_atan`, `nir_atan2`, `nir_copysign`,
  `nir_fmod`...), and `nir_opt_algebraic` rewrites the result later.
  `radians` and `degrees` are `x * 0.0174532925f` and `x * 57.29578f`
  (`builtin_functions.cpp:6487-6504`), an `fmul` by a constant.
  `atan(y, x)` is `ir_binop_atan2`, `nir_atan2` (`nir_builtin_builder.c`
  `:300-389`): GCC's operand order, signed zeros and infinities kept, then
  `nir_atan` of the scaled quotient.
- **What the translation does.** One file per built-in in `nir/builtins/`
  (`atan.rs`, `fmod.rs`, `tan.rs`, `faceforward.rs`...) builds the body
  as the helper does, at the parameter's bit size, with the builder's
  `fp_math_ctrl` set the way `glsl_to_nir` sets it. A call whose body GLSL
  moves a constant across (`reassociate_constant`: `2.0 * radians(a)`) is
  refused by name.
- **Differs, and the state of this tree.** Mesa builds bodies at the point
  `glsl_to_nir` reaches the call; ours builds them at the call's place in
  the walk with the same operand order. The `radians`, `degrees` and
  two-argument `atan` bodies were landed by commit `0cf870c93` and reverted
  by `771ff6052`, because the text pinned for their stop moved with another
  change. The selection of `nir_copysign`'s 16-bit `iand` and `ior` of two
  lanes is no longer a gap (item snir-iand16): `snir/rows.rs` has the
  two-lane `Iand` and `Ior` rows at 16 bits, which `select.rs` emits as
  `LSHIFT_AND.v2i16` and `LSHIFT_OR.v2i16` with a zero shift, as
  `bi_emit_alu` does. Tests: `tests/mali_snir_iand16.rs`. In this tree `atan.rs` builds the
  one-argument overload only and refuses `atan(y, x)`. Tests:
  `tests/mali_snir_mathfn.rs` (with the landing), `tests/mali_snir/mali_deqp_snir_bodies.rs`.

#### 6.4.5 Thread storage for scratch

- **Mesa.** A shader's `nir->scratch_size` after the pipeline is
  `info->tls_size` (`bifrost_nir.c:1289`). Panfrost keeps the largest of a
  batch's in `batch->stack_size`; at the batch's submit
  `panfrost_batch_get_scratchpad` allocates
  `pan_get_total_stack_size(stack_size, thread_tls_alloc, core_id_range)`
  and `GENX(pan_emit_tls)` names it in the Local Storage descriptor. The
  counts come from `pan_query_thread_tls_alloc` and
  `pan_query_core_id_range` (`pan_props.c`).
- **What we do.** `snir/product.rs` sets `tls_size` from `scratch_size`
  per stage (a vertex program's is the larger of its position and varying
  variants'). The size goes through `StageMeta::tls_size` and
  `ShaderInput::tls_size` to the draw's `frame::Program::tls_size`; the open
  frame keeps the largest; at the frame's submit the backend's
  `thread_storage()` makes or grows the slot's own buffer to
  `frame::tls_total_bytes` plus one page and `frame::alloc_thread_storage`
  gives it to `end_frame`, which names it in the Local Storage descriptor.
  Selection turns scratch access into `LoadTls` / `StoreTls` with the
  thread-local pointer special register (`snir/select.rs`).
- **Differs.** The thread counts are an optional OSAL query,
  `OSAL_QUERY_MALI_THREADS` (`THREAD_MAX_THREADS` and `SHADER_PRESENT`, the
  inputs of the two Mesa functions), answered by the panthor development
  OSAL from the GPU info. An OSAL that does not answer it (the Zephyr one,
  the glmark2 host shim) runs every program without thread-local storage as
  before, and a draw whose program uses it is refused by name:
  `NOT_BUILT_THREAD_COUNTS`, checked before the frame is touched. Each frame
  slot has its own buffer, as each Mesa batch has its own, so a frame in
  flight never shares it. A program with `tls_size` 0, every program of the
  old walks, touches none of this. Test: `tests/mali_tls.rs`.

### 6.5 Lowerings added in the structure-uniform, idiv, vertex look-up and varying round

Each entry says which Mesa pass the code follows and what it still refuses.
Mesa paths are those of Mesa 26.2.1. The words are checked against Mesa's
drm-shim prints, as in 6.4. This section records designs, not results.
Two other lowerings of the same round are merged; both are described here.
The source tree has no module for the structure compare: it is in
`src/shaderc/online/nir/from_ir/mod.rs` and `src/shaderc/online/nir/from_ir/aggregates.rs` (6.5.2).

- **Uniform layout** (`snir-ubo`; `src/shaderc/online/mali/snir/select.rs`,
  `snir/product.rs`). Mesa lays the uniform block from the link's sizes, and
  the selection follows it in three shapes. A uniform array the link cuts
  to the highest element any stage reads, plus one
  (`gl_nir_link_uniforms.c` `update_array_sizes`), has its row cut to that
  many elements (`trimmed_arrays`), so the uniform after it starts inside
  the declared array; mat2, mat3, int and bool uniforms have rows. A
  `load_ubo` of 1, 8 or 64 bits is split into words as `bi_emit_load_ubo`
  does (the 64-bit one is the vectorizer's join of two vec4 fp16 loads). A
  uniform `nir_opt_varyings` moves into the vertex shader is a row the
  vertex source does not declare: `moved_uniforms` finds them (`Moved`, a
  bit per fragment row), `moved_dword` places each after the vertex
  block's own words, `with_moved` adds them to the vertex module, and
  `product::with_moved_rows` names them in the vertex record so the GL core
  writes them into the vertex block. Still refused, by name
  (`PassError::Refused` in the layout pass): a cut array of a type other
  than a scalar, vector or matrix, more than 256 rows beside a cut array,
  more than 128 uniforms, a moved uniform past the block's
  dwords or past the 256th row, and a uniform neither stage declares. Two
  `load_ubo` may share words (`c = texture2D(s, r.xy) * k` in one branch,
  `c = r` in the other, `k` declared before `r`): as `bi_opt_push_ubo`
  does, each is pushed whole, a shared word is in the FAU with each, and
  every read takes its first place there. Test: `tests/mali_snir_ubo.rs`,
  on dEQP-GLES2 programs of each shape against Mesa 26.2.1's words and FAU
  values.
- **Boolean vectors** (`snir-boolvec`; `src/shaderc/online/nir/opcodes.rs`,
  `nir/shader/create.rs`, `mali/snir/rows.rs`). A 1-bit vector operation is left whole by
  `nir_lower_alu_width` before `pan_nir_lower_bool_to_bitsize`, which
  renames a compare to its 32- or 16-bit `_pan` twin; the second
  `nir_lower_alu_width` splits it per lane. The `_pan` compares and
  `bcsel_pan` are in the reachable opcode set (`tools/mali/snir_ops.txt`,
  tables regenerated by `tools/mali/gen_nir_tables.py`), so bvec3 and bvec4
  compares, selects and constructors build. A 16-bit `inot` of one lane is
  `LSHIFT_OR.v2i16` with the `.not` source (`bi_emit_alu`; a `NIR_ROWS` row
  in `rows.rs`). Still refused: an opcode with no row, by its name. One
  known difference from Mesa is not a boolean one: a `texture2DProj`
  coordinate adds constants to 16-bit lanes at 16 bits where Mesa adds at
  32 (`random.all_features.fragment.5`, the precision lowering). Test:
  `tests/mali_snir_boolvec.rs`, against Mesa's words, FAU words and facts.

#### 6.5.1 Structure uniforms and per-member uniform locations: `src/shaderc/online/nir/from_ir/struct_uniforms.rs`

- **Mesa.** `glsl_to_nir` makes a structure uniform one variable of the
  structure's type (`nir_visitor::visit(ir_variable *)`,
  `glsl_to_nir.cpp:442-447`) and a member's read its chain: `deref_var`,
  `deref_struct` of each field, `deref_array` of each element, one
  `load_deref` (`:2878-2929`). `nir_lower_io` places each leaf after the
  fields before it (`get_io_offset`, `nir_lower_io.c:279-290`;
  `glsl_count_dword_slots`).
- **What the translation does.** The front end has one row per leaf
  (`s.a`, `s[1].b.c`; `reflect.rs push_struct_members`). `struct_uniforms.rs`
  makes the structure's type from those rows, declared where its first row
  stands. `io_offset.rs` follows struct links in a chain of any length;
  `io_link.rs lower_uniforms` sizes a structure whose fields the translation
  made whole; the record's block layout (`snir/select.rs ubo_layout`)
  takes the leaf rows at their packed words. Scalars, vectors, int and bool
  members, matrices by column, a matrix member passed to a matrix parameter
  (`matrix_params.rs`), nested structures and arrays of structures at
  constant indices, and a member array read at a run-time index
  (`uniform_index.rs`) are taken.
- **Element of a structure array at a run-time index.**
  `src/shaderc/online/nir/from_ir/aggregate_uniform.rs` takes the front end's select among the
  elements' rows (`s[i].a`, `s[2 - i].b`) as one `deref_array` of the
  structure array's variable, the index expression's values made where
  the index is (`Tx::dynamic_index`), as `glsl_to_nir` does
  (`:2916-2929`).
- **Differs / refuses.** A structure type is named by its path (`s`,
  `s.b`): the IR keeps no GLSL type name. A structure holding
  samplers beside its values is taken: the samplers stay fields of its type
  and take no word (`struct_uniforms.rs`), and `lower_samplers.rs`
  numbers them (6.5.8); only an array of such structures is refused, as
  `update_array_sizes` may shrink it. Still refused by name: a
  built-in structure
  (`gl_DepthRange`), a leaf whose row is no float, int or bool, a member
  matrix copied or converted whole, and an index expression of more than
  `MAX_TREE` values, of a value read elsewhere, or of an instruction other
  than an operation, a read or a constant. Tests: `tests/mali_snir_structuni.rs`,
  `tests/mali_snir_struct_dloop.rs`.

#### 6.5.2 Structure `==` and `!=`: `src/shaderc/online/nir/from_ir/mod.rs`, `src/shaderc/online/nir/from_ir/aggregates.rs`

- **Mesa.** GLSL compares aggregates leaf by leaf: one compare per leaf,
  joined with `iand` for `==` and `ior` for `!=`. The right-hand side of the
  front end's copy is moved to its one read by tree grafting
  (`opt_tree_grafting.cpp`, see 6.4.3).
- **What the translation does.** The front end copies each structure
  uniform it compares into a temporary of one slot per leaf (`lower.rs
  struct_temp`). `is_uniform_copy_slot` and `uniform_copy_of` recognise a
  slot whose only store is a whole read of one uniform leaf; the
  translation reads the uniform's own leaf at the compare, grafted as GLSL
  does, and joins the leaves' compares as the existing aggregate compare
  does. The classifier (`scope.rs`, `int_bool.rs`) lets such a slot through.
  There is no separate `compare.rs`; the code lives in the files named.
- **Nested and array members.** The compare is one per leaf, so a structure
  with nested structure or array members goes through the same walk and
  gives Mesa's words; no dEQP-GLES2 program with such a compare is
  refused. Test: `tests/mali_snir_structeq.rs`.

#### 6.5.3 Local structure arrays at a run-time index: `src/shaderc/online/nir/from_ir/aggregates.rs`

- **Mesa.** A read of `s[i].b[j].x` stays one `ir_dereference`;
  `glsl_to_nir` evaluates each index where it dereferences, the last
  first (`glsl_to_nir.cpp:2916-2929`). Tree grafting never moves a value
  out of an index.
- **What the translation does.** `reads` and `gather` fold the front end's
  select over the first index among selects over the next one into one read
  of up to four levels; `select` stops its compare chain where the next
  compare is not of its own index; `read_slots` takes the elements as one
  holder's slots, alike but at one place per level; `index_tree` makes an
  index that is an expression of operations and variable reads (each read
  once) whole at its place in the chain (`Tx::dynamic_index`). `glsl_ir.rs
  grafts` moves a right-hand side holding such a read whole and counts its
  elements and indices as what a store between kills. `slot_deref` and
  `chain_deref` take the dynamic index as a `deref_array` by an SSA index.
- **Refuses.** An index that is a built-in's result (`step`, say), or an
  index expression read elsewhere; a structure array kept in scratch,
  where Mesa itself stops the path at `nir_lower_vars_to_explicit_types`
  ("a structure local in scratch memory"). Test:
  `tests/mali_snir_structidx.rs`.

#### 6.5.4 `nir_lower_idiv` and `nir_lower_alu`: `nir/lower_idiv.rs`, `nir/lower_alu.rs`

- **Mesa.** `bifrost_postprocess_nir` runs `nir_lower_idiv` with
  `nir_lower_idiv_precise` (`bifrost_nir.c:1078-1081`) and `nir_lower_alu`
  with only `lower_mul_high` on (`:1084`).
- **What the translation does.** `lower_idiv.rs` ports `nir_lower_idiv.c`
  (`emit_udiv`, `emit_idiv`, the instruction walk, `nir_fp_exact` on the
  builder) and is run at `pipeline/postprocess.rs` where Mesa runs it.
  `lower_alu.rs` ports the `lower_mul_high` case, which turns the
  `umul_high`/`imul_high` of `emit_udiv` into 16-bit halves; it runs before
  the guard that still refuses the other bit operations. `nir_opt_algebraic`'s
  `only_lower_{8,16}_bits_used` condition is answered by `nir_def_bits_used`
  (`range_analysis.rs`, port of `nir_range_analysis.c`).
- **Refuses.** An integer division narrower than 32 bits
  (`convert_instr_small` is not ported; panfrost has no 16-bit integers)
  and a multiply-high other than of 32 bits. Test: `tests/mali_snir_idiv.rs`.

#### 6.5.5 Vertex texture look-ups: `snir/select.rs`

- **Mesa.** `bi_emit_tex_valhall` does not read the stage; `va_lower_tex`
  gives a vertex look-up the zero level, and the helper analysis that
  sets `.skip` runs on fragment shaders only. `bi_emit_intrinsic` selects
  `cubeface_pan`, `cube_ssel_pan` and `cube_tsel_pan` in every stage
  (`bifrost_compile.c:2109-2137`).
- **What the path does.** `select.rs` selects a vertex shader's look-up as
  a fragment shader's, and the cube intrinsics in the vertex shader too;
  the vertex record notes the descriptors as before. Look-ups in both stages
  of one program (the cube harness's structure samplers) take the path.
- **Refuses.** What `emit_tex` refuses in either stage: a look-up
  without its handle or staging words, with wide indices (a handle at run
  time), with a texel offset, at a gradient descriptor's level, or of a
  dimension or format it has no form for. Test: `tests/mali_snir_cubeharn.rs`.

#### 6.5.6 `nir_opt_varyings` through uniform arrays and structures: `nir/opt_varyings.rs`

- **Mesa.** `nir_opt_varyings` moves an expression that reads a uniform
  structure's member or an array's element: `update_movable_flags` gives a
  member its structure's flags and an element its array's and its index's
  (`:3927-3998`), `gather_used_input_loads` walks the parent chain and the
  element's index (`:4059-4079`), and the clone in the vertex shader
  rebuilds the deref chain from the variable (`clone_ssa_impl`,
  `:2748-2787`).
- **What the pass does.** The same, in the same functions. A structure
  type is each shader's own here, named by the uniform's path:
  `import_type` takes the vertex shader's structure of that name when its
  fields are the same, else copies it there.
- **Refuses.** No dEQP-GLES2 program is stopped by a refusal of this
  pass. The pass still refuses, by name, a moved uniform structure whose
  layout is not known, of
  more than 64 fields, or that the vertex shader declares otherwise; a moved
  member the vertex shader's structure does not have; a moved expression of
  more than 64 instructions, of an ALU instruction of more than four
  sources, or of an instruction the clone does not know. Test:
  `tests/mali_snir_optvar_uelem.rs`.

#### 6.5.7 Varying arrays read at a run-time index: `snir/pipeline/guards_io.rs`, `nir/opt_varyings.rs`, `nir/io_link.rs`

- **Mesa.** A Panfrost fragment shader is in `support_indirect_inputs`
  (`bifrost_compile.h:146-148`), so `nir_lower_io_passes` does not run
  `nir_lower_io_indirect_loads` on it (`nir_lower_io.c:1476-1479`): the
  `load_interpolated_input` keeps its run-time offset and slot count.
- **What the path does.** The fragment pipeline (`pipeline/fs.rs`) no
  longer applies `guards_io.rs constant_io_offsets`. `nir_opt_varyings`
  marks the slots of an indirectly loaded array (`indirect_mask`,
  `indirect_consumer_load_mask`, `init_indirect_varyings_info`), keeps them
  out of the optimizations (`disable_unsafe_indirect_varying_opts`), walks
  them from the first element in `remove_dead_varyings` and goes around
  them in the compaction (`:5508-5536`). `nir_unlower_io_to_vars`
  (`io_link.rs`) makes an array variable as wide as the widest and reads it
  at `0 + offset` (`:333-349`, `:608-614`). The driver's
  `nir_lower_indirect_derefs_to_if_else_trees` on inputs
  (`pan_shader.c:568-569`) makes the binary search.
- **Refuses.** No dEQP-GLES2 program is stopped by it. The vertex pipeline keeps the guard (a vertex shader is not
  in `support_indirect_inputs`, and `nir_lower_io_indirect_loads` is not
  ported). Refused by name: an indirectly indexed varying with an element
  the vertex shader does not store, one that shrinks to one element, one
  whose slot a direct access named first, one past the last generic varying,
  an indirectly indexed output store, and an indirect access other than a
  fragment input's. Test: `tests/mali_snir_varying_dynread.rs`.

#### 6.5.9 A condition's built-in call ahead of later constructor statements: `src/shaderc/online/nir/from_ir/cf.rs`

- **Mesa.** The front end's `<name>_retval` statement of a built-in call in
  a condition stands ahead of the constructor statements the IR made after
  the call, so the loads keep Mesa's order (a dead `*-0.0` subexpression
  included).
- **What the translation does.** `Tx::stmts` keeps each statement's value,
  block and first instruction; `cond_retval` puts the call's statement at
  the first of the later ones (`cond_stmts_after`). Test:
  `tests/mali_snir_frag20.rs`.

#### 6.5.8 Sampler indices after structure uniforms: `nir/lower_samplers.rs`

- **Mesa.** `gl_nir_link_uniforms` gives each sampler an index in
  `get_next_index` order; a structure uniform holds no sampler of its own
  until `gl_nir_lower_samplers_as_deref` splits one out (`:144-230`), so a
  structure the translation made whole takes no index and the samplers
  after it keep theirs.
- **What the pass does.** `opaque_indices` numbers the split-out
  `lower@<path>` variables and the plain samplers in that order, so a
  sampler declared after a structure uniform gets the index Mesa gives it.
  A structure that holds samplers beside values takes as many indices as it
  has samplers where it stands (`struct_sampler_count`), and its split
  variable takes its member's index in it (`struct_sampler_index`).
- **Refuses.** A sampler array read at a run-time index (the
  `texture_offset` and `sampler_offset` sources), a sampler the link gave no
  index, an array of structures that hold samplers, and more than 32 sampler
  uniforms. Tests: `tests/mali_snir_sampler_after_struct.rs`,
  `tests/mali_snir_sampler_instruct.rs`.

#### 6.5.10 A grafted local's dead `lowerp` read: `src/shaderc/online/nir/from_ir/`

- **Mesa.** `do_dead_code_unlinked` removes an assignment nothing reads but
  leaves the `lowerp = f2f32(var)` statement a 32-bit reader of a 16-bit
  local made; `do_tree_grafting`, the next pass
  (`glsl_parser_extras.cpp:2601-2602`), then moves the local's store into
  that statement, with the store's and the read's conversions.
- **What the translation does.** `Chain::DeadLowerpGraft(s)`
  (`src/shaderc/online/nir/from_ir/mod.rs`, `s` the value id of the local's
  store) marks such a read. `grafts` in
  `src/shaderc/online/nir/from_ir/glsl_ir.rs` sets it where a graft's only
  read is already a `Chain::DeadLowerp` (the store becomes
  `Chain::GraftStore`). `Tx::dead_lowerp_graft` in
  `src/shaderc/online/nir/from_ir/precision.rs`, called from
  `src/shaderc/online/nir/from_ir/alu.rs`, makes the graft's read
  (`graft_read`: the store's conversion on the right-hand side, then the
  read's) and hoists the `lowerp` statement alone, as `Tx::dead_lowerp`
  does for an ungrafted one.
- **Refuses.** A result that is not a 16-bit local's 32-bit conversion
  (a 32-bit result that is the right-hand side itself), by name: "a dead
  assignment's 32-bit read of a grafted local that is no 16-bit one".

#### 6.5.11 Cubes read as layers: `src/shaderc/online/nir/mod.rs`, `snir/pan_lower_tex.rs`

- **Not Mesa's.** A build that reports ES 2.0 reads a vertex shader's cube
  look-up as the 2D array of the cube's six faces
  (`docs/notes/mali-cube-noseam.md`).
- **What the path does.** Whether a shader reads its cubes so is a
  function of the shader: `cube_as_layers` in
  `src/shaderc/online/mali/snir/pan_lower_tex.rs` is true for a vertex
  shader when `vertex_cubes_as_layers()` (`src/shaderc/online/mali/mod.rs`)
  holds. The product alone sets that state; nothing in the pass loop
  derives it from the program. `va_lower_tex` then stages S, T and the
  layer `u2f32(face >> 29)` with the array bit, and the look-up stays a
  cube (not an array), which `snir/select.rs` reads as a 2D array of the
  face layers and records in `cube_layers`
  (`src/shaderc/online/mali/snir/product.rs` publishes it as
  `MaliShader::cube_layers`, a subset of `cube_samplers`).
  `Tex::array_is_lowered_cube` (`src/shaderc/online/nir/mod.rs`) is the
  NIR field Mesa keeps for a cube lowered to an array. Only the field
  exists here: it is false for every look-up the translation and the parser
  make, and `nir_opt_cse` (`src/shaderc/online/nir/opt_cse.rs`) compares it.
- **Refuses.** A real `sampler2DArray` look-up (a 2D or 3D array look-up
  with no reference) is still refused by name in `snir/select.rs`:
  "a 2D array or 3D look-up (no reference checks it yet)".

#### 6.5.12 The published uniform block: `src/shaderc/online/mali/snir/product.rs`, `fau.rs`, `mod.rs`

- **Mesa.** A program that loads a uniform from memory (an `LD_PKA`: an
  element read at a run-time index, or a push that overflowed the FAU)
  has `ubo_mask` bit 0 set, and the state tracker uploads the uniform
  parameter storage whole as UBO 0.
- **What the product does.** The layout is
  `select::ubo_layout` (`src/shaderc/online/mali/snir/select.rs`, 6.5's
  uniform layout), taken per stage in `compile_program`. After
  `finish_passes_nir` the run keeps that layout only when `memory_loads`
  finds an `LD_PKA` in the program (`product.rs`); `loaded_block` merges
  the runs of a stage into the layout of `StageCode::ubo`, and
  `MaliShader::ubo` (`src/shaderc/online/mali/mod.rs`) is filled from it,
  so the frame uploads the block. A stage left with a push-fallback load
  (a load past the FAU's words that `push_ubo` leaves in memory) publishes
  `StageCode::ubo` the same way. `loaded_block` refuses, by name, two
  vertex variants that load in different layouts and a layout with a word
  no uniform of the stage covers.
- **`fau::push_ubo`** (`src/shaderc/online/mali/fau.rs`) takes an
  `fp16_loads` argument: true on the shader NIR path
  (`early_passes_nir`), where a load of the fp16 block's words may stay in
  memory; false on the old path (`finish_passes`), which refuses it.
- **`finish_passes_nir`** (`src/shaderc/online/mali/mod.rs`) returns
  `Compiled { ubo_loaded, .. }`, the answer of `fau::push_ubo` taken by
  `early_passes_nir`.

#### 6.5.13 The refusal text: `src/shaderc/online/mali_codegen.rs`, `mali/entry.rs`, `online/backend.rs`

- **What it does.** With `mali-shader-nir` on, a program the shader NIR
  path refuses is reported at `glLinkProgram` with the shader NIR path's
  own stop first, "... is not lowered yet (<pass>: <shape>)", and the old
  walks' refusal (the text the stage waited with at `glCompileShader`)
  after it, as "; the old path's refusal: <text>".
  `MaliError::ShaderNir { pass, shape, old }` carries it
  (`src/shaderc/online/mali_codegen.rs`; `MaliError::after` adds the old
  text); `compile_program_stage` in
  `src/shaderc/online/mali/entry.rs` returns the reason instead of
  dropping it; `snir_program_stage` and `awaiting_refusal` in
  `src/shaderc/online/backend.rs` pass it to the report. The code either
  path emits and the text without the feature are unchanged. Test:
  `a_shader_nir_refusal_names_its_pass_and_shape_before_the_old_path_s`
  (`src/shaderc/online/mali/tests.rs`).
- **In the slices.** `refusals.tsv` of a `--shader-nir` slice
  (`tools/cts/mali-deqp-run.sh`) records the first refusal line the library
  printed, so it carries that text: the shader NIR stop first, the old
  path's text as the suffix. A tally by refusal text reads the head of the
  line for the shader NIR stop.

### 6.6 Lowerings added in the matrix-product, constant-matrix, aggregate-constant, parameter and variable round

Each entry says which GLSL front-end step or Mesa pass the code follows, and
what it still refuses. The paths are under
`src/shaderc/online/nir/from_ir/` unless the entry says otherwise. This
section records designs, not results.

#### 6.6.1 Matrix products read by several users, grafted or mediump: `matrix.rs`, `glsl_ir.rs`

- **Mesa.** `m * v` is `do_mul_mat_vec`: a sum of the matrix's columns
  scaled by the vector's lanes. `do_tree_grafting` moves a product to its
  one read before `do_mat_op_to_vec` flattens it, and `lower_precision`
  makes a mediump product at 16 bits.
- **What the code does.** `mat_vec_chains` took the columns of a uniform
  matrix only. `product_column` (with `ColumnOf`) now also yields the
  columns of a matrix local, const global, attribute or varying, and
  `Tx::var_mat_vec` builds `do_mul_mat_vec` on the matrix variable, so a
  matrix read for several users is read column by column as Mesa does.
  `product_reads_local` follows the product's columns.
- **A product grafted into its read** (`res = m * v;` read once in
  `vec4(res, 1.0)`): `whole_product` (`glsl_ir.rs`) makes the product a leaf
  of the grafted right-hand side, and `graft_held_products` keeps it in the
  statement of the read, because the graft happens before the matrix
  operation is flattened.
- **A mediump product** is `lower_precision`'s: a 32-bit matrix's `f2fmp`
  is flattened first, a 32-bit vector's `f2fmp` sits in its `mat_op_to_vec`
  temporary, and the product runs at 16 bits (`var_mat_vec`).
- **Refuses.** A matrix product whose operands are not two matrix
  variables stays refused by name where the constructor and operation
  lowerings of the matrix items have not taken it (`locals.rs`).

#### 6.6.2 Constant matrix products and reassociated constants: `glsl_const.rs`, `reassoc.rs`

- **GLSL.** `ast_to_hir` folds constant expressions, and
  `opt_algebraic`'s `reassociate_constant` and `do_rebalance_tree` move or
  fold the constants of a tree of sums or products. The folded value has
  the order of the evaluation GLSL does, not the one the IR has.
- **What the code does.** `glsl_const.rs` `mat_term` evaluates a matrix
  product's terms (`Origin::MatVec`) as the `mul` template of
  `ir_expression_operation.py` does: each lane a sum from 0.0 of the
  products in column order, nothing fused. `++` and `--` of a constant is
  the sum it is, and a `?:` of a constant condition is the operand the
  condition's first lane chooses (`ast_to_hir.cpp`).
- **`reassociation` and `reassociated`** (`glsl_const.rs`) follow
  `reassociate_constant`: a tree nothing reads (an expression statement)
  is skipped; two negated literals of a tree are made literals; a `const`
  variable's read beside the constant is taken as the literal it becomes;
  after the grafts a constructor is a constant only where `ast_to_hir`
  folded it; a grafted local's read in a tree of constants is its
  right-hand side. `reassoc.rs` is the walk over the module's values that
  finds the trees and rewrites them.
- **An integer tree** of three or more sums or products is rebalanced as
  `do_rebalance_tree` does a float one (`Tree::dsw` in `glsl.rs`, taken by
  the shader NIR entry only); one whose `is_reduction` the IR does not tell
  is refused by name.
- **A const local holding a folded constant matrix** (`const mat3 a =
  mat3(3.0) * mat3(4.0);`) is folded whole and assigned as `ast_to_hir`
  does, as a copy of a matrix `const_temp` (`locals.rs` `local_constant`,
  6.6.8); the `math_mat_*` programs are Mesa's words.
- **Refuses.** `m1 * m2 * v` (the IR's `m1 * (m2 * v)`) stays refused.

#### 6.6.3 Aggregate constants and copies: `aggregates.rs`, `aggregate_uniform.rs`, `statements.rs`

- **GLSL.** `const S s = S(..)` is folded by `ast_to_hir`; a structure so
  read nowhere else goes with GLSL's dead code. `Light l = u_lights[ndx]`
  is one copy of the element at a run-time index, split by NIR into a
  copy per member.
- **What the code does.** The front end marks a `const` local structure's
  initializer (`Origin::Whole { slot, rhs, konst }`). `glsl_const` reads
  `konst` as the variable's constant value. A structure read nowhere else
  is dropped; one read elsewhere, or a structure of constants that is not
  `const`, is assigned its constant leaf by leaf (`const_structures`,
  `Tx::constant_structure_store`, `aggregates.rs`).
- **The element's copy.** The index is evaluated once; the code makes
  `deref_var`, `deref_array`, and a `deref_struct` and `load_deref` per
  member (`aggregate_uniform.rs` `uniform_copy`, `aggregates.rs`
  `mark_copy`, `Tx::uniform_copy_deref`).
- **An assignment's value.** `(i.x += i.y) < i.z` reads the
  `assignment_tmp` of the written lanes, stored back through the left-hand
  side's swizzles (`statements.rs` `Tx::assign_tmp_lanes`).

#### 6.6.4 Inlined parameters: `user_calls.rs`

- **Mesa.** Inlining binds a parameter to the argument; `glsl_to_nir` makes
  no `param` for a sampler (the call's parameter is the uniform's deref),
  and evaluates a dereference's index once.
- **What the code does.** The compares of one select over a run-time index
  share that single read of the index (`index_compare`, `Emit::shared`).
  An int parameter that indexes an array of one at run time is read at
  element 0 with no compare, and `glsl_to_nir`'s `load_deref` of the index
  stays unread (`Emit::dropped_index`). A sampler parameter is bound to
  the uniform by name in the front end, and nothing is made for it.
- **A constant argument or result.** The front end makes one constant of
  equal literals, and the record of a call knows a read of a parameter,
  or of the call's result, by its value. A constant argument and a
  returned constant are therefore constants of their own, in the lanes
  the call reads (`lower.rs` `own_constant`), only where the IR keeps its
  origins, and `set_splat` records their readers' forms: the read is of a
  variable, not of a literal. A division by a constant parameter is a
  division by the variable's read (`user_calls.rs`; the front end had
  folded its reciprocal).
- **A sampler array's unread tail.** A structure array passed whole may
  have trailing elements no look-up reads. Mesa's `update_array_sizes`
  shrinks the array to its last read element; the split variable here keeps
  its size. The element numbers still agree when the unread ones come after
  the last read one, the structure has one sampler member and the stage
  reads no sampler declared after it (`tex.rs` `unread_trail`); every other
  unread shape is refused by name.
- **Sampler parameters.** A structure holding a sampler, or an array of
  them, passed to a function is bound to the uniform by name, and the
  unread trailing elements of a one-member structure array are admitted
  (`unread_trail`); the `snsst` fnarg and arrfnarg programs are Mesa's
  words. No refusal of a sampler argument is listed here any more.

#### 6.6.5 Aliased attributes, `gl_FragData`, array slots and `gl_DepthRange`: `vars.rs`, `uniform_index.rs`

- **`gl_FragData[0]`** is its own output at `FRAG_RESULT_DATA0`, as GLSL
  declares the array, and `nir_lower_fragcolor` leaves it alone
  (`Tx::frag_data_location`). At a run-time index it is 6.6.12's.
- **An array slot as a variable.** `x[2] = x[3] = 0.0;` stores an
  assignment's value into a slot. `Tx::assign_tmp` makes GLSL's
  `assignment_tmp` and takes the slot's chain as the left-hand side
  (`aggregates.rs` `store_slot_deref`).
- **`gl_DepthRange`.** Panfrost sets `PackedDriverUniformStorage`, so the
  state tracker does not run `st_nir_lower_builtin`, and `gl_DepthRange`
  stays `glsl_to_nir`'s structure uniform. `struct_uniforms` takes it
  (`DEPTH_RANGE`), and `io_link.rs` `lower_uniforms` places its state
  parameter right after the uniforms, unpadded, four words.
- **Aliased attributes.** Two attributes bound to one location are read
  through dEQP's `glBindAttribLocation` map; without the bindings Mesa's
  link fails too, so the sources alone stay refused past the slots.
- **Consecutive ifs on one condition** that `nir_opt_if` merges are merged
  too: the translation builds GLSL's `matrix_tmp` and `flattening_tmp`
  (`matrix_arg.rs`, `Origin::MatrixArg`), which keep each `if` out of the
  first round's `nir_opt_peephole_select`, so the next round's merge finds
  them. `tests/mali_snir_ifmerge.rs` pins the `bind_aliasing` programs.

#### 6.6.6 The scratch arena: why it ran out and how its use was redesigned

- **Cause.** The dEQP-GLES2 `uniform_api.random` programs call small
  compare functions hundreds of times and each call is inlined. The
  arena's size was not the defect: a run held dead table entries, every
  rewrite of the module, the control-flow lists' slack, a phi builder slot
  per value per block, and the other stage's unoptimised shader. 7.5
  gives the rules that keep these and later holdings out of a run, among
  them what `snir/product.rs` drives (`at_ssa_owned`, `keep_prog`,
  `ahead_of_link`).
- **What decides the fit.** The runs' peak (`Program::scratch_peak`) is the
  largest phase of the link and the three runs of 7.4. The size of `store::SCRATCH_BYTES`
  was not changed; a new lowering that holds a value per use or per
  inlined call has to give it back at its step as the others do.
- **A program that fits now.** A sampler in a nested array of structures
  was a missing lowering, but those programs are large as well: once
  `uniform_api.random.3` and `.23` were lowered, the arena stopped them.
  Both fit now; 7.5 gives the rules that hold them in the scratch and the
  test that pins them.

#### 6.6.7 Constant `all()` and `any()` of a `bvec2`

The front end evaluates a constant call of `all` or `any` on a `bvec2`
before the translation, so the program compiles to Mesa's words in both
stages with no lowering of its own. The shape is pinned byte-equal by
`tests/mali_snir_bvec_allany.rs`, which declares its gate row in its header.

#### 6.6.8 Matrix constructors with converted arguments: `mat_ctor.rs`

- **GLSL.** `ast_function.cpp` (`convert_component`, :2416-2435) converts an
  argument of another base type to float before it fills the matrix:
  `mat_ctor_vec = b2f(x)` or `i2f(x)`, which tree grafting moves into the
  column's store where the argument fills one column. A mediump result is
  `lower_precision`'s `f2fmp`.
- **What the code does.** `converted_arg` finds the read `x` of a bool or
  int vector that only the conversion reads and whose lanes are in order
  (`converted` is its scalar form). `Tx::ctor_converted` defers the read to
  the store that uses it, builds the conversion, and for a mediump
  constructor puts `f2fmp` into a mediump temporary. An argument that
  fails these tests stays with the constructors `mat_ctor.rs` builds
  already, or is refused by name.

#### 6.6.9 Column stores and local constants: `locals.rs`

- **GLSL.** `m[j] = v` and `m[j][k] = x` are assignments to a
  `deref_array` of the matrix variable, with a write mask for the lanes.
  A local initialised from constants is the copy of a matrix `const_temp`.
- **What the code does.** The front end stores a column as a plain store to
  the column's local; `column_store` recognises it and `Tx::column_lhs`
  builds the dereference of the matrix variable. `local_constant` reads the
  columns of a constructor of constants and `local_constant_store` makes
  the `const_temp` and its copy. `x = +m` is the copy `x = m` (GLSL's `+m`
  is its operand).

#### 6.6.10 Constant built-in calls: `glsl_const_builtins.rs`

- **GLSL.** `ast_function.cpp` runs the body of `radians`, `degrees`,
  `step`, `smoothstep`, `mix` and `matrixCompMult` on constant arguments,
  each `ir_expression` of it the C expression of
  `ir_expression_operation.py` on `float`, rounded once per operation, in
  the body's order. A float argument of a vector call is broadcast.
- **What the code does.** The module evaluates the calls in that order and
  with `MIN2`/`MAX2` semantics for `min` and `max` (a NaN operand gives the
  other one), nothing fused, so the folded constants carry Mesa's bits and
  `glsl_const.rs` takes the result as the call's value.

#### 6.6.11 Integer trees across grafts and nested sampler arrays: `reassoc.rs`, `tex.rs`, `link_uniforms.rs`

- **Integer trees.** `across_grafts` walks integer sums and products as it
  walks float ones (literals are `ConstI32`; Panfrost lowers no integer to
  16 bits, so no precision class applies). A literal beside a tree whose
  literal the walk meets across a grafted local, each read on the way
  whole, is swapped as GLSL's `reassociate_constant` swaps it; a tree of
  identities round one leaf comes out alike and is left as it is
  (`integer_trees`, `identities_of_one_leaf`). A computed constant tree
  needs no order at all: two's complement gives the same value in any order.
- **Nested sampler arrays.** A sampler in an array of structures is split
  into one variable per member (`tex.rs`), each an array over the arrays
  round it. `update_array_sizes` shrinks the array of structures to its
  last element read; `link_uniforms.rs` `resize_split` gives each split
  variable `len * inner` elements, so the sampler indices are
  `nir_lower_samplers`'s.

#### 6.6.12 `gl_FragData` at a run-time index: `vars.rs`

Mesa keeps GLSL's array of 8 and stores at the index; the lowering of
indirect derefs to if/else trees leaves every element written on one path,
so each render target takes the one value and the index is read no more.
`frag_data_index` finds the store's index (an int read the store follows),
`frag_data_index_uses` counts it as one use more so the value is made as
`glsl_to_nir` makes the deref's index, and `Tx::frag_data_store` makes the
same store.

#### 6.6.13 A void function's early return

A `return` of a void function before its end, in the structured form (an
`if` whose branch always returns, with what follows in the other branch),
needs no flag and no slot and is built as it stands. The flag form (a
return in a loop, or in a branch that returns on some paths only) is not
this section's: it is refused by name where the front end meets it
(`lower.rs`).

#### 6.6.14 A slot with a highp and a mediump varying: `io_link.rs`

One step of the link is not Mesa 26.2.1's. `nir_opt_varyings` puts a highp
and a mediump varying into one slot when they fit, each load with its own
precision. `nir_unlower_io_to_vars` then makes one variable of the slot with
the precision of the access it meets first (`create_vars`,
`nir_unlower_io_to_vars.c:385-386`). A mediump one is loaded at 16 bits on
arch 7 (`nir_lower_mediump_io`), the highp varying with it: 2.9995 becomes
3.0, 2049.0 becomes 2048.0, 70000.0 becomes infinite. GLSL ES gives a highp
varying more than that, so our `unlower_io_to_vars` makes a fragment input
mediump only when every load of its slots is (issue #36833). The vertex
shader's outputs are as Mesa makes them: they are stored at 32 bits either
way. Arch 10 loads the slot at 32 bits in Mesa too. Below `tools/mali/testdata/v7`,
a program whose words are ours and not Mesa's for this has ours in
`<name>.fs.ours`, next to Mesa's in `<name>.fs.code`.

Later Mesa does not have the fault: its b2c14af89276 (after 26.2.1) makes a
mediump varying 16-bit before `nir_opt_varyings`, which gives 16-bit and
32-bit varyings slots of their own, and panfrost's GL path no longer makes
variables of the slots. A Mesa 27.0-devel of 2026-10-25 draws the picture
`slots` right on the G31. That change stores mediump varyings at 16 bits and
so moves the words of many more programs; it comes with the pinned version,
and our step goes then.

## 7. Shadow mode

### 7.1 Where both paths run

- **In the product: the default of a `gpu-mali` build.** The cfg
  `mali_snir` (src/shaderc/mali_snir_cfg.rs, shared by the build scripts of
  the library, yakogl-shaderc, yakogl-shaderc-mali and yakogl-shaderc-nir)
  is on in every Mali build that does not name the cargo feature
  `mali-old-walks`; naming `mali-shader-nir` turns it on whatever else is
  named (Kconfig `YAKOGL_MALI_SHADER_NIR` default y, CMake
  `YAKOGL_MALI_SHADER_NIR` default ON; off, they name `mali-old-walks`).
  With it the link compiles a program through the new path when the path
  takes it (7.4). With `mali-old-walks` `snir/` is not compiled outside
  `host-test` (decision 1), and the old path is the only path. Code and
  tests ask `cfg(mali_snir)`, never `feature = "mali-shader-nir"`, which
  reads "off" in the default build (`tools/source_rules.py`, rule
  `mali-snir-cfg`).
- **The route as a run-time switch in a `host-test` build:** the product's
  route (the waiting stage at glCompileShader, `vs_for_fragment` and
  `link_by_sources` in `online/backend.rs`, `snir/product.rs`) is compiled
  with `host-test` too, and taken where `mali_codegen::shader_nir_route()`
  says so: always with `cfg(mali_snir)`; in a `host-test` build with
  `mali-old-walks`, on a test thread that called `set_shader_nir_route(true)`
  (a thread-local switch, off by default, so tests in parallel do not race
  and every other test keeps the old path). `tests/mali_glmark2_corpus.rs`
  turns it on, so its verdicts are those of the glmark2 board build under
  each of its gate rows; `tests/mali_snir_route_switch/` holds the switch
  to that (its gate row names `mali-old-walks`). With the switch off a
  record key is the old path's (`SnirPartner::NONE` adds no bytes). The
  Zephyr and dEQP images take the path as every Mali build does; the
  overlay `driver/samples/zephyr/deqp/old-walks.conf` (`MALI_SHADER_NIR=0`
  in the image scripts) builds an image of the old walks alone.
- **In host tests:** a new test file `tests/mali_snir_shadow.rs` (not in the tree: removed or never committed) walks every
  committed pair (`tools/mali/testdata/<name>.{vert,frag,expect.json}`, the
  set `tests/mali_ref/mod.rs` reads). For each stage it runs the classifier;
  for a stage in class it compiles through the new path (an entry
  `mali::compile_module_nir`, `cfg(feature = "host-test")`, the twin of
  `compile_module_on`, `mod.rs:1272`) with the same link facts the old path
  gets (`compile_pair` in `tests/mali_ref/mod.rs:189`, the GL program's
  relink and link). The old path runs as today.
- **In `snir/` unit tests:** the printer, the passes and the folds against
  hand cases and `tools/mali/testdata/nir_fold_vectors.txt`.

### 7.2 How results are compared

Two checkpoints, each against Mesa, never only against the old path:

1. **The NIR at selection.** Mesa prints it for every variant under
   `BIFROST_MESA_DEBUG=shaders` (`bifrost_compile.c:4409-4415`), and
   `tools/mali/drm_shim_ref.sh` keeps that output in `<prefix>.stderr`
   (`drm_shim_ref.sh:18`, `:100-101`; example
   `tools/mali/testdata/fbload_fbload.stderr:2-50`). A new script
   `tools/mali/nir_refs.sh` re-runs the shim for each committed pair (a
   host with `MESA_PAN_TREE`), cuts each `impl main { ... }` block, and
   normalises it: header lines and `decl_var` lines dropped, SSA names
   renumbered in order of definition, `// name` comments dropped, everything
   else (sizes, swizzles, intrinsic indices, constants) kept. It commits one
   small file per pair, `tools/mali/testdata/<name>.nir.sha`: one line per
   variant (`vs.position`, `vs.varying`, `fs`) with the SHA-256 of the
   normalised text. One file per pair keeps parallel pull requests free of
   conflicts (no shared list, no count line). The full texts are not
   committed (about 3 KB a variant, about 10 MB for all pairs, an estimate);
   the script writes them to a local directory for debugging. With a debug
   Mesa build, `NIR_DEBUG=print_vs,print_fs` prints the NIR after every pass
   (`tools/mali/README-pan_shc.md:378-381`), which locates the first pass
   that differs.
2. **The words.** The new path's regions, `work_reg_count`, preload and FAU
   against the reference's (`tests/mali_ref/mod.rs:583` `differences`), and
   against the old path's output.

**An early checkpoint for the translation alone.** The two checkpoints above
need every pass of section 5, so they give their first number late, and the
questions that can change this design (Q1, Q3, R2, R3) are all about the
translation. The shim reference is a debug build (`drm_shim_ref.sh:60`), so
`NIR_DEBUG=print_vs` and `print_fs` work on it today. `nir_refs.sh`
therefore also keeps one early point per stage, the line `ssa` in
`<name>.nir.sha`.

- **Why not `glsl_to_nir`'s own print.** It still holds Mesa's GLSL IR: an
  empty function `gl_mesa_tmp_<hash of the source>`, user functions not
  inlined, constructor and constant temporaries as variables (`vec_ctor`,
  `const_temp`, `mat_ctor`, `flattening_tmp`) read through `deref_var`.
  `ir::Module` records none of these, and Mesa's first variable passes
  remove them all. (Measured for #11273 on the 1,575 pairs.)
- **Where the point is.** `NIR_PASS` prints a pass's name before the pass
  runs, and the NIR after it only when the pass changed the shader
  (`nir.h:5264-5296`); both only for a stage `NIR_DEBUG` names. So a dump
  alone does not say where in the chain it is, and the point is fixed by a
  name instead: **the first `nir_opt_find_array_copies` in the stage's own
  stream** (one draw with `print_vs`, one with `print_fs`). That name is
  printed only by `gl_nir_opts` (`gl_nir_linker.c:67`), right after its
  `nir_lower_vars_to_ssa` and `nir_remove_dead_variables` (`:55-66`), in the
  first round the linker runs for the stage. The reference is the last dump
  of the stage before that name: locals are SSA values, no optimisation of
  `gl_nir_opts` has run.
- **What the line holds.** `<variant> ssa : <sha256> : <pass>,<pass>,...`:
  the hash of the normalised dump, and the names of the passes that printed
  a dump before the point (the passes that changed this shader), in order.
- **What the shadow test does with it.** The translation's output stands
  for the passes that only undo GLSL IR form (`nir_lower_variable_initializers`,
  `nir_lower_returns`, `nir_inline_functions`, `nir_opt_deref`,
  `nir_split_var_copies`, `nir_lower_global_vars_to_local`,
  `nir_lower_var_copies`); the test then runs `lower_vars_to_ssa` (S6b) and
  the removal of dead variables. Any other name in the line's list is a pass
  Mesa needed here: the test runs our port of it, or gives `refused` with
  that name when there is none yet (`nir_lower_mediump_vars`,
  `nir_opt_constant_folding`, ...). So the early number never reports a
  `differ` that is only a pass not written yet.

This number needs S1, S10a, S6b's `lower_vars_to_ssa` and the S12 script,
and it is the first one the work produces.

Per stage and pair the test gives one verdict: `equal` (both checkpoints
equal), `nir-equal` (NIR equal, words not yet comparable before step S11),
`refused` (with the guard or gap text), or `differ`. **The test fails on any
`differ`**: the new path must be Mesa's or refuse, which is the rule the walks
follow too. It prints the counts per verdict; it pins none (a pinned count
is a line every branch edits). `#11252`'s differential gives the same counts
per commit over the whole corpus, with the new path as a column.

### 7.3 The rule for moving a class to the new path

A class is a classifier predicate (section 1 is the first one: "VS,
straight-line, float, highp, no tex, trivial link"). It moves when, at one
main commit:

1. every committed reference pair in the class is `equal` through the new
   path (0 refused, 0 differ in the shadow test, for that class);
2. on #11252's corpus run, no shader of the class that is `equal` on the old
   path is anything else on the new path, and the new path's `equal` count
   for the class is at least the old one's;
3. the board result of the class does not depend on this move (words are
   equal), so no board run is needed; a class whose words were not all
   compared (a corpus shader without a reference) is drawn first.

### 7.4 How the product takes the new path (step S13)

The unit the new path compiles is the program, not the stage, so
`compile_stage` cannot ask `scope::owns` per stage, as this section first
said. A stage gives no words without the other: the link's
`nir_link_varying_precision` and `nir_opt_varyings` read both shaders, the
varyings' places come from both modules (`link_varyings::Placement`), and
the fragment shader loads from the vertex shader's varying layout, whose
`generic_size_B` is also the frame's varying size. Both sources, the
attribute map and the fp16 names of each stage are known together only at
glLinkProgram. The two stages are translated and linked once
(`snir/linked.rs`), and each of the three programs (the vertex position and
varying variants, the fragment shader) is a run on a copy of its linked
shader (`snir/product.rs`, and `snir/product_bifrost.rs` for arch 7), as
Mesa clones the linked shader for each compile (`panfrost_shader_compile`,
pan_shader.c:105).

- **glCompileShader**: the old path, as before. Only when it refuses the
  stage with a back-end gap and the stage alone is in the class (the front
  end with the origin table, then `scope::owns`), the compile succeeds
  with a record that has no code and keeps the refusal
  (`MaliShader::awaits_program`). Mesa compiles at glLinkProgram too.
- **glLinkProgram**: `compile_vs_linked` (always called, backend.rs
  `vs_for_fragment`) asks the new path for the whole program. If it takes
  it, the vertex record is published under a key chained with the
  fragment shader object's key; the link (`link_by_sources`, after the
  GLSL link rules) then takes the same program's fragment record, keyed by
  the vertex record's key. Both records carry one program key
  (`MaliShader::program`), and `link_shaders_mali` pairs them as they are:
  the varying layout is in their words. A stage of a program with a stage
  of the old path is refused by name.
- **The fallback**: a program the new path refuses at any step (the
  classifier, the translation, a pass, the selection, the record, the
  scratch) is compiled by the old path exactly as before. A stage that
  waited for its program then fails the link with its own old refusal,
  so a program refused before stays refused; only the call that reports
  it moves from glCompileShader to glLinkProgram.
- **The samplers**: a look-up reads index `texture_index` of its stage's
  texture and sampler tables, Mesa's index of the sampler uniform's
  element in that stage (`gl_nir_link_uniforms`, lower_samplers.rs
  `opaque_indices`); st/mesa binds the unit of that element there
  (`SamplerUnits[i]`, st_atom_texture.c:114-155). Each stage's record
  maps index i to the element's sampler binding of the front end's
  reflection, in the form the old path publishes and the draw reads
  (`MaliShader::samplers`, `sampler`, `cube_samplers`; product.rs
  `Samplers`).
- **What the record needs and the path does not give yet** is refused by
  name, so the old path takes the program: a look-up whose explicit level
  a sampler-state variant remaps (the ES 2.0 magnification switch,
  lodkey.rs, in a build that reports ES 2.0), a vertex shader's cube
  look-up in such a build (the old path reads it as six layers,
  `cube_layers`), a descriptor index no look-up reads below one that is
  read (st/mesa binds no texture there, the draw binds one at every
  index), a flat varying, and a varying layout that does not end on a
  whole word. A program that loads from the uniform block in memory (an
  `LD_PKA`) keeps the block's layout in its record (`loaded_block`, from
  `snir/select.rs ubo_layout`), which the frame uploads as UBO 0. A variant of a new-path
  record (sampler state, varying order) is not compiled again by the old
  path.
- **The proof** that no program loses: `tools/mali/route.sh measure` over
  the committed pairs and the dEQP programs with `mali-old-walks` appended
  to `YAKOGL_MALI_ROUTE_FEATURES` and without it (the default, the path),
  then `route.sh compare` of the two: every program the old path compiles
  is as before or Mesa's in words, FAU words and facts.
- **The default** (issue #11251, step 5): a `gpu-mali` build takes the
  path; `mali-old-walks` builds and measures the old walks alone. The
  Mali test rows run on the path; a test that pins a verdict of the old
  walks asks `cfg(not(mali_snir))` and declares a gate row of its own
  feature set plus `mali-old-walks` in its header, and the Mali clippy
  rows lint the set with `mali-old-walks` beside the default one. To run
  a test on the old walks alone:

      cargo test --no-default-features \
          --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks \
          --test <name>
- The old walk code for a class is removed when no class uses it any more
  (the road note: the new half replaces `nir.rs`, `nir_fs.rs` and
  `vec16.rs`), each removal its own commit.

### 7.5 The scratch arena

A program's link and its three runs (7.4) work in the product's scratch
(`store::SCRATCH_BYTES`). `snir/product.rs` `compile_program` takes all
that is left of it as one arena. Each run parks its words at that arena's
far end (`Arena::park`), and they are moved to the front of the buffer
afterwards (`Codes`). The caller's record is made after the runs, in the
room that then goes back. Nothing is set aside for it beforehand.

The arena (`arena.rs`) is a bump allocator, and nothing goes back by
itself. `Arena::give_back` returns a slice (to the bump pointer when it is
the latest allocation, otherwise as a free block that a later allocation
may take), `Arena::reset_to` returns everything above a mark, and
`Arena::pack_above` moves what is still alive down to a mark. What fits is
decided by the largest moment of the whole compile, not by the sum of its
steps. So the rules below all say the same thing for one place each: a
table that is read no more goes before the next large step, and nothing is
held once per use, per branch or per inlined call if it can be held once.

The paths below are under `src/shaderc/online/`: `snir/` and
`product.rs` are in `mali/snir/`, `pipeline/` is `mali/snir/pipeline/`,
and `from_ir/` and `glsl_const.rs` are in `nir/`.

#### What a run holds

- **A pass of the pipeline gives back all it allocated.** The shader is
  the only thing that lives from one pass to the next, so `pipeline/mod.rs`
  `kept` (under `pass`, `passes`, `silent` and `guard`) ends each pass with
  `Shader::compact(mark)` (`nir/shader/compact.rs`), or with
  `Shader::compact_unchanged` when the pass changed nothing. Rule: a pass's
  closure returns its progress alone. It keeps nothing that the pass
  allocated, captures only what was made before it, and changes no other
  shader. Work on the shader goes through one of those four, not beside
  them.
- **A table that grows by doubling leaves its old buffer, so the large
  ones grow in chunks.** A translation grows the shader's tables to their
  end with other things allocated after them, and a buffer left behind
  is often not taken again. The def, source, variable, block,
  control-flow node, constant and const-index tables are therefore
  `ChunkVec`s (`arena/chunked.rs`; the chunk sizes are
  `DEF_CHUNK_SHIFT` and its neighbours in `nir/mod.rs`). The first chunk
  grows as a vector does, so a small shader takes what a vector would;
  every later chunk is allocated whole and does not move when the table
  grows. The packer takes each chunk and the directory on its own
  (`ChunkVec::blocks`, `ChunkVec::relocated`). A run read as a slice (a
  `load_const`'s values, an intrinsic's slots) lies in one chunk
  (`ChunkVec::push_run`); an instruction's sources may cross two and are
  read entry by entry. Rule: no such table is taken as one slice, and
  only a run made by `push_run` is read as one. `preds` still doubles: a
  block's predecessors are one range with no bound on its length, which a
  chunk might not hold.
- **The next compact takes the holes back.** While the shader is at the
  top of the arena where the last compact packed it
  (`Shader::compact_mark`), the next compact packs from the start of that
  region. A packed table keeps a little room (`AVec::block`), so a pass
  that adds a few instructions grows it in place.
- **The instruction table grows at the far end.** It is read as one
  slice, so it is not chunked. In the translation and in the vertex
  shader's common passes it is at the arena's far end
  (`Shader::instrs_to_far_end`, `instrs_from_far_end`), where it grows
  without leaving a buffer behind. It grows by a quarter and by `FAR_ROOM`
  at most (`AVec::far_cap` in `arena.rs`), because a fraction alone puts
  no bound on the unused room of a large table.
- **An instruction's entry holds no pass's scratch number.** Only a few
  passes number instructions (Mesa's `nir_instr::index`), and a field for
  it would be paid by every instruction of every shader. Such a pass takes
  an `InstrNumbers` table (`nir/shader/index.rs`) and gives it back at its
  end. Rule: what one pass alone reads goes into the pass's table, not
  into `Instr`.
- **Dead entries.** `nir_instr_remove` leaves an instruction's entry and
  those of its def and sources in the tables, and every later pass sizes
  its work from the tables' lengths. `Shader::sweep` drops them at the end
  of a pass when at least half the instructions are dead,
  `Shader::sweep_entries` drops them however few they are, and
  `Shader::sweep_dead` drops the dead variables too (the `ssa` point,
  `product.rs` `at_ssa_owned`). A sweep renumbers, so it runs only where no
  id is held outside the shader: not while `nir_opt_varyings` holds ids
  around its clean-up loop (`Run::ids_held`), and `sweep_dead` not after
  the link has numbered the samplers (`lower_samplers::Bindings` names
  variables from then on). Rule: code that keeps an `InstrId`, `DefId`,
  `SrcId` or `VarId` across passes must say so to the sweep.
- **Entries reused inside one pass.** A pass that removes many
  instructions and makes as many can hand the entries on
  (`Shader::instr_discard`), so the tables do not double. The new
  instructions are then not in creation order in the table. Rule: the pass
  that discards ends the reuse (`Shader::forget_discarded`) before another
  pass reads the shader.
- **The pass's own tables are sized from the shader, not from the worst
  case.** The algebraic passes (`nir/search.rs`) keep per def the number of
  its state among the distinct item sets the run met (`Search::intern`),
  as Mesa keeps a state number, not a bit set over every item of the rule
  table. The phi builder of `nir_lower_vars_to_ssa` (`nir/regs.rs`
  `PhiBuilder`) keeps a hash table of the blocks a value was asked for, as
  Mesa's does, and one block list for all values, not a slot per value per
  block.
- **`nir_opt_copy_prop_vars` has one array of entries.** Mesa clones the
  entries for every branch and loop body. `nir/opt_copy_prop_vars.rs` works
  on one array and records how to undo each change while a branch is open
  (`Copies::begin_branch`, `Copies::end_branch`). Rule: the entries are
  changed only through `Copies::create`, `Copies::remove` and
  `Copies::set_value`. A change made past them survives the branch and is
  read as true outside it. The order of the entries is part of what a
  branch restores, since a lookup takes the first one that fits.

#### The front end and the translation

The translation of a large shader is the deepest step of a compile, so what
lies under it counts as much as what it makes.

- **No front-end module lies under a translation** (`snir/linked.rs`
  `link`). The link and the other stage's translation read only a stage's
  interface, so `product::interface` runs the front end and keeps that
  alone, and `product::at_ssa_owned` runs the front end again right before
  the stage's translation, which owns that module
  (`from_ir::shader_of_owned`). Running a front end twice is the price of
  not holding a module. Only a caller with a `read` (the arch-7 program) sees both
  modules whole, and they go before the translations. Rule: something the
  link needs from a stage is added to the interface (`product::Interface`),
  not kept as a reference into the module. The uniform rows are copied from
  the interfaces before the shaders are made.
- **The vertex shader is small before the fragment shader is translated.**
  `product.rs` `ahead_of_link` runs the link's first `gl_nir_opts` on the
  vertex shader as soon as it is translated (`pipeline::link_opts_ahead`;
  the link's head then starts after it, `Shader::link_opts_run`). Room for
  the lists of varying precisions is allocated before the shaders, so that
  a shader stays the arena's top.
- **Each rewrite of the module replaces the last.** Ahead of its walk
  `from_ir/mod.rs` rewrites the module step by step, and after each step
  `keep_module` keeps the module and the calls' tables and gives the rest
  back (`lower::relocate_with`). Rule: what a new step makes and a later one
  reads is part of the module or is carried there (`Carried`). Anything
  else is gone after the step.
- **Analyses go back before the walk.** `glsl_const.rs` `evaluate` makes
  its result first and gives its work back above it (`Locals`, the base
  table of a grafted evaluation), and `from_ir/glsl_ir.rs` and
  `from_ir/statements.rs` do the same with theirs. `translate` gives back
  the constant values, the blocks' steps and the selects once the walk's
  state is made. It also gives back the module's nodes when the walk reads
  none (`walk_reads_nodes`). Rule: code that starts reading the nodes, or
  one of these tables, during the walk changes that condition with it.
- **A table per value holds only what most values have.** What a few values
  have (a saturate, a holder of a matrix product, a nested graft, a
  temporary) is a list sorted by value id (`from_ir/by_value.rs`
  `ByValue`), which takes nothing for the others. A new fact of that kind
  goes into such a list, not into another table of one entry per value.
  `Chain`, which every value has, stays 8 bytes (an assertion holds it);
  it names values in three bytes (`Id24`).
- **The control-flow tree is made above and kept once** (`from_ir/cf.rs`).
  `structure` builds the tree in what is left of the arena, from the end
  downwards, and `pack` copies the finished one down, each list at its own
  length, then the room goes back. `pack` also writes a run of consecutive
  instructions as one item (`L::Run`). Only `pack` makes it, and code that
  reads the finished tree takes instructions through `L::values`. Rule:
  whatever the tree refers to is copied by `pack`; a reference left into the
  work room is dangling. A branch of an item is a thin reference (`Arm`),
  which keeps every item small. Lists built by doubling give their slack
  back (`AVec::into_fit`), and a pass over the tree allocates only the lists
  it changes (`Rw`).
- **The walk holds what few values say as lists.** The front end's origin
  and splat tables have one entry a value, most at the default. Before the
  walk they become lists by value id (`ir.rs` `Sparse`, `from_ir/mod.rs`
  `listed`) and the tables go back. Rule: a reader asks
  `Module::origin_of` and `Module::splat_of`, which answer from either; the
  `origin` and `splat` fields are empty during the walk when the list was
  taken.
- **The walk reuses its tables.** The work tables of a function's
  initializers are one pair for all calls (`Tx::init_slots`,
  `Tx::init_order`). The records of a call's `const_temp`s are dropped
  once its initializers are stored (`from_ir/user_calls.rs`
  `Tx::drop_consts`), and the next call's take their room. Rule: only the
  `initializers_of` of the function that made a record reads it.
- **A call's variables go to SSA when the call is built.** Every call is
  inlined, and its parameters' copies, locals and temporaries would stay
  derefs, loads and stores until the translation ends. So
  `from_ir/user_calls.rs` `Tx::close_piece` has
  `nir/lower_vars_to_ssa.rs` `lower_closed` lower those of each call `main`
  makes, and what the walk makes next takes their entries. The piece runs
  from the first store of the call's parameters to the store of
  `<name>_retval` (of a call without a value, to its last copy back). In
  the body its variables are all but the locals named outside the call.
  Around the body stand `main`'s own statements, so there they are only
  the call's parameters and `return_tmp`, and only those that no value
  outside the call reads or stores. Of these it takes only a variable for
  which the whole pass makes no phi and no undef; every other one is left
  to the whole `nir_lower_vars_to_ssa`, which still runs once and leaves
  the same shader, numbering included. It is never a refusal. Rules: a
  local that code outside the call names must be left (`Pieces::owner`
  finds them from `LoadLocal` and `StoreLocal`; another way to name a
  local has to be added there), and an instruction the walk still holds
  must be protected. If the walk does name a lowered variable again, the
  stage is translated once more without pieces (`from_ir::reopened`).
- **A lowered variable gives its place to the next one.** A variable of
  which a piece took every `deref_var` out is named by nothing, but would
  keep its entry in the variable table to the end of the walk. Its place
  goes to the next function temporary (`nir/lower_vars_to_ssa.rs`
  `give_slots`, `Shader::var_create`). A place therefore no longer says
  when a variable was made: during the translation each has a creation
  number (`Shader::var_number`), a piece is a range of those numbers, and
  `Shader::vars_to_creation_order` puts the table in that order at the
  walk's end. A variable that one of the walk's tables names keeps its
  place; a local whose variable went is marked (`GAVE`), and naming it
  again leads to the translation without pieces. Rule: a new walk table
  that holds a `VarId` is added to what `Tx::give_slots` keeps.

#### Between the link and the runs

`compact_linked` (`nir/shader/compact.rs`) keeps the two linked shaders and
the stages' uniform rows and drops every other table of the translation and
the link. It runs at the end of `linked::link`, after the fragment shader's
run (`Linked::fragment_done`) and after the vertex shader's common passes
(`Linked::lower_vertex`). The fragment shader's run comes first, on the
linked shader itself, with the linked vertex shader under it; then the
position run works on a copy of the vertex shader and the varying run takes
the shader itself. Rule: what has to live past one of these points is
listed for `compact_linked` or is a plain value outside the arena.

#### The back end after the selection

A run (`product.rs` `run`) runs the pipeline on its shader and selects the
BIR program. After the selection the back end reads and writes only the
program's instruction table (`Prog::ins`) and values on the stack. So
`keep_prog` cuts the table to the program and some room, moves it down to
where the run started and gives everything else back before the back end
starts (the shader's far-end table first, `Shader::drop_instrs`). Rule: a
back-end pass reads neither the shader nor anything the selection made in
the arena.

In the back end (`mali/mod.rs` `finish_passes_nir`, `finish_tail`) a pass
that allocates, or may outgrow the program's table, runs under
`giving_back`, which returns what it allocated and keeps a table that
`Prog::grow` had to move. Rule: a new such pass goes under it, returns
values only, and grows no table of the caller's (`out`, the code, grows
after these passes). The table is cut again after the early passes, which
remove many instructions (`cut_table`). Host-test builds fill what goes
back with `0xa5`, so a late reader fails.

The register allocator (`mali/ra.rs`) does not build Mesa's `n * n` table
of interference. Each node has a row (`Interference`), and each marked
pair has an entry in the rows of both its nodes. The pairs are walked twice: the first walk counts the
rows (`count_interference`), so they are made at their exact length, and
the second fills them. Rules: both walks mark through `mark_pairs`, so
that they see the same pairs, and the pairs must not depend on the
register file, since the full file's try reads the rows the split file's
try made.

#### What holds these rules, and what fits

`tests/mali_snir_arena_*.rs` bound what single steps hold.
`tests/mali_snir_scratch_arena.rs`, `tests/mali_snir_aoa_arena.rs`,
`tests/mali_snir/routegap.rs` and `tests/mali_gm2_terrain_arena.rs` compile
programs in the product's scratch. A change that holds more can push a
program that fits with little to spare out of it.

Among the largest committed programs are dEQP-GLES2's
`uniform_api.random.3`, `.23` and `.79`. `tests/mali_snir_aoa_arena.rs`
requires that all three fit the product's scratch and compares their words
with Mesa's, so the scratch stops none of them. The size of the scratch was
not changed to fit them.

## 8. The cut into steps

All sizes and days are **estimates** (lines of Rust or Python we write,
generated files excluded; days of one person). "Accept" is the test that
proves the step; each step lands as its own pull request, rebased on the
current main and checked with `tools/check.sh --changed origin/main`.

| Step | What, files | Size | Days | Accept | Depends on |
|---|---|--:|--:|---|---|
| **S1** snir core | `snir/mod.rs` (section 2.2: defs, srcs, instrs, blocks, cf tree, vars, linked use lists, cursors, builder), `snir/print.rs` | 1,800 | 5 | unit tests: use-list order after insert/rewrite/rewrite-all/remove equals the order `nir.c:1231-1262`, `:1739-1745` and `nir.h:4873-4880` give on hand cases; the printer reproduces `fbload_fbload.stderr:21-50` from a hand-built NIR | none |
| **S2** generator, ops | `tools/mali/gen_nir_tables.py` (loader, condition evaluator, `NirOp` + info, `NirIntrinsic` subset), `snir/opcodes.rs`, `snir/intrinsics.rs`, check.sh row (regenerate + cmp), `tools/mali/snir_ops.txt` | 450 | 3 | the gate row; a test that the evaluator gives the old table's 18 known strings the old values | none |
| **S3** generator, rules | `gen_nir_tables.py` rules part; `snir/rules_{opt,late,bifrost}.rs` | 350 | 3 | the gate row; the blend subset of the new tables lists the same 207 transforms in the same order as `blend_nir_rules.rs` | S2 |
| **S4** generator, folds | `gen_nir_tables.py` fold part (C subset to Rust); `snir/fold.rs`, `snir/fold_helpers.rs`; `tools/mali/nir_fold_vectors.c`, `tools/mali/testdata/nir_fold_vectors.txt` | 1,250 | 5 | Rust folds equal Mesa's vectors bit for bit; gate row rebuilds the vectors | S2 |
| **S5** nir_search | `snir/search.rs` (from `blend_nir.rs:2102-2655`: automaton with item bitsets, matching with comm orders and Mesa's limits, `fp_math_ctrl`, conditions, replacement with bit sizes), `snir/fp_class.rs` (from `:1566-2048`) | 1,200 | 5 | unit cases from `nir_search.c`; then S8 | S1, S3, S4 |
| **S6a** passes, basic | `snir/opt_copy_prop.rs`, `opt_dce.rs`, `opt_cse.rs` (`nir_instr_set.c` semantics), `opt_constant_folding.rs`, `lower_load_const_to_scalar.rs`, `opt_undef.rs`, `lower_undef_to_zero` | 900 | 4 | unit cases; S8 | S1, S4 |
| **S6b** passes, shape | `lower_alu_width.rs`, `opt_vectorize.rs`, `opt_shrink_vectors.rs`, `opt_move.rs`, `opt_sink.rs`, `lower_flrp.rs`, `lower_vars_to_ssa.rs` (one block, masked stores as `nir_lower_vars_to_ssa.c:710-750`) | 1,600 | 5 | unit cases; S8 for the blend-shared ones | S1 |
| **S7** pipeline | `snir/pipeline/`: section 5 in order, every N row a guard with its refusal text, the IDVS clone | 500 | 3 | a test that runs the pipeline on a hand NIR with each guard's trigger and gets that refusal; S8 | S5, S6a, S6b (a skeleton can start after S1) |
| **S8** blend on snir (shadow) | `blend_nir::build` on `snir::Builder`; blend runs both engines in tests | 600 | 4 | all 4,103 keys (`blend_deqp.words`, `blend_random.sha`; `tests.rs:5199`, `:5213`) give the same words through `snir` | S5, S6a, S6b, S7 |
| **S8b** blend switch | `blend.rs` reads `snir`; delete `blend_nir.rs`'s passes, `blend_nir_rules.rs`, `gen_blend_nir_rules.py` and their check.sh row | -4,000 | 2 | the blend gate rows and tests unchanged | S8 |
| **S9a** IO, vertex | `snir/io_vs.rs`: outputs at the end (`nir_lower_io_vars_to_temporaries` model), `load_ubo` form, `nir_lower_viewport_transform`, `nir_lower_point_size`, `panfrost_nir_lower_sysvals` (viewport), `pan_nir_lower_vs_outputs`, `nir_lower_mem_access_bit_sizes` (stores, UBO loads), `nir_opt_load_store_vectorize` (UBO) | 1,400 | 5 | per pass, NIR before and after on hand cases taken from shim dumps | S1 |
| **S9b** IO, fragment | `snir/io_fs.rs`: `nir_lower_fragcolor`, `panfrost_nir_remove_fragcolor_stores`, `pan_nir_lower_fs_inputs`, `pan_nir_lower_fs_outputs` | 800 | 4 | as S9a | S1 |
| **S10a** translation core | `src/shaderc/online/nir/from_ir/`, `snir/scope.rs` (section 1 classifier, `Unknown` refused), `glsl::passes` entry for the new path | 1,200 | 5 | the classifier's in-class count over the committed pairs is printed; translation of 10 hand shaders printed and read against Mesa's NIR after `glsl_to_nir`; then the early checkpoint of section 7.2 over the in-class pairs | S1, S2, #11266 |
| **S10b** origin table | `ir.rs` (`Origin`), `lower.rs`, `builtin_call.rs` record it | 400 | 4 | the other back ends' gate rows unchanged; front-end unit tests per origin; `Module::prec` unchanged on all pairs | S10a's classifier (to count origins in class) |
| **S10c** built-ins as Mesa | `snir/builtins.rs`: `builtin_functions.cpp` bodies of the ES 2 float built-ins in class | 800 | 5 | NIR-equal on the references that call each built-in | S10a, S10b |
| **S11a** early BIR passes | `opt.rs`: `lower_swizzle`, `copy_prop`, `constant_fold`, `cse` (first), `finish_passes_nir` in `mod.rs` | 900 | 5 | BIR unit cases; the old path's words unchanged (all Mali rows) | none |
| **S11b** selection, vertex | `snir/select.rs` (VS part), `snir/rows.rs`, `UboLayout::from_loads`, the `emit::Alu` move, VS record | 900 | 5 | VS words equal on the in-class pairs that are NIR-equal | S1, S9a, S11a |
| **S11c** selection, fragment | `snir/select.rs` (FS part), FS record | 800 | 5 | FS words equal on the in-class pairs that are NIR-equal | S1, S9b, S11a |
| **S12** references and shadow test | `tools/mali/nir_refs.sh` (+ normaliser), `tools/mali/testdata/*.nir.sha`, `tests/mali_snir_shadow.rs` (not in the tree: removed or never committed), a self-test row in check.sh | 700 | 4 | the script's normalised text for `fbload_fbload` equals a hand-normalised copy (both the `ssa` point and the one at selection); the test runs on all pairs and reports counts | S1 (printer) |
| **S13** product hook and first move | `snir/product.rs` (the program through the path, the records), backend.rs (the link asks for the program, the waiting stage), `cfg` behind the feature `mali-shader-nir` (section 7.4) | 300 | 3 | section 7.3 for the VS class | S11b, S12, #11252 |
| **S14** (after step 1) look-ups | `pan_nir_lower_tex`, `nir_lower_tex` subset, `bi_emit_tex_valhall` (`bifrost_compile.c:3489`) | 1,500 | 6 | in-class pairs with `texture2D` equal | S11b/S11c |

Total for step 1 (S1 to S13): about 17,000 lines written and 85 person-days
(estimate), about 4,000 lines removed by S8b.

**Order and parallel lanes.**

```text
week 1   S1  S2  S11a  S12(script part)  S10b      (S10a needs #11266 landed)
week 2   S3  S4  S6a  S6b  S9a  S9b  S10a  S12
week 3   S5  S7 (needs S5, S6)  S10c (after S10b)
week 4   S8  S11b  S11c
week 5   S8b  S13
```

- Independent from the start: S1, S2, S11a, S12's script.
- After S1 (and S2 for the enum): S6a, S6b, S9a, S9b, S10a, the S12 test,
  in parallel by different people; S3 and S4 after S2, in parallel.
- S5 joins S1, S3 and S4; S7 joins S5 and S6; S8 joins S5 to S7.
- S11b and S11c are parallel, each after its IO step and S11a.
- Generated files have one owner each (S2: opcodes, S3: rules, S4: folds),
  so two pull requests never regenerate the same file.

**Which lane goes first.** The engine (S2 to S8) repeats what the blend
engine already proved, so its risk is size, not design. The translation
(S10a to S10c) is where this design can be wrong. When people are short, the
lane S1, S12 script, S10a and S6b's `lower_vars_to_ssa` goes first, to get
the early checkpoint of section 7.2.

**The order after step 1.** Step 1 moves shaders the old path compiles
already, so it adds no dEQP pass by itself. M2 (int, bool), M3 (precision),
M4 (control flow) and look-ups (S14) are ordered by #11252's count of
refused must-pass cases per class, largest first, not by this note.

**The first measurable numbers.**

0. **S1 + S10a + S6b's `lower_vars_to_ssa` + the S12 script**: stages whose
   NIR at the `ssa` point is Mesa's (the early checkpoint of section 7.2),
   the first number for the translation.
1. **S8**: 4,103 blend keys through the new engine (search, passes, generated
   tables). This is the first proof of the engine, before any translation.
2. **S12 once S7, S9a and S10a are in**: "vertex shaders whose NIR at
   selection is Mesa's", per class, out of about 400 in-class vertex shaders
   (section 1's estimate). This is the first number for the translation.
3. **S11b**: the same set by words; S11c adds fragment shaders.

## 9. Risks and open questions

Each has the cheapest way to answer it.

| # | Risk or question | How to answer it cheaply |
|---|---|---|
| R1 | **Orders that hang on pointers or hash slots** (cse's instruction set, the vectoriser's entry sort, range-analysis caches) make "NIR equal" unreachable for some shaders. | #11255 answers it. Until then, the S12 per-pass dumps (`NIR_DEBUG=print_*`) show at which pass a pair first differs; a pointer-order pass shows as a differ that changes between two Mesa runs of one shader. |
| R2 | **The origin table is refused or late**, and recognising the front end's expansions instead is lossy. | Count, over the in-class pairs, how many values have a non-`Plain` origin by a one-off scan of `ir::Module` after S10a: if few, step 1 can start with a guard on them. |
| R3 | **Translation emits the lowered IO form directly**, while Mesa runs `gl_nir_opts` on the deref form first; CSE or move order could differ. | Compare the S12 NIR for 20 vertex pairs; if they differ at the first `nir_opt_cse`, add the deref form for inputs and uniforms (vars exist in the structure already). |
| R4 | **Rule tables too large for the product image**, or the item bitsets too large for the scratch arena. | The S3 generator prints node counts with and without pruning; S5 records the scratch peak (`store.rs` `SCRATCH_PEAK`) on the largest committed shader (femtovg `filter_image`, 1,153 walk nodes, `nir.rs:59-61`). |
| R5 | **`nir_opt_varyings` is large** (6,283 lines) and step 1 takes its results from the old path's link facts. | Done: the port is in (`snir/opt_varyings.rs`), the pipeline links the translated stages itself, and the classifier's link guards are gone (#25284). |
| R6 | **The early BIR passes (S11a) see forms the walks never made** and find a defect in `fau.rs` or `sched.rs`. | S11a's own BIR tests, then S11b's words; the old path is untouched, so a defect shows only on the new path. |
| R7 | **Shadow test run time** over 1,575 pairs, two paths. | Time it in S12; if too slow for `--quick`, run the in-class subset in the gate row and the full set in the nightly. |
| R8 | **Range analysis subset** (`nir_range_analysis.c`, 2,728 lines) too small for the full rule set's `is_*` conditions. | S5 counts refusals by condition name on the corpus; port the classes the counts name. |
| R9 | **Folds of transcendental ops** differ from Mesa's host libm in the last bit. | `nir_fold_vectors.txt` (S4) on the reachable ops; `mesa_fold.rs`'s levels (`mali-libm-fold.md`) already cover `fsin`, `fcos`, `fexp2`, `flog2`, `fpow`. |
| Q1 | Does Mesa's GLSL front end fold constant expressions before NIR (`ast_to_hir`), and so does our front end fold more than Mesa does there? | One shader with `1.0 / 3.0 + a.x` through a debug Mesa with `NIR_DEBUG=print_vs`: read the NIR after `glsl_to_nir`. |
| Q2 | Is `nir_opt_constant_folding`'s handling of `poison` (`f2i32` of NaN) reachable in class? | Grep the reachable set for ops whose `const_expr` sets `poison`; only `f2i*`/`f2u*` are expected, out of class until M2. |
| Q3 | Must `load_input`/`load_ubo` pass through `load_deref` for exactness? | R3's comparison. |
| Q4 | Does `pan_nir_resize_varying_io` (C5) change 32-bit highp IO? | Read `pan_nir_resize_varying_io.c` (115 lines) against one shim dump. |
| Q5 | Which `st_program.c` variant passes (`st_finalize_nir` callers at `st_program.c:403`, `:854`, `:1220`) run for an ES 2 program on panfrost? | Read `tools/mali/pan_shc.c`, which transcribes them, then one debug-Mesa run. |
| Q6 | Does any BIR pass after selection read the BIR value numbers (Mesa takes them from the NIR index)? | Read `opt.rs` `cse` and `fau.rs` `lower_constants` for index-ordered loops; #11255 covers Mesa's side. |

## 10. Not checked

- No code was built or run for this note. The pass effects in section 5 are
  read from Mesa's sources and from the one dump `fbload_fbload.stderr`;
  they are not measured per pass.
- Section 1's class counts come from regular expressions over the sources,
  not from the classifier; gl_FragCoord, invariance and link facts are not
  in them.
- Whether `nir_lower_io` and `nir_lower_uniforms_to_ubo` insert offset
  instructions whose positions survive to selection (R3, Q3).
- The exact behaviour of `nir_opt_varyings_bulk` on straight-line shaders
  with trivial link facts (only dead-output removal is assumed).
- `st_program.c` variant passes (Q5); `pan_nir_resize_varying_io` (Q4).
- How `nir_opt_constant_folding` uses `poison` (Q2).
- The size of the pruned rule tables and the scratch use of the item bitsets
  (R4).
- The `nir_intrinsics.py` subset's exact list (S2 makes it).
- Whether the first `bi_opt_cse` (`bifrost_compile.c:4473`) changes any BIR
  of the in-class shaders (S11a's tests answer it).
- The size estimates in section 8.
- #11254's results are taken as stated by that study (branch `issue/11254`,
  commit `193e8cae7`, not on main at the tip); #11266 is assumed landed.
