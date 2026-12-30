<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali IR-X: the three `Defect(IrIndex)` cases with no step

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #387, item irx-refs. Read-only on the compiler: no compiler line changed.
Measured on the host at main 5e7fc44d0 (HOST-ONLY; nothing ran on a board).
References: `tools/mali/testdata/deqp_irx_*`, pinned by
`tests/mali_deqp_c/mali_deqp_irx.rs`. Schedule row: `mali-lowering-schedule.md` 5.6b,
IR-X (not ready, 3 cases).

| dEQP case | reference | outcome at 758a4bb0 |
|---|---|---|
| `shaders.discard.static_loop_texture` | `deqp_irx_disc_static_loop_texture` | `Defect(IrIndex)`, fragment |
| `shaders.discard.function_static_loop_texture` | `deqp_irx_disc_function_static_loop_texture` | the same |
| `uniform_api.random.99` (vertex) | `deqp_irx_r99` | **byte-equal, no longer refused** |

The discard pairs are the template and the `DISCARD` text of
`es2fShaderDiscardTests.cpp` at VK-GL-CTS 93bca01 (the case's shader is the
template with `if (texture2D(ut_brick, v_coords.xy*0.25+0.5).x < 0.7) discard`),
not a `.qpa` copy; the vertex shader is the fixed one of that file.
Drawn with `tools/mali/deqp_ref.sh ... --instrument shim` (Mesa 26.2.1,
G610 drm-shim). G310 = G610 holds for these like for every reference
(`mali-g310-vs-g610.md`); no separate check was run for these three.

## 1. `uniform_api.random.99`: already fixed

Not an open defect. `tests/mali_deqp_e/mali_deqp_vsuniarr3.rs` `r99` is the same pair and
has been byte-equal since lower-vsuniarr3 (758a4bb0): `vs_chain_step` dropped
the right product's value nodes (`drop_prov`) before deciding the chain was
poisoned by the bool's `== false`, and the pairwise arm then read the dropped
`b2f` (the `IrIndex`). andtree.rs `Model::bool_neg` now models it. The
schedule's IR-X count of 3 therefore is 2. `deqp_irx_r99` is the same pair
kept here as a second pin; nothing to lower.

## 2. The two discard cases: root cause

Both shaders are, in the fragment stage,

```glsl
gl_FragColor = v_color;                       // main (static_loop) or after myfunc()
for (int i = 0; i < 2; i++)
    if (i > 0)
        if (texture2D(ut_brick, v_coords.xy*0.25+0.5).x < 0.7) discard;
```

(`function_` has the loop in `myfunc`, inlined: the walk is the same.) The
loop is unrolled by `walk_loop`; pass 1 is dead (`i > 0` folds), pass 2 holds
the look-up, its computed coordinate and the discard.

The error is raised at **`src/shaderc/online/mali/nir_fs.rs`, `operand`
(the `P::Leaf(..Mk..) | P::Op(..) => val[x]` arm, line 19948 at the tip)**,
called from `select_highp` (`events` loop, the `TEX` arm that reads
`coord = Some((r, true))`, ~line 15508): `val[6]`, the node
`Op(Ffma, [v_coords.xy, 0.25, 0.5])` that is the look-up's coordinate, has no
value yet.

Why: `select_highp` sorts `events` by `(key, pair, rank, index)` and emits
them in order. The events of this shader, measured:

| event | key | meaning |
|---|---|---|
| LOAD 1 (`v_coords`) | 1114122 | |
| TEX 0 | 1114127 | `key_of(t.at)` = `f.keys[t.at]`, the look-up's own IR instruction (15) |
| DISCARD 0 | 1441814 | the discard's condition |
| NODE 6 (`ffma`, the coordinate) | 1441816 | `pr.place[6]` |

The coordinate's node key is `Fs::key` (nir_fs.rs ~2021): `keys[origin[n]] +
pass[n]`, because "an unrolled loop's nodes stand at the loop's last
instruction, pass after pass" (`origin = 22`, the loop's last IR instruction,
key 1441814; `pass = 2`). The look-up's event key uses `f.keys[t.at]` with
neither the loop-last instruction nor the pass, so it is the body
instruction's earlier key. TEX (1114127) sorts before the coordinate NODE
(1441816); the TEX arm calls `operand` for the coordinate before the NODE
event has emitted it: `val[6] = None` -> `Defect(IrIndex)`.

Every other look-up shape compiles because outside an unrolled loop the
coordinate's key (its own instruction's) is before the look-up's. The same
unrolled-loop mismatch exists for any look-up under a static loop whose
coordinate is a computed (not a bare varying) one; the discard shape is the
only one in dEQP-GLES2 that reaches it (the refusal counts say 2 cases).
Other look-up-in-loop shapes (`TexCount`, loops with a bare varying
coordinate) do not build a NODE for the coordinate.

Not the cause (checked): `pr.place` of the node (it is the unrolled
`Fs::key`, correct), the discard (`DISCARD` needs only the texel lane,
`TexLane(0, 0)`, which TEX produces), and the compare constant (14746 = 0.7 as
fp16).

## 3. Fix steps (not done)

1. Key the `TEX` event of an unrolled look-up the way its nodes are keyed:
   `f.key(Val::Lane(t.node, 0))` (loop-last key + pass) instead of
   `f.keys[t.at]` when the look-up's node has `pass > 0`; non-loop look-ups
   keep `f.keys[t.at]`. (nir_fs.rs `select_highp`, the `for (j, t) in
   f.live_look_ups()` loop making the `TEX` events, ~line 15341.) Check
   that `pass[t.node]` is set for the look-up node (it was printed only for
   nodes 0-8, the coordinate's; the look-up node's `origin`/`pass` was not
   printed).
2. Order: the look-up must stand after its coordinate's nodes and before
   the DISCARD that reads its texel. Under step 1 the TEX key equals the
   coordinate NODE's key at equal pass and `rank` puts TEX (1) before NODE
   (4), so the TEX of a computed coordinate needs to rank after NODE at an
   equal key; the DISCARD event (key 1441814, no pass added) also stands
   before them, so it needs the pass in its key too (`d.0`). Which of these
   gives Mesa's order is settled with the references.
3. Compare with Mesa's words: `deqp_irx_disc_*_texture.expect.json`
   `fs.fragment` is 17 words. Expect (from Mesa's order) the coordinate's
   `FMA.v2f16` and `F16_TO_F32` pair before `TEX_SINGLE`, the `FCMP_OR`-based
   discard test after it, then `ATEST`/`BLEND`. After the change both
   references move from `REFUSED` to `LOWERED` (or `DIFFERS`) in
   `tests/mali_deqp_c/mali_deqp_irx.rs`, `#[ignore]` dropped, and the pinned expectation
   in `refusals_pinned` updated in the same commit.
4. Forecast: 2 cases (`discard.static_loop_texture`,
   `discard.function_static_loop_texture`). Host-test:
   `cargo test --no-default-features --features
   host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c -- mali_deqp_irx::`
   plus `--test mali_deqp_b -- mali_deqp_ctrlflow::` (the neighbouring unrolled-loop discard
   references must not move).

nir_fs.rs is held by train 5a while this note is written; the fix belongs to
a train that holds it (IR-X is 5g in the schedule).

## 4. Caveat

Steps 1-2 are read from a debug print of the keys, not from a tried fix;
which of the two orderings gives Mesa's words is for the implementer to
settle with the references. The root cause (the key mismatch, the site) is
measured.
