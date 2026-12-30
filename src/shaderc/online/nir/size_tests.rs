// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//
//! The sizes of the shader NIR's table entries, and the packed forms that
//! give them (mod.rs [`SrcCell`], [`ConstIx`]).
//!
//! The shader's tables live in the compiler's scratch arena, and a
//! translated shader of dEQP-GLES2 `uniform_api.random.23` has tens of
//! thousands of instructions and sources (docs/notes/mali-shader-nir.md,
//! "The scratch arena"). An entry that grows is paid for in every one of
//! them, so a field added to one of these types fails here first.

use super::{
    AluSrc, BlockId, CfId, Def, DefId, Instr, InstrId, Kind, NirIndex, NirIntrinsic, NirOp, Parent, Shader, SrcCell,
    SrcId, Stage, TexSrcType, IDENTITY, MAX_CONST_INDEX,
};
use crate::shaderc::online::arena::Arena;
use core::mem::size_of;

/// An instruction was 80 bytes with Mesa's nine `const_index` slots in
/// every one, a source 48 with a byte per swizzle channel beside a
/// predecessor and a texture type.
#[test]
fn the_table_entries_are_no_larger() {
    assert!(size_of::<SrcCell>() <= 28, "a source: {} bytes", size_of::<SrcCell>());
    assert!(size_of::<Kind>() <= 28, "an instruction's kind: {} bytes", size_of::<Kind>());
    assert!(size_of::<Instr>() <= 56, "an instruction: {} bytes", size_of::<Instr>());
    assert!(size_of::<Def>() <= 20, "a def: {} bytes", size_of::<Def>());
    /* an index is 4 bytes, and so is one `const_index` slot of the pool */
    assert_eq!(size_of::<SrcId>(), 4);
    assert!(size_of::<Kind>() < MAX_CONST_INDEX * size_of::<i32>());
}

/// A packed source gives back what was put in: the parent (an
/// instruction, an `if`, Mesa's NULL), the mark of its use list, and
/// each of the three fields with the other two at their defaults.
#[test]
fn a_packed_source_reads_as_it_was_written() {
    let none = InstrId::NONE;
    for parent in [Parent::Instr(InstrId(0)), Parent::Instr(InstrId(SrcCell::PARENTS - 2)), Parent::If(CfId(7))] {
        let mut c = SrcCell::new(DefId(3), parent).unwrap();
        assert_eq!(c.parent(), parent);
        assert_eq!((c.linked(), c.is_if()), (false, matches!(parent, Parent::If(_))));
        c.set_linked(true);
        assert_eq!((c.parent(), c.linked()), (parent, true));
        assert_eq!((c.swizzle(), c.pred(), c.tex_src_type()), (IDENTITY, BlockId::NONE, TexSrcType::None));
    }
    assert_eq!(SrcCell::new(DefId(0), Parent::Instr(none)).unwrap().parent(), Parent::Instr(none));
    /* an index the 28 bits do not hold is refused, not cut */
    assert!(SrcCell::new(DefId(0), Parent::Instr(InstrId(SrcCell::PARENTS - 1))).is_none());
    assert!(SrcCell::new(DefId(0), Parent::If(CfId(SrcCell::PARENTS))).is_none());

    let mut c = SrcCell::new(DefId(3), Parent::Instr(InstrId(5))).unwrap();
    c.set_linked(true);
    let swz = [15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0];
    assert!(c.set_swizzle(swz));
    assert_eq!((c.swizzle(), c.pred(), c.tex_src_type()), (swz, BlockId::NONE, TexSrcType::None));
    assert_eq!((c.parent(), c.linked(), c.def), (Parent::Instr(InstrId(5)), true, DefId(3)));
    /* the defaults of the other two change nothing */
    assert!(c.set_pred(BlockId::NONE) && c.set_tex_src_type(TexSrcType::None));
    assert_eq!(c.swizzle(), swz);
    /* a channel NIR has no component for, and a swizzle beside a
     * predecessor or a type: refused, and the source is as it was */
    let mut wide = IDENTITY;
    wide[2] = 16;
    assert!(!c.set_swizzle(wide) && !c.set_pred(BlockId(1)) && !c.set_tex_src_type(TexSrcType::Coord));
    assert_eq!((c.swizzle(), c.pred(), c.tex_src_type()), (swz, BlockId::NONE, TexSrcType::None));

    assert!(c.set_swizzle(IDENTITY) && c.set_pred(BlockId(9)));
    assert_eq!((c.swizzle(), c.pred(), c.tex_src_type()), (IDENTITY, BlockId(9), TexSrcType::None));
    assert!(!c.set_swizzle(swz) && c.set_swizzle(IDENTITY));
    assert_eq!(c.pred(), BlockId(9));
    assert!(c.set_pred(BlockId(0)));
    assert_eq!(c.pred(), BlockId(0));
    assert!(c.set_pred(BlockId::NONE) && c.set_swizzle(swz));
    assert_eq!((c.swizzle(), c.pred()), (swz, BlockId::NONE));

    let mut t = SrcCell::new(DefId(3), Parent::Instr(InstrId(5))).unwrap();
    for ty in super::TEX_SRC_TYPES {
        assert!(t.set_tex_src_type(ty));
        assert_eq!((t.tex_src_type(), t.pred(), t.swizzle()), (ty, BlockId::NONE, IDENTITY));
    }
    assert!(t.set_pred(BlockId(4)));
    assert_eq!((t.tex_src_type(), t.pred()), (TexSrcType::Backend2, BlockId(4)));
}

