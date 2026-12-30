// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//
//! Tests of the generated rule tables (rules.rs, rules_opt.rs, rules_late.rs,
//! rules_bifrost.rs, rules_bool_bitwise.rs): they are well formed, and the
//! transforms a blend shader can meet are those of blend_nir_rules.rs, in the
//! same order (a blend shader is compiled on v10, which has no
//! bifrost_nir_opt_boolean_bitwise).

use super::opcodes::{NirOp, SearchConv};
use super::rules::{stage, Node, Pass, SearchOp, MAX_COMM_OPS, MAX_VARIABLES};
use super::rules_bifrost::BIFROST;
use super::rules_bool_bitwise::BOOL_BITWISE;
use super::rules_late::LATE;
use super::rules_opt::OPT;

const PASSES: [(&Pass, &str); 3] = [(&OPT, "OPT"), (&LATE, "LATE"), (&BIFROST, "BIFROST")];
/// Every table, the Bifrost-only one too.
const ALL_PASSES: [(&Pass, &str); 4] =
    [(&OPT, "OPT"), (&LATE, "LATE"), (&BIFROST, "BIFROST"), (&BOOL_BITWISE, "BOOL_BITWISE")];

/// The opcodes of a blend shader's NIR as the automaton names them
/// (gen_blend_nir_rules.py `SHADER_OPS`): a sized conversion by its unsized one.
const BLEND_OPS: [SearchOp; 17] = [
    SearchOp::Op(NirOp::Mov),
    SearchOp::Op(NirOp::Vec2),
    SearchOp::Op(NirOp::Vec3),
    SearchOp::Op(NirOp::Vec4),
    SearchOp::Op(NirOp::Fadd),
    SearchOp::Op(NirOp::Fmul),
    SearchOp::Op(NirOp::Ffma),
    SearchOp::Op(NirOp::Fneg),
    SearchOp::Op(NirOp::Fsat),
    SearchOp::Op(NirOp::Fmin),
    SearchOp::Op(NirOp::Fmax),
    SearchOp::Op(NirOp::Fsub),
    SearchOp::Op(NirOp::Fcanonicalize),
    SearchOp::Conv(SearchConv::F2f),
    SearchOp::Op(NirOp::Iand),
    SearchOp::Conv(SearchConv::U2u),
    SearchOp::Op(NirOp::Pack32_4x8Split),
];

const CONVS: [SearchConv; 9] = [
    SearchConv::I2f,
    SearchConv::U2f,
    SearchConv::F2f,
    SearchConv::F2u,
    SearchConv::F2i,
    SearchConv::U2u,
    SearchConv::I2i,
    SearchConv::B2f,
    SearchConv::B2i,
];

/// The opcode of the automaton item an expression of `op` makes: a sized
/// conversion is its unsized one, the digits stripped (nir_algebraic.py
/// `process_subpattern`; so `u2u1` is `u2u`, though nir_search never maps
/// a `u2u1` instruction to it).
fn automaton_op(op: SearchOp) -> SearchOp {
    let SearchOp::Op(o) = op else { return op };
    let stripped = o.name().trim_end_matches(|c: char| c.is_ascii_digit());
    CONVS.into_iter().find(|c| format!("{c:?}").to_lowercase() == stripped).map_or(op, SearchOp::Conv)
}

/// Every expression of the tree at `v` has an opcode of `ops`.
fn built_of(p: &Pass, v: u16, ops: &[SearchOp]) -> bool {
    match p.nodes[v as usize] {
        Node::Expr { op, n, srcs, .. } => {
            ops.contains(&automaton_op(op)) && srcs[..n as usize].iter().all(|&s| built_of(p, s, ops))
        }
        _ => true,
    }
}

/// The Mesa indices of the transforms of blend_nir_rules.rs's table `name`,
/// read from the `/* <index>: <search> -> <replace> */` line of each rule.
fn blend_indices(name: &str) -> Vec<u16> {
    let text = include_str!("../blend_nir_rules.rs");
    let start = text.find(&format!("pub(super) static {name}: Pass")).unwrap();
    let rest = &text[start..];
    let table = &rest[..rest.find("\n};").unwrap()];
    table
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix("/* "))
        .map(|l| l[..l.find(':').unwrap()].parse().unwrap())
        .collect()
}

