<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: a fragment pair graph wider than 255 nodes (design)

The design of plan #508's pair-graph-u16, written first, as item
pair-graph-design asked. The pair graph is the mediump fragment colour's
graph of two-lane operations and operands (`nir_fs/pairs.rs`, `Pairs`, `P`,
`Leaf`). A node is named by a `u8`, so the graph holds 255 nodes and
`Pairs::push` refuses the 256th with `MaliError::FragmentTooLarge`. glmark2
ideas fs 1aca (`gm2_ideas_3`) and its reduction without the struct
(`gm2_ideaslane_5`) stop there today (`tests/mali_gm2_ideas_lane.rs`,
`docs/notes/mali-fragcolor-lane.md` 5.5 and 5.6). This note says where the
index and the limit live, every structure that holds an index, what a wider
index costs, why the index should be a type of its own, and the order of
the change. No code changes with it.

## 1. Where the limit lives

| What | Where |
|---|---|
| The limit, and why it is 255 | `src/shaderc/online/mali/nir_fs/types.rs:8-11`, `MAX_PAIR_NODES` |
| Its alias in the graph | `nir_fs/pairs.rs:329-330`, `MAX_PAIRS` |
| The refusal | `nir_fs/pairs.rs:333-343`, `Pairs::push`: `n >= MAX_PAIRS` returns `FragmentTooLarge`; the index is `(self.n - 1) as u8` |
| The error | `src/shaderc/online/mali_codegen.rs:257-259` (`MaliError::FragmentTooLarge`) and its text at `mali_codegen.rs:542-543`, "a fragment colour of more than 255 vectorised operations and operands" |
| The table report | `mali/mod.rs:323-324`, `:351`, `:365` (`Table::FragPairNodes`, capacity `MAX_PAIR_NODES`), fed by `mod.rs:1663` from `Fs::npairs` (`nir_fs/state.rs:280-281`, set at `selection.rs:91` and `:669`) |

`FragmentTooLarge` is also the refusal of two other, separate graphs:
`mali/vec16.rs:245-247`, `:592-593` and `:979-980` (`MAX_OPS` 96 and
`MAX_CIS` 192, `vec16.rs:60-62`). They keep their own `u8`/`u16` indices
and are not part of this change. The error's text names 255, which is
already not their number.

Other `255`s in `nir_fs` are not this limit: `selection.rs:1008` clamps a
matrix slot's offset, `fs_alu32.rs:168` is a constant 4/255, and
`src/gl/program.rs:52` is about active uniforms.

Two more `u8`-indexed graphs live in `nir_fs` and are not the pair graph:
`mat_sum.rs:11-16` (`Term`, `MAT_TERMS` 64) and `types.rs:74-80`
(`ChainTree`, `MAX_CHAIN_NODES` 64). They stay as they are.

## 2. Every structure that holds a pair-node index

The index is the `u8` that `Pairs::push` returns. A structure "holds" it
when it stores it. The per-node tables, indexed by it, are in section 2.2.

### 2.1 Stored indices

| Structure | Where | What it holds |
|---|---|---|
| `P::Op(Alu, [u8; 3])` | `nir_fs/pairs.rs:254` | an operation's sources. An unused third source is the literal `0` (`[x, y, 0]`): node 0 is a real node, and `op.arity()` says which sources count |
| `Leaf::Zext(u8)` | `pairs.rs:75` | the lane packed with 0.0 |
| `Leaf::Lane { x, .. }` | `pairs.rs:80` | the lane packed with a constant half |
| `Leaf::Pack { x, y }` | `pairs.rs:102-103` | two lanes as one word |
| `Leaf::Part { x, h }` | `pairs.rs:144` | the two-lane node whose half `h` is read |
| `Pairs::cache: [(Val, Val, u8); 16]` | `pairs.rs:268` | the memo of `lane_tree`'s pairs (`nir_opt_cse` of a pair) |
| `Pairs::ret: [(Val, u8); ..]` | `pairs.rs:315` | the early-return chains' lanes and their nodes |
| `Pairs::chain: [(Val, u8); 8]` | `pairs.rs:325` | the return chains' lanes and their nodes |
| `CubeLane::Node(u8, Swz)` | `nir_fs/lanes.rs:165` | a cube direction's z lane |
| `RawLane::Node(u8, Swz)` | `lanes.rs:182` | a raw cube lane taken from a node |
| `CubeDir::Pair(u8, CubeLane)` | `lanes.rs:248` | a cube direction's x and y pair |
| `ProjLane::Node(u8, Swz)` | `nir_fs/proj.rs:19` | a projection's lane taken from a node |
| `roots: [u8; 2]` | `nir_fs/selection.rs:42`; passed to `conversions.rs:186` (`conversion_order`) and `admitted.rs:200` (`drawn_forms`) | the colour's two words |
| `discards: [(u32, Cmpf, [(u8, Swz); 2]); ..]` | `selection.rs:597` | a discard's compared nodes (`cmp_leaf`, `lane_tree.rs:40`) |
| `events: [(u32, u8, u8, u8); ..]` | `selection.rs:882-883`; nodes enter at `:1125` (`NODE, i as u8`) and are read back at `:1146-1147` (sort key) and through `e.3` | the selection's order. The fourth field is shared by every kind (load, look-up, discard, conversion), so its type is the widest of them |

