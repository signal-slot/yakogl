// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The run-time index trees of [`super::ilt_trees`] by the shape of the IR
//! (docs/notes/mali-indexed-locals.md sections 3.1-3.3 and 5), and the
//! precision tables every pass of [`super::passes`] carries.

use super::super::mali_codegen::MaliError;
use crate::shaderc::online::codegen;
use crate::shaderc::online::ir::{AluOp, Module, Op, Prec, Src, ValueId};
use crate::shaderc::online::store;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The IR of `src` after [`super::passes`] (`Err` its refusal), and after
/// [`super::ilt_trees`] alone (the front end's where it finds no ladder).
fn rewrite(stage: u32, src: &str) -> (Result<Vec<Op>, MaliError>, Vec<Op>) {
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let l = codegen::lower_source(stage, src.as_bytes(), &[], s).expect("the front end takes it");
        let passes = super::passes(&l.module, false, &|_| false, s).map(|r| match r {
            Some((instrs, _)) => instrs.to_vec(),
            None => l.module.instrs.to_vec(),
        });
        let trees = match super::ilt_trees(&l.module, s).expect("the trees") {
            Some(t) => t.instrs.to_vec(),
            None => l.module.instrs.to_vec(),
        };
        (passes, trees)
    })
    .expect("the scratch arena is free")
}

fn op(ir: &[Op], s: Src) -> Op {
    ir[s.val.0 as usize]
}

/// `s` is `ilt(i, mid)` of the index `i` (any value but a constant) and a
/// constant `mid`, in that order (`nir_ilt_imm`), read splat: `i`.
fn ilt(ir: &[Op], s: Src, mid: i32) -> ValueId {
    assert_eq!(s.swizzle, [0; 4], "a compare is read splat");
    let Op::Alu(AluOp::Ilt, [i, k, _]) = op(ir, s) else { panic!("not an ilt: {:?}", op(ir, s)) };
    assert_eq!(op(ir, k), Op::ConstI32([mid; 4]));
    assert!(!matches!(op(ir, i), Op::ConstI32(_)));
    i.val
}

/// The value at `s` is `_nir_select_from_array_helper(x, i, start, end)`:
/// `bcsel(ilt(i, mid), lower, upper)`, `leaf(k, x)` at each element `k`.
fn search(ir: &[Op], s: Src, i: Option<ValueId>, start: i32, end: i32, leaf: &dyn Fn(i32, Src)) -> ValueId {
    if end - start == 1 {
        leaf(start, s);
        return i.expect("a tree of one element");
    }
    let mid = start + (end - start) / 2;
    let Op::Alu(AluOp::Bcsel, [c, lo, hi]) = op(ir, s) else { panic!("not a select: {:?}", op(ir, s)) };
    let at = ilt(ir, c, mid);
    assert!(i.is_none_or(|i| i == at), "one index");
    search(ir, lo, Some(at), start, mid, leaf);
    search(ir, hi, Some(at), mid, end, leaf)
}

/// Element `k` is a load of local `k` (the run's slot).
fn slot_load(ir: &[Op], k: i32, x: Src) {
    assert!(matches!(op(ir, x), Op::LoadLocal { local, index: None, .. } if local.0 == k as u32), "{:?}", op(ir, x));
}

fn no_ieq(ir: &[Op]) -> bool {
    !ir.iter().any(|o| matches!(o, Op::Alu(AluOp::Ieq, _)))
}