/// The blend subset of each new table (the transforms whose search is built
/// of a blend shader's opcodes and that hold on a fragment shader) lists the
/// 179 + 24 + 4 transforms of blend_nir_rules.rs, in the same order.
#[test]
fn the_blend_subset_is_blend_nir_rules() {
    let mut total = 0;
    for (p, name) in PASSES {
        let new: Vec<u16> = p
            .rules
            .iter()
            .filter(|r| r.stages & stage::FRAGMENT != 0 && built_of(p, r.search, &BLEND_OPS))
            .map(|r| r.xform)
            .collect();
        let old = blend_indices(name);
        assert_eq!(new, old, "{name}");
        total += new.len();
    }
    assert_eq!([blend_indices("OPT").len(), blend_indices("LATE").len(), blend_indices("BIFROST").len()], [179, 24, 4]);
    assert_eq!(total, 207);
}

/// Every expression of the search at `v` can match: its opcode is REACHABLE
/// (an unsized conversion when one of its sized opcodes is).
fn live(p: &Pass, v: u16) -> bool {
    match p.nodes[v as usize] {
        Node::Expr { op, n, srcs, .. } => {
            let ok = match op {
                SearchOp::Op(o) => o.is_reachable(),
                SearchOp::Conv(c) => [1, 8, 16, 32, 64].iter().any(|&b| c.sized(b).is_some_and(NirOp::is_reachable)),
            };
            ok && srcs[..n as usize].iter().all(|&s| live(p, s))
        }
        _ => true,
    }
}

/// `live`: the rule's search can match, so its replacement must build
/// only REACHABLE opcodes.
fn check_tree(p: &Pass, v: u16, search: bool, live: bool) {
    match p.nodes[v as usize] {
        Node::Expr { op, bits, n, srcs, add, cond, .. } => {
            assert!((1..=4).contains(&n));
            for &s in &srcs[..n as usize] {
                assert!(s < v, "{}: a source after its expression", p.name);
                check_tree(p, s, search, live);
            }
            if search {
                assert_eq!(add, 0);
            } else {
                assert!(cond.is_none());
            }
            if !search && live {
                match op {
                    SearchOp::Op(o) => assert!(o.is_reachable(), "{}: builds {}", p.name, o.name()),
                    SearchOp::Conv(c) if bits > 0 => assert!(c.sized(bits as u8).unwrap().is_reachable()),
                    SearchOp::Conv(c) => {
                        for b in [1, 8, 16, 32, 64] {
                            assert!(c.sized(b).is_none_or(NirOp::is_reachable));
                        }
                    }
                }
            }
        }
        Node::Var { var, is_const, cond, swizzle, .. } => {
            assert!((var as usize) < MAX_VARIABLES);
            if search {
                assert!(swizzle.is_empty());
            } else {
                assert!(!is_const && cond.is_none());
            }
        }
        Node::Float { .. } | Node::Int { .. } | Node::Bool { .. } => {}
    }
}

/// Items, rules and nodes refer to each other within bounds; each rule is
/// listed under one item, the root of its search; rules are in Mesa's order.
#[test]
fn tables_are_well_formed() {
    for (p, _) in ALL_PASSES {
        assert_eq!(p.item_rules.len(), p.n_items);
        for it in p.items {
            assert!((it.id as usize) < p.n_items && it.id >= 2);
            assert!(it.children[..it.n as usize].iter().all(|&c| c < it.id));
        }
        assert!(p.rules.windows(2).all(|w| w[0].xform < w[1].xform), "{}", p.name);
        let mut listed = vec![0u32; p.rules.len()];
        for (id, rs) in p.item_rules.iter().enumerate() {
            assert!(rs.windows(2).all(|w| w[0] < w[1]));
            for &r in *rs {
                listed[r as usize] += 1;
                let Node::Expr { op, n, .. } = p.nodes[p.rules[r as usize].search as usize] else {
                    panic!("{}: a search that is no expression", p.name);
                };
                let root = p.items.iter().find(|it| it.id as usize == id).unwrap();
                assert_eq!((root.op, root.n), (automaton_op(op), n));
            }
        }
        assert!(listed.iter().all(|&k| k == 1), "{}", p.name);
        for r in p.rules {
            assert!(r.stages != 0 && r.stages & !(stage::VERTEX | stage::FRAGMENT) == 0);
            let l = live(p, r.search);
            check_tree(p, r.search, true, l);
            check_tree(p, r.replace, false, l);
        }
    }
}