Local arrays and closures that hold a few indices while a node is built
are many: for example `lane_tree.rs:324`, `early_return.rs:198-244`,
`ret_chain.rs:145-180`, and the closures in `vectorise.rs` (`:336`, `:753`,
`:821`). The functions that take or return an index are the walk of the
graph (`Result<u8, MaliError>` in `lane_tree.rs`, `lanes.rs`,
`vectorise.rs`, `early_return.rs`, `ret_chain.rs`, `exp2_pair.rs`,
`builtin_pair.rs`, `pair_forms.rs`, `mod_floor.rs`; `operands.rs` `op`,
`operand`, `pack_lane`, `lane_srcs`, `wide_pair`; `early_return.rs:265`
`wide_row`; `lanes.rs:671` `mark`). The compiler lists every one of them
(section 4).

**Memo maps.** There are two kinds. One is `Pairs::cache` above. The
other is ten linear scans of the graph that find an existing node and
return `i as u8`: `early_return.rs:105`, `:116`; `lanes.rs:55`, `:105`;
`lane_tree.rs:260`; `ret_chain.rs:111`; `pair_forms.rs:434`;
`vectorise.rs:828`; `selection.rs:81`; `mod_floor.rs:69`. Some readers
compare a node with `i as u8` the same way (`admitted.rs:205-351`,
`conversions.rs:204`, `halfswap.rs:44`, `selection.rs:266`).

**Bitsets and packed keys.** No bitset is over pair nodes. The `u128`s
next to the graph are other things: `prods` holds productions (form by
place, `pairs.rs:382`), and `rows` holds emit rows. The sets of nodes are
`bool` arrays (section 2.2). The only packed key that holds a node is
`events`' fourth field.

### 2.2 Tables indexed by the node (sized by the cap)

| Table | Where | Bytes per node |
|---|---|---|
| `Pairs::nodes: [P; MAX_PAIRS]` | `pairs.rs:259` | 16 |
| `Pairs::place: [(u32, u8); MAX_PAIRS]` | `pairs.rs:260` | 8 |
| `Pairs::scalar`, `packed_apart`, `half_const`, `half_lane`, `transc_pair`, `wide32`, `fp32` (`bool`) | `pairs.rs:264`, `:289`, `:299`, `:302`, `:308`, `:312`, `:322` | 7 |
| `Pairs::org: [u16; MAX_PAIRS]` (an IR instruction plus one, not a node) | `pairs.rs:294` | 2 |
| `tree` | `selection.rs:808` | 1 |
| `live` | `selection.rs:845` | 1 |
| `events` (one slot per node, among others) | `selection.rs:882-883` | 8 |
| `val: [Option<Src>; MAX_PAIRS]` | `selection.rs:1163`; taken as `&[_; MAX_PAIRS]` by `operands.rs:98`, `:129`, `:213`, `:233`, `:258` and `early_return.rs:267` | 12 |
| `bias_tree`, `proj_tree` | `selection.rs:1209`, `:1216` | 2 |
| `live` | `lanes.rs:389`, taken by `lanes.rs:671` | 1 |

`Pairs::mate` and `Pairs::apart` (`pairs.rs:283`, `:286`) are indexed by
the walk's node (`MAX_NODES`, 2048), not by the pair node. Their `u16`s
are walk nodes. They do not move with this change.

All of these are on the stack. `Pairs` is a local of `select`
(`selection.rs:15-39`), and so are the other tables: `select` is one
function from `selection.rs:13` to `:1939`.

## 3. What a wider index costs

Measured on the host (x86_64) with `size_of`, in a throwaway build that was
not committed. `P` and `Leaf` are 16 bytes each. `Pairs` is 23592 bytes:
14336 of that is `mate` and `apart` (`MAX_NODES`), and 33 bytes per pair
node are the tables of section 2.2. With `select`'s own tables, one pair
node of the cap costs about 57 bytes of stack. Today's 255 nodes are about
14 KiB of `select`'s frame.