/// The shader's own accessors over the packed sources: an ALU's swizzle
/// as it was made (all 16 channels) and as [`Shader::set_src_swizzle`] leaves it, with the
/// use list untouched.
#[test]
fn a_shader_s_sources_keep_their_swizzles() {
    let mut buf = [0u64; 1 << 12];
    // SAFETY: the buffer's own bytes, borrowed for the arena's life.
    let bytes = unsafe { core::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, size_of::<u64>() << 12) };
    let arena = Arena::new(bytes);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let start = sh.start_block();
    let c = sh.load_const_create(32, &[1, 2, 3, 4]).unwrap();
    sh.instr_insert(super::Cursor::AfterBlock(start), c).unwrap();
    let d = sh.instr(c).def;
    let add = sh.alu_create(NirOp::Fadd, &[AluSrc::swz(d, &[3, 2, 1, 0]), d.into()], 4, 32).unwrap();
    sh.instr_insert(super::Cursor::AfterBlock(start), add).unwrap();
    let (s0, s1) = (sh.instr_src(add, 0), sh.instr_src(add, 1));
    /* the channels past the vec4's become its last (`alu_create`) */
    assert_eq!(sh.src(s0).swizzle, [3, 2, 1, 0, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3]);
    assert_eq!(sh.src(s1).swizzle, [0, 1, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3]);
    assert_eq!(sh.instr_num_srcs(add), 2);
    let uses = |sh: &Shader| [sh.first_use(d), sh.next_use(s0), sh.next_use(s1)];
    assert_eq!(uses(&sh), [s0, s1, SrcId::NONE]);
    let mut swz = IDENTITY;
    swz[..4].copy_from_slice(&[1, 1, 0, 2]);
    sh.set_src_swizzle(s1, swz).unwrap();
    assert_eq!((sh.src(s1).swizzle, sh.src_def(s1), sh.src_parent(s1)), (swz, d, Parent::Instr(add)));
    assert_eq!(uses(&sh), [s0, s1, SrcId::NONE]);
    swz[0] = 16;
    assert!(sh.set_src_swizzle(s1, swz).is_err());
}

/// An intrinsic has the `const_index` slots its opcode names and no
/// more, a clone has its own, and a sweep keeps the slots of the
/// instructions it keeps.
#[test]
fn an_intrinsic_s_const_indices_are_its_own() {
    let mut buf = [0u64; 1 << 12];
    // SAFETY: the buffer's own bytes, borrowed for the arena's life.
    let bytes = unsafe { core::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, size_of::<u64>() << 12) };
    let arena = Arena::new(bytes);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let start = sh.start_block();
    let c = sh.load_const_create(32, &[0]).unwrap();
    sh.instr_insert(super::Cursor::AfterBlock(start), c).unwrap();
    let d = sh.instr(c).def;
    let op = NirIntrinsic::LoadUbo;
    let slots = op.info().num_index_slots as usize;
    let mut loads = [InstrId::NONE; 3];
    for (k, l) in loads.iter_mut().enumerate() {
        *l = sh.intrinsic_create(op, 1, &[d, d], Some((1, 32))).unwrap();
        assert_eq!(sh.const_indices(*l).len(), slots);
        assert!(sh.const_indices(*l).iter().all(|&v| v == 0));
        assert!(sh.set_index(*l, NirIndex::AlignMul, 16 << k));
        sh.instr_insert(super::Cursor::AfterBlock(start), *l).unwrap();
    }
    assert!(sh.const_indices(c).is_empty());
    let twin = sh.instr_clone(loads[1], None).unwrap();
    assert_eq!(sh.const_indices(twin), sh.const_indices(loads[1]));
    assert!(sh.set_index(twin, NirIndex::AlignMul, 4));
    assert_eq!(
        [loads[0], loads[1], loads[2], twin].map(|l| sh.index(l, NirIndex::AlignMul)),
        [Some(16), Some(32), Some(64), Some(4)]
    );
    /* the first two loads and the clone go; the third is numbered again */
    sh.instr_remove(loads[0]);
    sh.instr_remove(loads[1]);
    assert!(sh.sweep_dead());
    let kept: [InstrId; 2] = {
        let mut it = sh.block_instrs(start);
        [it.next().unwrap(), it.next().unwrap()]
    };
    assert_eq!(sh.num_instrs(), 2);
    assert_eq!(sh.index(kept[1], NirIndex::AlignMul), Some(64));
    assert_eq!(sh.const_indices(kept[1]).len(), slots);
    assert_eq!(sh.ixs.len(), slots);
}