/// The index of the items by search key and first child (`Pass::key_start`,
/// `key_groups`, `key_items`) lists, for each opcode and each unsized
/// conversion, one group for each first child of its items, by the child's
/// number, with those items in the order of `items`; and every item once:
/// what search.rs reads instead of looking at every item of an operation.
#[test]
fn the_item_index_is_the_items_by_search_key_and_first_child() {
    let keys = NirOp::COUNT + SearchConv::COUNT;
    for (p, name) in ALL_PASSES {
        let groups = p.key_groups.len() - 1;
        assert_eq!(p.key_start.len(), keys + 1, "{name}");
        assert_eq!((p.key_start[0], p.key_start[keys] as usize), (0, groups), "{name}");
        assert_eq!((p.key_groups[0].1, p.key_groups[groups].1 as usize), (0, p.items.len()), "{name}");
        assert_eq!(p.key_items.len(), p.items.len(), "{name}");
        let mut seen = vec![false; p.items.len()];
        for k in 0..keys {
            let of_key = p.key_start[k] as usize..p.key_start[k + 1] as usize;
            assert!(p.key_groups[of_key.clone()].windows(2).all(|w| w[0].0 < w[1].0), "{name}: key {k}");
            for g in of_key {
                let of_group = &p.key_items[p.key_groups[g].1 as usize..p.key_groups[g + 1].1 as usize];
                assert!(!of_group.is_empty(), "{name}: group {g}");
                assert!(of_group.windows(2).all(|w| w[0] < w[1]), "{name}: group {g}");
                for &n in of_group {
                    let it = &p.items[n as usize];
                    let key = match it.op {
                        SearchOp::Op(o) => o as usize,
                        SearchOp::Conv(c) => NirOp::COUNT + c as usize,
                    };
                    assert_eq!((key, it.children[0]), (k, p.key_groups[g].0), "{name}: item {n}");
                    assert!(!core::mem::replace(&mut seen[n as usize], true), "{name}: item {n} twice");
                }
            }
        }
        assert!(seen.iter().all(|&s| s), "{name}");
    }
}

/// A few transforms read against nir_opt_algebraic.py.
#[test]
fn rules_hold_mesa_s_values() {
    // 40: ('fneg', ('fneg', 'a')) -> ('fcanonicalize', 'a')
    let r = OPT.rules.iter().find(|r| r.xform == 40).unwrap();
    let Node::Expr { op, n: 1, srcs, comm: -1, .. } = OPT.nodes[r.search as usize] else { panic!() };
    assert_eq!(op, SearchOp::Op(NirOp::Fneg));
    assert!(matches!(OPT.nodes[srcs[0] as usize], Node::Expr { op: SearchOp::Op(NirOp::Fneg), .. }));
    assert!(matches!(OPT.nodes[r.replace as usize], Node::Expr { op: SearchOp::Op(NirOp::Fcanonicalize), .. }));
    // 47: ('fadd', 'a', -0.0) -> ('fcanonicalize', 'a'): fadd is commutative,
    // its second source a constant
    let r = OPT.rules.iter().find(|r| r.xform == 47).unwrap();
    let Node::Expr { comm: 0, src1_const: true, srcs, .. } = OPT.nodes[r.search as usize] else { panic!() };
    assert!(
        matches!(OPT.nodes[srcs[1] as usize], Node::Float { value, .. } if value == 0.0 && value.is_sign_negative())
    );
    assert_eq!(r.comm_exprs, 1);
    // Mesa's limit is kept as a number: a search may have more commutative
    // expressions than the engine swaps
    assert!(OPT.rules.iter().any(|r| r.comm_exprs > MAX_COMM_OPS));
}