/// The front end's read ladders become Mesa's binary search: a run of three
/// (`arr[i]`: `ilt(i, 1)` over `ilt(i, 2)`), a matrix's two columns (`p[i]`,
/// `ilt(i, 1)`), four (`t[i]`: `ilt(i, 2)` over `ilt(i, 1)` and `ilt(i,
/// 3)`), a vector's four lanes (`v[j]`, the same tree, which
/// [`super::passes`] takes since fs-indexlocal) -- no `ieq` left. A `?:` chain of the source's own compares is no ladder and stays.
#[test]
fn glsl_rewrites_a_read_ladder_into_the_ilt_search() {
    let read = |src: &str, n: i32, leaf: &dyn Fn(&[Op], i32, Src)| {
        let (passes, _) = rewrite(SHC_STAGE_FRAGMENT, src);
        let ir = passes.expect("the passes take it");
        assert!(no_ieq(&ir), "{ir:?}");
        let Some(Op::StoreOutput { src: colour, .. }) = ir.iter().rev().find(|o| matches!(o, Op::StoreOutput { .. }))
        else {
            panic!("no colour")
        };
        let root = match op(&ir, *colour) {
            Op::Alu(AluOp::Bcsel, _) => *colour,
            Op::Alu(_, [x, ..]) => x,
            o => panic!("{o:?}"),
        };
        let i = search(&ir, Src::id(root.val), None, 0, n, &|k, x| leaf(&ir, k, x));
        assert!(matches!(ir[i.0 as usize], Op::LoadUniform { .. }));
    };
    read(
        "precision highp float; uniform int u_i; void main() { float arr[3]; arr[0] = 0.125; arr[1] = 0.25; \
         arr[2] = 0.5; gl_FragColor = vec4(arr[u_i]); }",
        3,
        &slot_load,
    );
    read(
        "precision highp float; uniform int u_i; uniform vec4 u_k; void main() { \
         mat2 p = mat2(u_k.x, u_k.y, u_k.z, u_k.w); gl_FragColor = p[u_i].xyxy; }",
        2,
        &slot_load,
    );
    read(
        "precision highp float; uniform int u_i; uniform vec4 a; void main() { vec4 t[4]; t[0] = a; \
         t[1] = a.yzwx; t[2] = a.zwxy; t[3] = a.wxyz; gl_FragColor = vec4(t[u_i].x); }",
        4,
        &slot_load,
    );

    /* a vector's lane: the tree over the lanes of one value */
    let lanes = "precision highp float; uniform int u_j; uniform vec4 u_k; void main() { vec4 v = u_k * u_k; \
                 gl_FragColor = vec4(v[u_j]); }";
    let (passes, ir) = rewrite(SHC_STAGE_FRAGMENT, lanes);
    assert!(passes.is_ok(), "{passes:?}");
    assert!(no_ieq(&ir), "{ir:?}");
    let root = (0..ir.len())
        .rev()
        .find(|&v| matches!(ir[v], Op::Alu(AluOp::Bcsel, _)))
        .expect("the tree's root, its last select");
    let vec = core::cell::Cell::new(None);
    search(&ir, Src::id(ValueId(root as u32)), None, 0, 4, &|k, x| {
        assert_eq!(x.swizzle[0], k as u8);
        assert!(vec.get().is_none_or(|v| v == x.val));
        vec.set(Some(x.val));
    });

    /* a source's own `?:` chain: each compare its own load of `u_i`, made
     * before its arms; the vertex stage keeps its ladders (its walk takes
     * no `ilt`) */
    let own = "precision highp float; uniform int u_i; uniform vec4 a; void main() { \
               gl_FragColor = u_i == 0 ? a : (u_i == 1 ? a.yzwx : a.zwxy); }";
    let (_, ir) = rewrite(SHC_STAGE_FRAGMENT, own);
    assert_eq!(ir.iter().filter(|o| matches!(o, Op::Alu(AluOp::Ieq, _))).count(), 2);
    let vs = "uniform int u_i; attribute vec4 a_p; void main() { vec4 t[3]; t[0] = a_p; t[1] = a_p.yxzw; \
              t[2] = a_p.zyxw; gl_Position = t[u_i]; }";
    let (_, ir) = rewrite(SHC_STAGE_VERTEX, vs);
    assert!(!no_ieq(&ir));
}