**The index's own width costs almost nothing.** `P::Op` becomes `Alu` plus
6 bytes, which fits in the 16 that `Leaf`'s largest variant (`Wide32`)
already takes. Check `size_of::<P>() == 16` in the change. `Leaf::Lane`,
`Pack` and `Part` stay inside 16 bytes. `events` keeps 8 bytes per entry
as `(u32, u8, u8, u16)`. The memo arrays (`cache`, `ret`, `chain`) grow by
at most a byte an entry. In total that is tens of bytes.

**The cap costs the stack, unless the tables move off it.** The tables
grow by about 57 bytes per node of the cap. Every node of 1024 would add
about 43 KiB to `select`'s frame; 512 nodes would add about 14 KiB. The
compiling thread has 256 KiB (`zephyr/Kconfig`, YAKOGL_SHADERC_ONLINE,
"STACK"). `tests/mali_locals.rs` bounds the deepest compile at 240 KiB
(`:198`), and the compiles are already a few KiB under that bound
(`docs/notes/mali-fs-arith.md` 5.8, the node-table change that moved the
walk's bitsets into the scratch arena for this reason). The tables in
section 2.2 therefore have to move into the scratch arena before the cap
rises, as the walk's node tables did (`nir_fs/walk.rs:352-356`,
`scratch.alloc_filled`). There they cost the cap times about 57 bytes of
the lent scratch region. For 1024 nodes that is about 57 KiB of the
4 MiB default (`zephyr/Kconfig`, YAKOGL_SHADERC_SCRATCH_BYTES), allocated
only for the compiles that reach `select`.

**Speed.** No loop runs to the cap. Every walk over the graph runs to
`pr.n`, the nodes made (`..pr.n`, `nodes[..pr.n]`). The memo scans
(section 2.1) and `admitted.rs` `drawn_forms` (each node against every
node) grow with the nodes a shader makes, not with the cap. Widening
changes no shader's node count. Only the initialisation (filling the
tables, about 57 bytes per node of the cap, once per colour compile)
grows with the cap.

**Against the gate's corpus.** One compile of every
`tools/mali/testdata/*.expect.json` reference (the shapes
`tests/mali_*.rs` compare), with the node count logged at `selection.rs:669`
in the throwaway build, shows the following. The two references refused at
the cap are `gm2_ideas_3` and `gm2_ideaslane_5`. The reference that
compiles with the most nodes takes 202 of them (`gm2_cf_constloop_struct_fs`,
`tests/mali_int_value_ideas.rs`). Next come `gm2_ideasmates_2` (195) and
`gm2_ideasmates_1` (192) (`tests/mali_gm2_ideas_mates.rs`),
`gm2_ideaslane_7` (182) and `deqp_fcf2c_arr_mat4_initial_fs` (150,
`tests/mali_deqp_b/mali_deqp_fcf2c.rs`). Most compiles take a handful. The crate's own
tests (`cargo test -p yakogl-shaderc-mali --lib`) refuse one shape at the
cap: `mali/tests.rs:4818-4825`, 48 fused steps built to exceed it. So
across the corpus tests the cost of the change is the initialisation
alone. The number of nodes 1aca needs was not measured: it can be counted
only once the index is wide (section 5, step 3).

## 4. A typed index