/// An intrinsic's slots and a load_const's values are read as slices, so
/// each run lies in one chunk of its pool (`ChunkVec::push_run`; a read of
/// a run across two chunks panics): as they are made, and after a sweep
/// moved the slots down, in the pool's order and, where an intrinsic took
/// a discarded instruction's entry, in another.
#[test]
fn slots_and_values_lie_in_one_chunk_of_their_pool() {
    extern crate std;
    let mut buf = std::vec![0u64; 1 << 17];
    // SAFETY: the buffer's own bytes, borrowed for the arena's life.
    let bytes = unsafe { core::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, size_of::<u64>() << 17) };
    let arena = Arena::new(bytes);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let start = sh.start_block();
    let at = super::Cursor::AfterBlock(start);
    let c = sh.load_const_create(32, &[0]).unwrap();
    sh.instr_insert(at, c).unwrap();
    let d = sh.instr(c).def;
    /* runs of 5 and 6 slots and of 3 values: no chunk's length is a
     * multiple of all, so some runs start a chunk and leave slots unused */
    let make = |sh: &mut Shader, k: u64| {
        let l = match k % 2 {
            0 => sh.intrinsic_create(NirIntrinsic::LoadUbo, 1, &[d, d], Some((1, 32))),
            _ => sh.intrinsic_create(NirIntrinsic::LoadInput, 1, &[d], Some((1, 32))),
        }
        .unwrap();
        assert!(sh.set_index(l, NirIndex::Range, k as i32));
        sh.instr_insert(at, l).unwrap();
        let v = sh.load_const_create(32, &[k, k + 1, k + 2]).unwrap();
        sh.instr_insert(at, v).unwrap();
        l
    };
    let made: std::vec::Vec<InstrId> = (0..1500).map(|k| make(&mut sh, k)).collect();
    let (slots, values) = (sh.ixs.len(), sh.consts.len());
    let runs: usize = made.iter().map(|&l| sh.const_indices(l).len()).sum();
    assert!(slots > runs && values > 1 + 3 * made.len(), "no run started a chunk: the test checks nothing");
    /* what the shader holds: each intrinsic's key, and the first value of
     * each load_const after the first */
    let read = |sh: &Shader| {
        let (mut keys, mut firsts) = (std::vec::Vec::new(), std::vec::Vec::new());
        for i in sh.block_instrs(start) {
            match sh.instr(i).kind {
                Kind::Intrinsic { .. } => keys.push(sh.index(i, NirIndex::Range).unwrap() as u64),
                Kind::LoadConst { .. } if i != c => {
                    let v = sh.const_values(i);
                    assert_eq!(v, [v[0], v[0] + 1, v[0] + 2]);
                    firsts.push(v[0]);
                }
                _ => {}
            }
        }
        (keys, firsts)
    };
    let all: std::vec::Vec<u64> = (0..1500).collect();
    assert_eq!(read(&sh), (all.clone(), all.clone()));
    /* in the pool's order: two intrinsics of three go */
    for (k, &l) in made.iter().enumerate() {
        if k % 3 != 0 {
            sh.instr_remove(l);
        }
    }
    assert!(sh.sweep_dead());
    let third: std::vec::Vec<u64> = (0..1500).step_by(3).collect();
    assert_eq!(read(&sh), (third.clone(), all.clone()));
    assert!(sh.ixs.len() < slots / 2);
    /* in another order: a new intrinsic in the first one's entry has its
     * slots at the pool's end */
    let kept: std::vec::Vec<InstrId> =
        sh.block_instrs(start).filter(|&i| matches!(sh.instr(i).kind, Kind::Intrinsic { .. })).collect();
    let slots = sh.ixs.len();
    for &l in kept.iter().step_by(2) {
        sh.instr_remove(l);
    }
    sh.instr_discard(kept[0]);
    let late = make(&mut sh, 9999);
    assert_eq!(late, kept[0], "the new intrinsic took the discarded entry");
    assert!(sh.sweep_entries());
    let mut left: std::vec::Vec<u64> = (3..1500).step_by(6).collect();
    left.push(9999);
    let mut firsts = all;
    firsts.push(9999);
    assert_eq!(read(&sh), (left, firsts));
    assert!(sh.ixs.len() < slots * 2 / 3, "the sweep left the pool as it was");
}