/// The front end's write ladders, `bcsel(ieq(i, k), v, old)` into each
/// slot, take the condition of the tree's path to the slot after
/// nir_opt_algebraic.py:2486-2489 (section 3.2): for three slots
/// `ilt(i, 1)`; `iand(ilt(i, 2), inot(ilt(i, 1)))`; `ior(ilt(i, 1),
/// ilt(i, 2))` with the old value first (other_80_matdyn's words 7-15); for
/// a matrix's two columns `ilt(i, 1)` both, the second the old value
/// first. A component written at a run-time index stays an `ieq` lane mask
/// (section 3.3).
#[test]
fn glsl_rewrites_a_write_ladder_into_the_ilt_tree() {
    /* the select each slot of local run 0.. stores, by slot */
    let stores = |ir: &[Op], n: usize| -> Vec<[Src; 3]> {
        (0..n as u32)
            .map(|l| {
                let s = ir
                    .iter()
                    .filter_map(|o| match *o {
                        Op::StoreLocal { local, index: None, src, .. } if local.0 == l => Some(src),
                        _ => None,
                    })
                    .next_back()
                    .expect("the slot's last store");
                let Op::Alu(AluOp::Bcsel, s) = op(ir, s) else { panic!("{:?}", op(ir, s)) };
                s
            })
            .collect()
    };
    let old = |ir: &[Op], x: Src, l: u32| matches!(op(ir, x), Op::LoadLocal { local, index: None, .. } if local.0 == l);
    let stored = |ir: &[Op], x: Src| matches!(op(ir, x), Op::Alu(AluOp::Fmul, _));

    let src = "precision highp float; uniform int u_i; uniform float u_x; void main() { float arr[3]; \
               arr[0] = 0.125; arr[1] = 0.25; arr[2] = 0.5; arr[u_i + 1] = u_x * u_x; \
               gl_FragColor = vec4(arr[0], arr[1], arr[2], 1.0); }";
    let (passes, _) = rewrite(SHC_STAGE_FRAGMENT, src);
    let ir = passes.expect("the passes take it");
    assert!(no_ieq(&ir), "{ir:?}");
    let [s0, s1, s2] = stores(&ir, 3)[..] else { unreachable!() };
    /* arr0' = bcsel(d1, X, a0) */
    let j = ilt(&ir, s0[0], 1);
    assert!(matches!(ir[j.0 as usize], Op::Alu(AluOp::Iadd, _)), "the index `u_i + 1`");
    assert!(stored(&ir, s0[1]) && old(&ir, s0[2], 0));
    let d1 = s0[0].val;
    /* arr1' = bcsel(iand(d2, inot(d1)), X, a1) */
    let Op::Alu(AluOp::Iand, [d2, nd1, _]) = op(&ir, s1[0]) else { panic!("{:?}", op(&ir, s1[0])) };
    assert_eq!(ilt(&ir, d2, 2), j);
    assert_eq!(op(&ir, nd1), Op::Alu(AluOp::Inot, [Src { val: d1, swizzle: [0; 4] }; 3]));
    assert!(stored(&ir, s1[1]) && old(&ir, s1[2], 1));
    /* arr2' = bcsel(ior(d1, d2), a2, X): the old value first */
    let Op::Alu(AluOp::Ior, [a, b, _]) = op(&ir, s2[0]) else { panic!("{:?}", op(&ir, s2[0])) };
    assert_eq!((a.val, b.val), (d1, d2.val));
    assert!(old(&ir, s2[1], 2) && stored(&ir, s2[2]));

    /* a matrix's columns: ilt(i, 1) for both */
    let src = "precision highp float; uniform int u_i; uniform vec4 u_k; void main() { \
               mat2 p = mat2(u_k.x, u_k.y, u_k.z, u_k.w); p[u_i] = u_k.zw * u_k.xy; \
               gl_FragColor = vec4(p[0], p[1]); }";
    let (passes, _) = rewrite(SHC_STAGE_FRAGMENT, src);
    let ir = passes.expect("the passes take it");
    assert!(no_ieq(&ir), "{ir:?}");
    let [c0, c1] = stores(&ir, 2)[..] else { unreachable!() };
    assert_eq!(ilt(&ir, c0[0], 1), ilt(&ir, c1[0], 1));
    assert!(stored(&ir, c0[1]) && old(&ir, c0[2], 0));
    assert!(old(&ir, c1[1], 1) && stored(&ir, c1[2]));

    /* a component at a run-time index: the ieq lane mask stays */
    let src = "precision highp float; uniform int u_i; uniform vec4 u_k; void main() { vec4 v = u_k; \
               v[u_i] = u_k.x * u_k.y; gl_FragColor = v; }";
    let (passes, _) = rewrite(SHC_STAGE_FRAGMENT, src);
    let ir = passes.expect("the passes take it");
    assert!(ir
        .iter()
        .any(|o| matches!(o, Op::Alu(AluOp::Ieq, [_, k, _]) if op(&ir, *k) == Op::ConstI32([0, 1, 2, 3]))));
    assert!(!ir.iter().any(|o| matches!(o, Op::Alu(AluOp::Ilt, _))));
}