Yes. Make it `PairId(u16)` in `pairs.rs`, with a const for the unused
source (`PairId::NONE`, value 0, so that `P`'s equality, which the memo
scans compare whole, and every reference's bytes stay as they are). Add
`fn ix(self) -> usize`. Wrap the per-node tables in a small `PairTab<'s,
T>` over a scratch slice that implements `Index<PairId>`. A bare `[T]`
cannot take a foreign trait's impl for a local index type under the orphan
rule, which is why the wrapper is needed.

Why not a bare `u16`:

- Five integer kinds already meet in these functions. They are a load
  index (`k: u8` in `Leaf::Half`, `Splat`, `Mk`, ...), a look-up index
  (`Leaf::Tex(j, h)`), the colour word (`pair: u8`, the second field of
  `place`), the walk node (`u16`, in `Pairs::mate`) and the IR instruction
  (`u16`, `Pairs::org`). A bare `u16` would make the pair node the same
  type as the last two.
- A bare `u16` lets a truncation compile. `selection.rs:1125` writes the
  node into `events` as `i as u8`, and that cast still compiles when the
  index is `u16`: node 256 would sort as node 0. The same holds for any
  `as u8` of a `usize` loop index that ends up in a node slot. With a
  newtype, every such site is a type error.

What it costs: a throwaway build that changed only the declarations of
section 2.1 in `pairs.rs` (`P::Op`, the four `Leaf` fields, `cache`, `ret`,
`chain`, `push`) gave 558 first-pass type errors with `PairId`, against
421 with a bare `u16`, in 14 files of `nir_fs`. In order of count they
are `vectorise.rs`, `selection.rs`, `operands.rs`, `lanes.rs`,
`lane_tree.rs`, `admitted.rs`, `early_return.rs`, `builtin_pair.rs`,
`ret_chain.rs`, `exp2_pair.rs`, `mod_floor.rs`, `halfswap_rest.rs`,
`pair_forms.rs` and `pairs.rs`. The difference is the `x as usize` index
casts, which become `x.ix()` or `PairTab` indexing. The errors are the
change's work list: `cargo check -p yakogl-shaderc-mali --features
host-test,gpu-mali,shaderc-online,no-shader-table` names each site.

## 5. The order of the change

Three changes, each its own pull request. Each keeps every reference
byte-equal until the last one moves the cap.

1. **The tables into the scratch arena, cap still 255.** `select` takes the
   arena as `select_highp` does (call site `mali/mod.rs:1660`; the walk's
   tables at `walk.rs:352-356` are the model). `Pairs`' per-node tables
   and `select`'s `tree`, `live`, `val`, `bias_tree`, `proj_tree` and
   `events`, plus `lanes.rs:389`'s `live`, become slices of the cap's
   length. The `&[_; MAX_PAIRS]` parameters (`operands.rs`,
   `early_return.rs:267`, `lanes.rs:671`) become slices. Nothing compiles
   differently. `tests/mali_locals.rs`'s deepest stack should fall, and
   the commit message gives the before and after. The arena running out
   is the existing `MaliError::OutOfScratch`.
2. **`PairId(u16)`, cap still 255.** This is section 4, a type change
   only: the sites of section 2.1, the memo scans' `i as u8`, and
   `events`' fourth field as `u16`. No behaviour moves.
3. **The cap (pair-graph-u16 proper).** First, locally, raise
   `MAX_PAIR_NODES` and count what `gm2_ideas_3` and `gm2_ideaslane_5`
   make. Then set the cap from that count with room for the 1aca rules
   still to come (ideas-1aca-specular), as the walk's table was sized in
   `mali-fs-arith.md` 5.8. The index allows up to 65535; the scratch cost
   is about 57 bytes a node. In the same commit:
   - change the error text (`mali_codegen.rs:543`) to the new number, or
     to a text without a number. vec16's refusals share it (section 1).
   - move the pin of `tests/mali_gm2_ideas_lane.rs:36-37` and `:68-74`
     (`ideas_1aca_stops_at_the_pair_graphs_node_limit`) to the refusal
     1aca meets next. `mali-fragcolor-lane.md` 5.6 expects `LaneCycle`, or
     whatever ideas-1aca-specular leaves when it lands first.
   - make `mali/tests.rs:4818-4825`'s chain long enough from the cap
     (steps derived from `MAX_PAIR_NODES`), not from a new pinned number.
   - `tests/fixtures/mali_glmark2_verdicts.txt` lists only `ok` lines.
     It moves only if a glmark2 shader becomes `ok`, and then it is
     regenerated in that commit (`MALI_GLMARK2_WRITE=1`, the test's
     header).

**Tests that must stay byte-equal through all three.** Every `tests/mali_*.rs`
that compares a reference (`mali_ref::assert_matches` and the
`assert_contract` tests). The ones closest to the cap matter most:
`tests/mali_int_value_ideas.rs`, `tests/mali_gm2_ideas_mates.rs`,
`tests/mali_gm2_ideas_lane.rs` (gm2_ideaslane_3, _6, _7),
`tests/mali_deqp_b/mali_deqp_fcf2c.rs`, `tests/mali_deqp_a/mali_deqp_colbig.rs` and
`tests/mali_deqp_d/mali_deqp_newtext.rs` (the `ftl_*` shapes drawn for this limit).
Also the crate's own tests, `cargo test -p yakogl-shaderc-mali --lib`
(the `mali/tests.rs` limits table moves only in step 3), the stack
survey `tests/mali_locals.rs` in both of its gate rows, and
`tests/mali_glmark2_corpus.rs`, whose verdicts only move forward. Run
each with the feature set named in its header (`//! gate:`).