/// One stage before and after [`super::passes`]: the front end's
/// instructions and classes, then the rewritten ones, whether the
/// rewritten module has its tables (`Module::has_prec`) and whether
/// [`super::ilt_trees`] renumbered it. `fp16`: the uniforms stored at 16
/// bits.
type Classes = (Vec<Op>, Vec<Prec>, Vec<Op>, Vec<Prec>, bool, bool);

fn classes(stage: u32, src: &str, fp16: &dyn Fn(&str) -> bool) -> Classes {
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let l = codegen::lower_source(stage, src.as_bytes(), &[], s).expect("the front end takes it");
        let m = &l.module;
        assert!(m.has_prec(), "the front end's module has its tables");
        let of = |m: &Module<'_>| (0..m.instrs.len()).map(|i| m.prec_of(ValueId(i as u32))).collect::<Vec<_>>();
        /* a fragment shader's float default (mod.rs `FsPrecision::highp`) */
        let highp = stage == SHC_STAGE_FRAGMENT && src.starts_with("precision highp float;");
        let (instrs, shape) = super::passes(m, highp, fp16, s).expect("the passes").expect("a rewrite");
        let r = shape.module(instrs, m);
        (m.instrs.to_vec(), of(m), r.instrs.to_vec(), of(&r), r.has_prec(), shape.nodes.is_some())
    })
    .expect("the scratch arena is free")
}

/// The passes carry the precision tables through every rewrite (ir.rs
/// `Module::prec`). A rewrite in place keeps each value's class: it moves
/// operands of one tree, whose values all have the tree's class (the
/// rebalance, the constant reassociation, the negation and compare rules).
/// The rebalance keeps each tree's own: a Medium sum of fp16 uniforms and a
/// High sum of highp attributes in one stage. The index trees renumber the
/// stage: an `ilt` and the bools made of it are High, its constant None,
/// and each select keeps the class of the select it replaces.
#[test]
fn the_passes_carry_the_precision_tables() {
    let none = |_: &str| false;
    let in_place: [(&str, u32, &str); 7] = [
        (
            "rebalance",
            SHC_STAGE_VERTEX,
            "attribute highp vec4 p; attribute highp float a, b, c, d; uniform mediump float ua, ub, uc, ud; \
             varying highp vec4 v; void main() { gl_Position = p; \
             v = vec4(p.x * (a + b + c + d), p.y * (ua + ub + uc + ud), 0.0, 1.0); }",
        ),
        (
            "reassociate",
            SHC_STAGE_VERTEX,
            "attribute vec4 p; uniform float u, w; varying vec4 v; void main() { gl_Position = p; \
             v = vec4(2.0 * (u * (w * 3.0))); }",
        ),
        (
            "negneg",
            SHC_STAGE_FRAGMENT,
            "precision highp float; uniform float u_q, u_a; void main() { gl_FragColor = vec4(-(-u_q), -(-u_a), 0.0, 1.0); }",
        ),
        (
            "neg_products",
            SHC_STAGE_FRAGMENT,
            "precision mediump float; varying vec2 a2; void main() { gl_FragColor = vec4(a2 * -3.0 + 0.25, 0.0, 1.0); }",
        ),
        (
            "neg_compares",
            SHC_STAGE_FRAGMENT,
            "precision highp float; uniform float x; void main() { if (-x < 2.0) discard; gl_FragColor = vec4(1.0); }",
        ),
        (
            "neg_zero_compares",
            SHC_STAGE_FRAGMENT,
            "precision highp float; uniform float x; void main() { if (x < -0.0) discard; gl_FragColor = vec4(1.0); }",
        ),
        (
            "sum_compares",
            SHC_STAGE_FRAGMENT,
            "precision highp float; uniform float x; void main() { if (x * 0.75 + 0.125 < 0.0) discard; \
             gl_FragColor = vec4(1.0); }",
        ),
    ];
    let fp16 = |n: &str| matches!(n, "ua" | "ub" | "uc" | "ud");
    for (kind, stage, src) in in_place {
        let (before, pb, after, pa, has, renumbered) = classes(stage, src, &fp16);
        assert!(has && !renumbered, "{kind}");
        assert_ne!(before, after, "{kind}: the rewrite happened");
        assert_eq!(pb, pa, "{kind}: each value keeps its class");
        assert!(!pa.contains(&Prec::Unknown), "{kind}: {pa:?}");
    }
    /* each tree its own class: the uniforms' sum Medium, the attributes'
     * High, both rebalanced */
    let (_, _, ir, pa, _, _) = classes(SHC_STAGE_VERTEX, in_place[0].2, &fp16);
    let mut sums = 0;
    for (i, o) in ir.iter().enumerate() {
        let Op::Alu(AluOp::Fadd, [x, y, _]) = *o else { continue };
        let leaf = |s: Src| match ir[s.val.0 as usize] {
            Op::Alu(AluOp::Fadd, [p, _, _]) => p.val,
            _ => s.val,
        };
        let want = match ir[leaf(x).0 as usize] {
            Op::LoadUniform { .. } => Prec::Medium,
            Op::LoadInput { .. } => Prec::High,
            ref o => panic!("{o:?}"),
        };
        assert_eq!(pa[i], want, "%{i} {o:?}");
        assert_eq!((pa[x.val.0 as usize], pa[y.val.0 as usize]), (want, want), "%{i}'s operands");
        sums += 1;
    }
    assert_eq!(sums, 6, "{ir:?}");

    /* the index trees: a read of a mediump array, a write of a highp one */
    for src in [
        "precision mediump float; uniform int u_i; void main() { float arr[3]; arr[0] = 0.125; arr[1] = 0.25; \
         arr[2] = 0.5; gl_FragColor = vec4(arr[u_i]); }",
        "precision highp float; uniform int u_i; uniform float u_x; void main() { float arr[3]; \
         arr[0] = 0.125; arr[1] = 0.25; arr[2] = 0.5; arr[u_i + 1] = u_x * u_x; \
         gl_FragColor = vec4(arr[0], arr[1], arr[2], 1.0); }",
    ] {
        let (before, pb, after, pa, has, renumbered) = classes(SHC_STAGE_FRAGMENT, src, &none);
        assert!(has && renumbered);
        let sel = |ir: &[Op], p: &[Prec]| {
            let mut c = ir.iter().zip(p).filter(|(o, _)| matches!(o, Op::Alu(AluOp::Bcsel, _))).map(|(_, &p)| p);
            let first = c.next().expect("a select");
            assert!(c.all(|p| p == first), "one class for the ladder's selects");
            first
        };
        assert_eq!(sel(&before, &pb), sel(&after, &pa));
        for (o, &p) in after.iter().zip(&pa) {
            match o {
                Op::Alu(AluOp::Ilt | AluOp::Iand | AluOp::Inot | AluOp::Ior, _) => assert_eq!(p, Prec::High, "{o:?}"),
                Op::ConstI32(_) => assert_eq!(p, Prec::None, "{o:?}"),
                _ => assert_ne!(p, Prec::Unknown, "{o:?}"),
            }
        }
    }
}

/// The shader NIR's entry (`passes_nir`) makes `reassociate_constant`'s swap
/// (opt_algebraic.cpp:148-166) and leaves the two constants that meet for
/// NIR's constant folding; `passes` folds them in place.
#[test]
fn the_shader_nir_entry_swaps_a_constant_without_folding_it() {
    let src = "attribute vec4 a; void main() { gl_Position = vec4(2.0 * (a.x * 3.0)); }";
    let _k = store::test_keep();
    let (walks, nir) = store::with_scratch(|s| {
        let l = codegen::lower_source(SHC_STAGE_VERTEX, src.as_bytes(), &[], s).expect("the front end takes it");
        let run =
            |r: Result<Option<super::Rewritten<'_>>, MaliError>| r.expect("no refusal").expect("a rewrite").0.to_vec();
        (
            run(super::passes(&l.module, false, &|_| false, s)),
            run(super::passes_nir(&l.module, false, &|_| false, &|_| false, s)),
        )
    })
    .expect("the scratch arena is free");
    let six = Op::ConstF32([6.0f32.to_bits(); 4]);
    assert!(walks.contains(&six), "{walks:?}");
    assert!(!nir.contains(&six), "{nir:?}");
    let consts = |s: &[Src; 3]| s[..2].iter().map(|x| nir[x.val.0 as usize]).collect::<Vec<_>>();
    let k = |v: f32| Op::ConstF32([v.to_bits(); 4]);
    assert!(
        nir.iter().any(
            |op| matches!(op, Op::Alu(AluOp::Fmul, s) if consts(s) == [k(3.0), k(2.0)] || consts(s) == [k(2.0), k(3.0)])
        ),
        "{nir:?}"
    );
}

/// The two operands of the `fadd` at `v`: `None` for any other value and
/// for `leaf` (an argument, a leaf of the sums that read it).
fn fadd(ir: &[Op], v: ValueId, leaf: Option<ValueId>) -> Option<[ValueId; 2]> {
    match ir.get(v.0 as usize)? {
        Op::Alu(AluOp::Fadd, s) if Some(v) != leaf => Some([s[0].val, s[1].val]),
        _ => None,
    }
}

/// The values of `ir` that are an `fadd` of two `fadd`s (a balanced sum of
/// four) and of an `fadd` of an `fadd` beside a leaf (a left chain of
/// four), `leaf` taken for no `fadd`.
fn sums_of_four(ir: &[Op], leaf: Option<ValueId>) -> (usize, usize) {
    let fadd = |v: ValueId| fadd(ir, v, leaf);
    let (mut balanced, mut chain) = (0, 0);
    for i in 0..ir.len() {
        let Some([a, b]) = fadd(ValueId(i as u32)) else { continue };
        match (fadd(a), fadd(b)) {
            (Some([c, _]), Some([d, _])) if fadd(c).is_none() && fadd(d).is_none() => balanced += 1,
            (Some([c, _]), None) if fadd(c).is_some() => chain += 1,
            _ => {}
        }
    }
    (balanced, chain)
}

/// A value of several uses is a function parameter's argument, and each
/// read of the parameter a variable dereference: a leaf of the reader's
/// tree, which `do_rebalance_tree` balances when the parameter's 32-bit
/// storage is the tree's width (a highp sum), and leaves in the source's
/// order when the read is converted (a mediump sum: `f2fmp` of the read
/// is an expression of another operation). Mesa's words for both are
/// `tests/mali_deqp_nir/mali_deqp_rebalance.rs`.
#[test]
fn a_value_of_several_uses_is_a_variable_leaf_of_a_reduction() {
    let sum = "float sum(vec4 p) { return p.x + p.y + p.z + p.w; } \
               void main() { gl_FragColor = vec4(sum(v + v.wzyx)); }";
    let highp = std::format!("precision highp float; varying vec4 v; {sum}");
    /* the argument `v + v.wzyx`: the stage's first sum, before and after */
    let arg = |ir: &[Op]| ir.iter().position(|op| matches!(op, Op::Alu(AluOp::Fadd, _))).map(|i| ValueId(i as u32));
    let (passes, before) = rewrite(SHC_STAGE_FRAGMENT, &highp);
    assert_eq!(sums_of_four(&before, arg(&before)), (0, 1), "the front end's chain: {before:?}");
    let ir = passes.expect("no refusal");
    assert_eq!(sums_of_four(&ir, arg(&ir)), (1, 0), "{ir:?}");

    let mediump = std::format!("precision mediump float; varying vec4 v; {sum}");
    let (passes, before) = rewrite(SHC_STAGE_FRAGMENT, &mediump);
    let ir = passes.expect("no refusal");
    assert_eq!(sums_of_four(&ir, arg(&ir)), (0, 1), "{ir:?}");
    assert_eq!(ir, before, "a converted read ends the reduction");
}

/// A chain that is a call's argument is an rvalue the rebalance visitor
/// handles, whatever reads the parameter: `two(a + b + c + d)` is
/// `(a + b) + (c + d)` squared.
#[test]
fn a_chain_of_several_uses_is_rebalanced_as_a_call_argument() {
    let src = "precision highp float; varying vec4 v; float two(float x) { return x * x; } \
               void main() { gl_FragColor = vec4(two(v.x + v.y + v.z + v.w)); }";
    let (passes, before) = rewrite(SHC_STAGE_FRAGMENT, src);
    assert_eq!(sums_of_four(&before, None), (0, 1), "the front end's chain: {before:?}");
    let ir = passes.expect("no refusal");
    assert_eq!(sums_of_four(&ir, None), (1, 0), "{ir:?}");
    let squared =
        |op: &Op| matches!(op, Op::Alu(AluOp::Fmul, s) if s[0].val == s[1].val && fadd(&ir, s[0].val, None).is_some());
    assert!(ir.iter().any(squared), "{ir:?}");
}

/// `do_tree_grafting` runs before `do_rebalance_tree`
/// (glsl_parser_extras.cpp:2602-2605): a local of `main` assigned once and
/// read once in the same block is its right-hand side at the read. A
/// product grafted into a sum ends the reduction (`is_reduction`: one
/// operation), so the source's order stays; a store between them of a
/// variable the right-hand side reads stops the graft
/// (opt_tree_grafting.cpp:154-169), and a global is never grafted
/// (`is_global`, :393-395): then the read is a variable leaf and the sum of
/// four is balanced. A sum grafted into a sum is part of the reduction,
/// which this pass does not rebuild: refused.
#[test]
fn a_grafted_local_is_its_right_hand_side_in_a_reduction() {
    let highp = |body: &str| std::format!("precision highp float; varying vec4 v; {body}");
    let (passes, before) = rewrite(
        SHC_STAGE_FRAGMENT,
        &highp("void main() { float t = v.x * v.y; gl_FragColor = vec4(t + v.z + v.w + v.x); }"),
    );
    assert_eq!(sums_of_four(&before, None), (0, 1), "the front end's chain: {before:?}");
    assert_eq!(passes.expect("no refusal"), before, "a grafted product ends the reduction");

    let killed =
        highp("void main() { float a = v.x; float t = a * v.y; a = v.z; gl_FragColor = vec4(t + v.z + v.w + a); }");
    let ir = rewrite(SHC_STAGE_FRAGMENT, &killed).0.expect("no refusal");
    assert_eq!(sums_of_four(&ir, None), (1, 0), "a killed graft is a variable leaf: {ir:?}");

    let global = highp("float g; void main() { g = v.x * v.y; gl_FragColor = vec4(g + v.z + v.w + v.x); }");
    let ir = rewrite(SHC_STAGE_FRAGMENT, &global).0.expect("no refusal");
    assert_eq!(sums_of_four(&ir, None), (1, 0), "a global is a variable leaf: {ir:?}");

    let sum = highp("void main() { float t = v.x + v.y; gl_FragColor = vec4(t + v.z + v.w); }");
    assert_eq!(rewrite(SHC_STAGE_FRAGMENT, &sum).0.err(), Some(MaliError::Rebalance));
}
