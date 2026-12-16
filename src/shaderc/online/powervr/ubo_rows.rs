// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which of a stage's flat uniform dwords are default-block rows and which
//! are uniform-block member rows, and where a member dword lies in its
//! bound buffer (docs/notes/pvr-ubo-memory-load.md §2, §5, §8.4, §9).
//!
//! The front end lays one flat array out per stage: a default uniform at
//! its row's `dword_off`, a block member at its own row's `dword_off`, each
//! row `dwords` long. The IR names every uniform read by that flat dword.
//! The selector reads default dwords from shared registers (or with `ld`
//! from the draw's copy of the array, past the shared prefix) and member
//! dwords with `ld` from the bound buffer itself, at the byte the member's
//! std140 layout names ([`crate::shaderc::ShcBlockMember::byte_of`], the
//! same function the GL core copies a block with for the other GPUs). So
//! it asks this table which one a dword is, and for a member, which block
//! and which byte. Each dword is mapped separately.
//!
//! The table is a sorted run of member ranges, one per block member, in the
//! compile's arena; a dword in none is a default one.
//!
//! Unit-test feature set: `host-test,gpu-powervr,shaderc-online` (not `report-es2`)
//! (`cargo test -p yakogl-shaderc --lib --features host-test,gpu-powervr,shaderc-online ubo_rows`).

use super::sel::{Bank, Mods, OpType, SelDst, SelGroup, SelOp, SelSrc, VReg, MAX_LD_BURST};
use crate::shaderc::online::arena::{Arena, ArenaError};
use crate::shaderc::online::reflect::Reflection;
use crate::shaderc::ShcBlockMember;

/// What one flat dword is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// A default-block uniform: a shared register.
    Default,
    /// A block member's row: `ld` from the block's address.
    Member {
        /// Index into `Reflection::blocks` (one per element of an array of blocks).
        block: u16,
        /// Index into `Reflection::block_members`.
        member: u16,
        /// The member's `Reflection::uniforms` row.
        row: u16,
    },
}

/// A read no single `ld` or register read serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Lanes in default dwords and in a block's.
    DefaultAndBlock,
    /// Lanes in two members' rows of one block.
    LeavesRow,
    /// Lanes in two blocks.
    CrossesBlocks,
    /// A lane on a dword of a member's row that holds no value (a vec3
    /// element's or a 3-row column's fourth dword).
    Padding,
    /// A run-time indexed read whose elements do not lie a fixed number of
    /// bytes apart in the buffer.
    NotStrided,
}

/// A block-member read in the bound buffer: the block, and the byte of each
/// lane from the start of the bound range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockBytes {
    /// Index into `Reflection::blocks`: the block's address pair
    /// ([`MemberLoads::block_pair`]).
    pub block: u16,
    /// Lane `l`'s byte; only the read's lanes are meaningful.
    pub lane: [u32; 4],
}

/// One member's dwords `start..end` of the flat array, and its std140
/// place in the block (`place.row` is the reflection's row; `name` is
/// empty).
#[derive(Clone, Copy)]
struct Range {
    start: u16,
    end: u16,
    block: u16,
    member: u16,
    place: ShcBlockMember,
}

const NO_PLACE: ShcBlockMember = ShcBlockMember {
    name: "",
    row: 0,
    offset: 0,
    array_stride: 0,
    matrix_stride: 0,
    row_major: false,
    gl_type: 0,
    array_size: 0,
};

#[derive(Clone, Copy)]
pub struct UboRows<'a> {
    ranges: &'a [Range],
}

impl<'a> UboRows<'a> {
    /// The table of `r`'s block members.
    pub fn build(a: &Arena<'a>, r: &Reflection<'_>) -> Result<UboRows<'a>, ArenaError> {
        let ranges =
            a.alloc_filled(r.block_members.len(), Range { start: 0, end: 0, block: 0, member: 0, place: NO_PLACE })?;
        let mut n = 0;
        for (i, bm) in r.block_members.iter().enumerate() {
            let Some(u) = r.uniforms.get(usize::from(bm.row)) else { continue };
            let i = i as u16;
            let block = r.blocks.iter().position(|b| b.first_member <= i && i - b.first_member < b.num_members);
            let at = Range {
                start: u.dword_off,
                end: u.dword_off.saturating_add(u.dwords),
                block: block.unwrap_or(0) as u16,
                member: i,
                place: ShcBlockMember {
                    name: "",
                    row: bm.row,
                    offset: bm.offset,
                    array_stride: bm.array_stride,
                    matrix_stride: bm.matrix_stride,
                    row_major: bm.row_major,
                    gl_type: bm.gl_type,
                    array_size: bm.array_size,
                },
            };
            /* insertion by start: block members are mostly in order already */
            let mut k = n;
            while k > 0 && ranges[k - 1].start > at.start {
                ranges[k] = ranges[k - 1];
                k -= 1;
            }
            ranges[k] = at;
            n += 1;
        }
        Ok(UboRows { ranges: &ranges[..n] })
    }

    /// The member range flat dword `d` lies in.
    fn range(&self, d: u32) -> Option<Range> {
        let i = self.ranges.partition_point(|x| u32::from(x.start) <= d);
        i.checked_sub(1).map(|i| self.ranges[i]).filter(|x| d < u32::from(x.end))
    }

    /// What flat dword `d` is.
    pub fn row(&self, d: u32) -> Row {
        match self.range(d) {
            Some(x) => Row::Member { block: x.block, member: x.member, row: x.place.row },
            None => Row::Default,
        }
    }

    /// Where member dword `d` lies in its bound buffer: (block, byte).
    /// `None` for a default dword or a member row's padding.
    pub fn byte(&self, d: u32) -> Option<(u16, u32)> {
        let x = self.range(d)?;
        Some((x.block, x.place.byte_of(x.end - x.start, d - u32::from(x.start))?))
    }

    /// A read of `lanes` member dwords from `d` in the buffer: every lane in
    /// one block, none on padding. Lanes need not be adjacent there (a
    /// column of a row-major matrix is not); [`runs`] groups them.
    pub fn block_bytes(&self, d: u32, lanes: u32) -> Result<BlockBytes, Refusal> {
        let Row::Member { block, .. } = self.read(d, lanes)? else { return Err(Refusal::DefaultAndBlock) };
        let mut lane = [0u32; 4];
        for (l, at) in lane.iter_mut().enumerate().take(lanes.clamp(1, 4) as usize) {
            *at = self.byte(d + l as u32).ok_or(Refusal::Padding)?.1;
        }
        Ok(BlockBytes { block, lane })
    }

    /// A run-time indexed read of `lanes` member dwords at
    /// `base + k * stride` for `k` in `0..len`: the bytes of element 0's
    /// lanes, and the byte stride by which every element `k` lies at
    /// element 0's bytes plus `k * stride` in the buffer. That holds for an
    /// array of one member (`array_stride`), a matrix's columns
    /// (`matrix_stride`, or 4 for a row-major one) and an array of structs
    /// (the struct's std140 size); anything else is refused by name.
    pub fn strided(&self, base: u32, stride: u32, len: u32, lanes: u32) -> Result<(BlockBytes, u32), Refusal> {
        let first = self.block_bytes(base, lanes)?;
        if len < 2 {
            return Ok((first, 0));
        }
        let next = self.block_bytes(base + stride, lanes)?;
        let step = next.lane[0].wrapping_sub(first.lane[0]);
        for k in 1..len {
            let e = self.block_bytes(base + k * stride, lanes)?;
            let n = lanes.clamp(1, 4) as usize;
            let linear = e.block == first.block
                && (0..n).all(|l| Some(e.lane[l]) == step.checked_mul(k).and_then(|o| first.lane[l].checked_add(o)));
            if !linear {
                return Err(Refusal::NotStrided);
            }
        }
        Ok((first, step))
    }

    /// A read of `lanes` dwords from `d`, each mapped on its own: `Default`
    /// if all are, `Member` if all are in one member's row, else a refusal.
    pub fn read(&self, d: u32, lanes: u32) -> Result<Row, Refusal> {
        let first = self.row(d);
        for l in 1..lanes {
            match (first, self.row(d + l)) {
                (Row::Default, Row::Default) => {}
                (Row::Member { member: a, .. }, Row::Member { member: b, .. }) if a == b => {}
                (Row::Member { block: a, .. }, Row::Member { block: b, .. }) if a == b => {
                    return Err(Refusal::LeavesRow)
                }
                (Row::Member { .. }, Row::Member { .. }) => return Err(Refusal::CrossesBlocks),
                _ => return Err(Refusal::DefaultAndBlock),
            }
        }
        Ok(first)
    }
}

/// The runs of adjacent lanes of a read: `(first lane, lanes)`, each run's
/// bytes 4 apart, so one `ld` burst reads it. `bytes[..lanes]` in order.
pub fn runs(bytes: &[u32; 4], lanes: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
    let n = lanes.clamp(1, 4);
    let mut l = 0;
    core::iter::from_fn(move || {
        if l >= n {
            return None;
        }
        let first = l;
        l += 1;
        while l < n && bytes[l as usize].checked_sub(bytes[l as usize - 1]) == Some(4) {
            l += 1;
        }
        Some((first, l - first))
    })
}

/// What a member read adds its byte offset to: the address of the draw's
/// copy of the stage's flat array, or of a block's bound range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    /// The flat array (a default row past the shared prefix).
    Array,
    /// Block `k` of `Reflection::blocks`, read in place.
    Block(u16),
}

/// Whether, and from where, a stage reads its uniform-block members with
/// `ld` (docs/notes/pvr-ubo-memory-load.md §2, §3, §8.4, §9).
///
/// **Off by default.** Off, every uniform dword is a shared-register read
/// and no [`SelOp::Ld`] or [`SelOp::Add64`] is made. The online chain
/// turns it on for a stage that reads a block member
/// (`chain::shared_layout`, `select::SharedLayout`) and reports the
/// pair in the record (`ubo_addr_off1`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemberLoads {
    /// Read block members from memory.
    pub on: bool,
    /// The shared register of the address pair's low dword (the high dword
    /// is the next one; no alignment, §3), as selection names shared
    /// registers: from the start of the uniform data, so the shared prefix
    /// `uniform_sh_dwords`. The chain adds the descriptors' size after
    /// selection, which makes it the record's `ubo_addr_off1 - 1`
    /// (`base + uniform_sh_dwords`, §8.4). It holds the address of the
    /// draw's copy of the flat array ([`Base::Array`]).
    pub pair: u16,
    /// The blocks `Reflection::blocks` lists: block `k`'s address pair is
    /// [`Self::block_pair`]`(k)`, right after the array's pair (§9).
    pub blocks: u16,
}

/// The byte offset a member read adds to the block address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberOffset {
    /// A constant read: the member's flat dword (its row's `dword_off` plus
    /// the lane). The byte offset is `4 * dword`.
    Dword(u32),
    /// A run-time read: a 32-bit byte offset the selector computed (the
    /// clamped index times the byte stride, plus `4 * base_dw`; §2).
    Bytes(SelSrc),
}

impl MemberLoads {
    /// The low register of block `k`'s address pair: two per block after
    /// the array's pair. `None` past the blocks.
    pub fn block_pair(self, k: u16) -> Option<u16> {
        if k >= self.blocks {
            return None;
        }
        self.pair.checked_add(2)?.checked_add(k.checked_mul(2)?)
    }

    /// The first register past the pairs.
    pub fn end(self) -> u16 {
        self.pair.saturating_add(2).saturating_add(self.blocks.saturating_mul(2))
    }

    /// The groups of one member read, §2's sequence: `add64_32` of the
    /// shared pair of `base` and the byte offset into the pair `addr`, `addr + 1`;
    /// `ld` of `burst` dwords into the run `dst` .. `dst + burst - 1`; and
    /// the `wdf` after which the run holds the data. `addr` and `dst` must
    /// be fresh values, `addr + 1` and the run's later registers too.
    ///
    /// `None` when the option is off, or for a burst outside
    /// 1..=[`MAX_LD_BURST`] (a read wider than a vec4 is two reads).
    pub fn load(self, base: Base, offset: MemberOffset, burst: u8, addr: VReg, dst: VReg) -> Option<[SelGroup; 3]> {
        if !self.on || !(1..=MAX_LD_BURST).contains(&burst) {
            return None;
        }
        let pair = match base {
            Base::Array => self.pair,
            Base::Block(k) => self.block_pair(k)?,
        };
        let sh = |reg: u16| Some(SelSrc::Fixed { bank: Bank::Shared, reg, mods: Mods::default() });
        let off = match offset {
            MemberOffset::Dword(d) => SelSrc::Imm(d.checked_mul(4)?),
            MemberOffset::Bytes(s) => s,
        };
        Some([
            SelGroup {
                op: SelOp::Add64,
                ty: OpType::U32,
                dst: Some(SelDst::Virtual(addr)),
                srcs: [sh(pair), sh(pair.checked_add(1)?), Some(off)],
            },
            SelGroup {
                op: SelOp::Ld { burst },
                ty: OpType::U32,
                dst: Some(SelDst::Virtual(dst)),
                srcs: [Some(SelSrc::Virtual { v: addr, mods: Mods::default() }), None, None],
            },
            SelGroup { op: SelOp::WaitData, ty: OpType::U32, dst: None, srcs: [None; 3] },
        ])
    }
}

#[cfg(test)]
mod load_tests {
    //! The member-read groups through the passes the chain runs them
    //! through -- `prepare`, `index_high_shared`, the allocator, the
    //! `ld`/`wdf` order check, the builder and the decode-back check --
    //! with the emitted words pinned. Built directly, apart from the
    //! selector's routing (`select::SharedLayout`). Feature set
    //! `host-test,gpu-powervr,shaderc-online`.
    use super::*;
    use crate::shaderc::online::powervr::alloc::{allocate, Boundary, Limits};
    use crate::shaderc::online::powervr::assemble::build_group;
    use crate::shaderc::online::powervr::encode::encode_group;
    use crate::shaderc::online::powervr::prepare::{index_high_shared, prepare_counted};
    use crate::shaderc::online::powervr::select::Selected;
    use crate::shaderc::online::powervr::verify::{check_group, check_ld_waits};
    use std::string::String;
    use std::vec::Vec;

    const LIMITS: Limits = Limits { temps: 64, shared: 2048, vtx_in: 32, coeff: 32 };

    /// One built group: its listing (operands named, offsets left out) and
    /// its bytes in hex.
    type Built = (String, String);

    /// `groups` through the passes, each built group checked against its
    /// meaning on the way. `live_in` is written before the first group (a
    /// run-time offset), `live_out` read after the last (the loaded lanes).
    fn build(groups: &[SelGroup], live_in: &[VReg], live_out: &[VReg]) -> Vec<Built> {
        let mut buf = std::vec![0u8; 1 << 20];
        let a = Arena::new(&mut buf);
        let sel = Selected {
            groups: a.alloc_copy(groups).unwrap(),
            vregs: 64,
            outputs: &[],
            inputs: &[],
            discard: None,
            alpha_to_one: None,
        };
        let (sel, _) = prepare_counted(&sel, &a).expect("prepares");
        let sel = index_high_shared(&sel, &a).expect("indexes");
        check_ld_waits(sel.groups).expect("waits, before allocation");
        let al = allocate(sel.groups, LIMITS, [], Boundary { live_in, live_out }, &a).expect("allocates");
        check_ld_waits(al.groups).expect("waits, after allocation");
        let mut out = Vec::new();
        for g in al.groups {
            let b = build_group(g).unwrap_or_else(|e| panic!("{g:?}: {e:?}"));
            let mut bytes = std::vec![0u8; b.total];
            assert_eq!(encode_group(&b, &mut bytes, 0), Ok(b.total));
            if g.op != SelOp::WaitData {
                assert_eq!(check_group(g, "mbyp", &bytes), Ok(b.total), "{g:?}");
            }
            let mut text = String::new();
            super::super::listing::group_text(&mut text, 0, &b).unwrap();
            let text = text.trim().split_once(' ').map_or(String::new(), |(_, t)| t.trim().into());
            out.push((text, bytes.iter().map(|x| std::format!("{x:02x}")).collect::<Vec<_>>().join(" ")));
        }
        out
    }

    const ON: MemberLoads = MemberLoads { on: true, pair: 8, blocks: 0 };

    fn seq(m: MemberLoads, off: MemberOffset, burst: u8) -> (Vec<SelGroup>, Vec<VReg>) {
        let g = m.load(Base::Array, off, burst, VReg(10), VReg(20)).expect("on");
        (g.to_vec(), (0..u32::from(burst)).map(|k| VReg(20 + k)).collect())
    }

    fn show(b: &[Built]) -> String {
        b.iter().map(|(t, h)| std::format!("{t}\n    {h}\n")).collect()
    }

    #[test]
    fn off_makes_no_groups() {
        assert_eq!(MemberLoads::default().load(Base::Array, MemberOffset::Dword(0), 1, VReg(0), VReg(2)), None);
        assert!(!MemberLoads::default().on);
        assert_eq!(ON.load(Base::Array, MemberOffset::Dword(0), 5, VReg(0), VReg(2)), None);
        assert_eq!(ON.load(Base::Array, MemberOffset::Dword(0), 0, VReg(0), VReg(2)), None);
        assert_eq!(ON.load(Base::Array, MemberOffset::Dword(u32::MAX), 1, VReg(0), VReg(2)), None, "past 2^32 bytes");
    }

    /// The words of the groups, and each group's listing holding `facts`.
    fn pinned(got: &[Built], want: &[(&[&str], &str)]) {
        assert_eq!(got.len(), want.len(), "{}", show(got));
        for ((text, hex), (facts, words)) in got.iter().zip(want) {
            assert_eq!(hex, words, "{}", show(got));
            for f in *facts {
                assert!(text.contains(f), "`{f}` not in\n{text}");
            }
        }
    }

    /* Each read starts with the high dword of the pair sh8:sh9 moved to a
     * temporary (`add64_32`'s s1 has no shared form,
     * `legalise::mem_src_banks`): to t0, or to t1 when t0 is taken. */
    const MOVE_SH9_T0: (&[&str], &str) =
        (&["mbyp", "sb0=shared s0=9", "dbN=temp dN=0"], "35 82 00 87 89 08 00 00 00 40");
    const MOVE_SH9_T1: (&[&str], &str) =
        (&["mbyp", "sb0=shared s0=9", "dbN=temp dN=1"], "35 82 00 87 89 08 00 00 00 41");
    /* `wdf` on DRC 0 (`fragment::wait_data`). */
    const WDF: (&[&str], &str) = (&["ctrlop=wdf", "miscctl=0"], "02 80 6a ff");
    /* `add64_32.s t2, t3 = sh8, t0, t1`: the high dword in t0, the byte
     * offset in t1, the sum into the pair t2:t3. */
    const ADD_SH8_T0_T1: (&[&str], &str) = (
        &["add6432", "s=1", "sb0=shared s0=8", "sb1=temp s1=0", "sb2=temp s2=1", "d0=2", "d1=3"],
        "37 8e 00 e8 88 60 80 41 08 00 c0 82 43 ff",
    );
    /* `add64_32.s t2, t3 = sh8, t1, t0`: the operands the other way round. */
    const ADD_SH8_T1_T0: (&[&str], &str) = (
        &["add6432", "s=1", "sb0=shared s0=8", "sb1=temp s1=1", "sb2=temp s2=0", "d0=2", "d1=3"],
        "37 8e 00 e8 88 61 80 40 08 00 c0 82 43 ff",
    );
    /* `ld t0, drc0, 1, t2:t3`: the backend word f1 04 00 of the note's §1
     * table (DRC 0, burst 1, s0, normal). */
    const LD1_T2_T0: (&[&str], &str) = (
        &["ld_immbl", "burstlen=1", "cachemode_ld=normal", "drc=0", "sb0=temp s0=2", "sb3=temp s3=0"],
        "65 a0 00 f1 04 00 42 40 00 ff",
    );

    /// A 16384-byte block's first dword (byte 0): `add64_32` of sh8, sh9
    /// and byte 0 -- special register 0, no move -- into t1:t2, then `ld`
    /// burst 1 from the pair into t0 (free again once the sum read it) and
    /// `wdf`.
    #[test]
    fn the_first_dword_of_a_16384_byte_block() {
        let (g, out) = seq(ON, MemberOffset::Dword(0), 1);
        pinned(
            &build(&g, &[], &out),
            &[
                MOVE_SH9_T0,
                (
                    &["add6432", "s=1", "sb0=shared s0=8", "sb1=temp s1=0", "sb2=special s2=0", "d0=1", "d1=2"],
                    "37 8e 00 e8 88 60 80 00 08 00 c0 81 42 ff",
                ),
                (&["ld_immbl", "burstlen=1", "sb0=temp s0=1", "sb3=temp s3=0"], "65 a0 00 f1 04 00 41 40 00 ff"),
                WDF,
            ],
        );
    }

    /// Its last dword (byte 16380): the offset has no constant register, so
    /// a `movi32` puts it in t1 for the `add64_32`.
    #[test]
    fn the_last_dword_of_a_16384_byte_block() {
        let (g, out) = seq(ON, MemberOffset::Dword(4095), 1);
        pinned(
            &build(&g, &[], &out),
            &[
                MOVE_SH9_T0,
                (&["bbyp0bm_imm32", "imm32=16380", "dN=1"], "86 92 40 13 fc 3f 00 00 00 00 41 ff"),
                ADD_SH8_T0_T1,
                LD1_T2_T0,
                WDF,
            ],
        );
    }

    /// The last vec4 (dwords 4092..4095, byte 16368) in one 4-dword burst:
    /// backend word f1 10 00 (§1's `ld drc0, 4, s0`). The run is t4..t7, not
    /// t0..t3: the address pair t2:t3 stays live to the `wdf`.
    #[test]
    fn a_four_dword_burst_at_the_end_of_a_16384_byte_block() {
        let (g, out) = seq(ON, MemberOffset::Dword(4092), 4);
        pinned(
            &build(&g, &[], &out),
            &[
                MOVE_SH9_T0,
                (&["bbyp0bm_imm32", "imm32=16368", "dN=1"], "86 92 40 13 f0 3f 00 00 00 00 41 ff"),
                ADD_SH8_T0_T1,
                (&["ld_immbl", "burstlen=4", "sb0=temp s0=2", "sb3=temp s3=4"], "65 a0 00 f1 10 00 42 44 00 ff"),
                WDF,
            ],
        );
    }

    /// A run-time byte offset (here a value written before the program, t0)
    /// goes into the `add64_32` as it is.
    #[test]
    fn a_run_time_offset() {
        let off = MemberOffset::Bytes(SelSrc::Virtual { v: VReg(5), mods: Mods::default() });
        let (g, out) = seq(ON, off, 1);
        pinned(&build(&g, &[VReg(5)], &out), &[MOVE_SH9_T1, ADD_SH8_T1_T0, LD1_T2_T0, WDF]);
    }

    /// The pair past sh255 (a 1536-dword default prefix puts it there):
    /// both halves are read through `idx0`, each group setting it first
    /// (`prepare::index_high_shared`, as pco's legalizer does): the move of
    /// the high dword at idx0 = 301, the `add64_32`'s low dword at idx0 =
    /// 300. A check of our rewrite, not of the hardware (§3).
    #[test]
    fn a_pair_past_sh255_is_read_through_idx0() {
        let (g, out) = seq(MemberLoads { on: true, pair: 300, blocks: 0 }, MemberOffset::Dword(4095), 1);
        pinned(
            &build(&g, &[], &out),
            &[
                (&["bbyp0bm_imm32", "imm32=301", "dbN=idx0 dN=5"], "86 92 40 13 2d 01 00 00 00 00 85 0c"),
                (&["mbyp", "sb0=idx0 s0=3", "dbN=temp dN=0"], "35 82 00 87 83 0c 00 00 00 40"),
                (&["bbyp0bm_imm32", "imm32=16380", "dN=1"], "86 92 40 13 fc 3f 00 00 00 00 41 ff"),
                (&["bbyp0bm_imm32", "imm32=300", "dbN=idx0 dN=5"], "86 92 40 13 2c 01 00 00 00 00 85 0c"),
                (
                    &["add6432", "sb0=idx0 s0=3", "sb1=temp s1=0", "sb2=temp s2=1", "d0=2", "d1=3"],
                    "37 8e 00 e8 83 60 90 41 0c 00 00 c0 82 43",
                ),
                LD1_T2_T0,
                WDF,
            ],
        );
    }

    /// Two reads in a row: the second pair and run are placed apart from the
    /// first's lanes, which are still live, and each `ld` waits for its own
    /// `wdf`.
    #[test]
    fn two_reads_keep_their_runs_apart() {
        let mut g = ON.load(Base::Array, MemberOffset::Dword(0), 4, VReg(10), VReg(20)).unwrap().to_vec();
        g.extend(ON.load(Base::Array, MemberOffset::Dword(4092), 4, VReg(12), VReg(24)).unwrap());
        let out: Vec<VReg> = (20..28).map(VReg).collect();
        let b = build(&g, &[], &out);
        let runs: Vec<&str> = b.iter().filter(|(t, _)| t.contains("ld_immbl")).map(|(t, _)| t.as_str()).collect();
        assert_eq!(runs.len(), 2);
        let s3 = |t: &str| t.split("sb3=temp s3=").nth(1).and_then(|x| x.split_whitespace().next()).unwrap().to_owned();
        let (a, c): (u32, u32) = (s3(runs[0]).parse().unwrap(), s3(runs[1]).parse().unwrap());
        assert!(a + 4 <= c || c + 4 <= a, "the runs t{a}.. and t{c}.. overlap\n{}", show(&b));
    }
}

#[cfg(all(test, not(feature = "report-es2")))] /* the shaders are ES 3.0 */
mod tests {
    use super::*;
    use crate::shaderc::online::store;

    /// `src`'s fragment shader lowered as the PowerVR lowers it, and its table.
    fn with_rows(src: &str, f: impl FnOnce(&Reflection<'_>, &UboRows<'_>)) {
        use crate::shaderc::online::{lower, sema::Stage};
        store::with_scratch(|a| {
            let text = a.alloc_str(src).unwrap();
            let l = lower::compile_to_ir_ordered(a, Stage::Fragment, text, super::super::MAT_TIMES_VEC_ORDER)
                .map_err(|e| e.msg)
                .unwrap();
            let t = UboRows::build(a, &l.reflection).unwrap();
            f(&l.reflection, &t);
        })
        .unwrap();
    }

    /// Whether a row is called `name`, or `<instance>.name` for a block member.
    fn named(row: &str, name: &str) -> bool {
        row == name || row.rsplit_once('.').is_some_and(|(_, m)| m == name)
    }

    /// The flat dword of the row named `name`.
    fn off(r: &Reflection<'_>, name: &str) -> u32 {
        let u = r.uniforms.iter().find(|u| named(u.name, name));
        u32::from(u.unwrap_or_else(|| panic!("no row {name}")).dword_off)
    }

    fn member(r: &Reflection<'_>, name: &str) -> u16 {
        r.block_members.iter().position(|m| named(m.row_name, name)).unwrap_or_else(|| panic!("no member {name}"))
            as u16
    }

    const SMALL: &str = "#version 300 es
precision highp float;
uniform vec4 d;
uniform float e;
layout(std140) uniform B { vec4 a; float b; mat2 m; } blk;
out vec4 o;
void main() { o = d * e + blk.a * blk.b + vec4(blk.m[1], 0.0, 0.0); }
";

    #[test]
    fn default_and_member_dwords_are_told_apart() {
        with_rows(SMALL, |r, t| {
            let d = off(r, "d");
            assert_eq!(t.row(d), Row::Default);
            assert_eq!(t.row(d + 3), Row::Default);
            assert_eq!(t.row(off(r, "e")), Row::Default);
            assert_eq!(t.read(d, 4), Ok(Row::Default));
            let a = off(r, "a");
            match t.row(a) {
                Row::Member { block, member: m, row } => {
                    assert_eq!((block, m), (0, member(r, "a")));
                    assert_eq!(u32::from(r.uniforms[usize::from(row)].dword_off), a);
                }
                x => panic!("{x:?}"),
            }
            assert!(matches!(t.read(a, 4), Ok(Row::Member { .. })));
            assert!(matches!(t.row(off(r, "b")), Row::Member { block: 0, .. }));
            assert!(matches!(t.row(off(r, "m")), Row::Member { block: 0, .. }));
            /* past every row is default */
            assert_eq!(t.row(60000), Row::Default);
        });
    }

    #[test]
    fn a_vec4_straddling_two_members_is_refused() {
        with_rows(SMALL, |r, t| {
            let (a, b) = (off(r, "a"), off(r, "b"));
            assert_eq!(b, a + 4, "b follows a's four dwords");
            assert_eq!(t.read(b - 2, 4), Err(Refusal::LeavesRow));
            assert_eq!(t.read(a, 4), Ok(t.row(a)));
        });
    }

    #[test]
    fn two_blocks_and_default_into_block_are_refused() {
        let src = "#version 300 es
precision highp float;
uniform vec4 d;
layout(std140) uniform A { vec4 a; } ba;
layout(std140) uniform B { vec4 b; } bb;
out vec4 o;
void main() { o = d + ba.a + bb.b; }
";
        with_rows(src, |r, t| {
            let (d, a, b) = (off(r, "d"), off(r, "a"), off(r, "b"));
            assert!(matches!(t.row(a), Row::Member { block: 0, .. }));
            assert!(matches!(t.row(b), Row::Member { block: 1, .. }));
            assert_eq!(b, a + 4);
            assert_eq!(t.read(a + 2, 4), Err(Refusal::CrossesBlocks));
            if d + 4 == a {
                assert_eq!(t.read(d + 2, 4), Err(Refusal::DefaultAndBlock));
            }
        });
    }

    /// 16384 bytes as 4 * `vec4[255]` + `vec4[4]` (1024 vec4s).
    /// The online front end takes the 4096-dword stage array: the table is
    /// built from the lowered module's own reflection.
    #[test]
    fn a_16384_byte_block_maps_its_first_and_last_dword() {
        let src = "#version 300 es
precision highp float;
layout(std140) uniform Big { vec4 a0[255]; vec4 a1[255]; vec4 a2[255]; vec4 a3[255]; vec4 tail[4]; } b;
uniform int i;
out vec4 o;
void main() { o = b.a0[0] + b.tail[3] + b.a2[i]; }
";
        with_rows(src, |r, t| {
            assert_eq!(r.blocks.len(), 1);
            assert_eq!(r.blocks[0].data_size, 16384);
            let first = off(r, "a0");
            let last = off(r, "tail") + 4 * 3 + 3;
            assert_eq!(last - first, 4095);
            assert!(matches!(t.row(first), Row::Member { block: 0, .. }));
            match t.row(last) {
                Row::Member { block: 0, member: m, .. } => assert_eq!(m, member(r, "tail")),
                x => panic!("{x:?}"),
            }
            assert_eq!(t.row(last + 1), Row::Default);
            assert!(matches!(t.read(last - 3, 4), Ok(Row::Member { .. })));
            /* a run-time index into a2 stays inside a2's row */
            let a2 = off(r, "a2");
            assert!(matches!(t.read(a2 + 4 * 254, 4), Ok(Row::Member { .. })));
            assert_eq!(t.read(a2 + 4 * 254 + 2, 4), Err(Refusal::LeavesRow));
            assert_eq!(t.row(off(r, "i")), Row::Default);
        });
    }

    #[test]
    fn matrix_rows_follow_the_flat_array_packing() {
        let src = "#version 300 es
precision highp float;
layout(std140, row_major) uniform R { mat4 r; mat2x3 s; } b;
layout(std140) uniform C { mat4 c; } k;
out vec4 o;
void main() { o = b.r[1] + vec4(b.s[0], 0.0) + k.c[3]; }
";
        with_rows(src, |r, t| {
            /* a mat4 is four 4-dword columns (program.rs copy_block_member) */
            let (mr, mc) = (off(r, "r"), off(r, "c"));
            for c in 0..4 {
                assert!(matches!(t.read(mr + 4 * c, 4), Ok(Row::Member { block: 0, .. })));
                assert!(matches!(t.read(mc + 4 * c, 4), Ok(Row::Member { block: 1, .. })));
            }
            let rm = &r.block_members[usize::from(member(r, "r"))];
            assert!(rm.row_major);
            assert_eq!(r.uniforms[usize::from(rm.row)].dwords, 16);
            /* mat2x3: two columns of three rows, a column strided to 4 dwords */
            let s = off(r, "s");
            let sm = &r.block_members[usize::from(member(r, "s"))];
            assert!(sm.row_major);
            assert_eq!(r.uniforms[usize::from(sm.row)].dwords, 8);
            assert!(matches!(t.read(s, 8), Ok(Row::Member { .. })));
            assert_eq!(t.read(mr + 12, 8), Err(Refusal::LeavesRow));
        });
    }

    /// The bytes each lane of a read finds in the buffer (§9): a
    /// column_major column is one run of adjacent bytes, a row_major
    /// column one byte per row, 16 apart.
    #[test]
    fn a_read_maps_each_lane_to_its_std140_byte() {
        let src = "#version 300 es
precision highp float;
layout(std140, row_major) uniform R { mat4 r; mat2x3 s; mat3 t; } b;
layout(std140) uniform C { mat4 c; } k;
out vec4 o;
void main() { o = b.r[1] + vec4(b.s[0], 0.0) + k.c[3] + vec4(b.t[2], 0.0); }
";
        with_rows(src, |r, t| {
            /* r at byte 0 of R, s at 64 (a row_major mat2x3 is three
             * 16-byte rows), t at 112; c at byte 0 of C */
            let (mr, ms, mt, mc) = (off(r, "r"), off(r, "s"), off(r, "t"), off(r, "c"));
            let row_col1 = t.block_bytes(mr + 4, 4).unwrap();
            assert_eq!((row_col1.block, row_col1.lane), (0, [4, 20, 36, 52]));
            assert_eq!(runs(&row_col1.lane, 4).collect::<Vec<_>>(), [(0, 1), (1, 1), (2, 1), (3, 1)]);
            let col3 = t.block_bytes(mc + 12, 4).unwrap();
            assert_eq!((col3.block, col3.lane), (1, [48, 52, 56, 60]));
            assert_eq!(runs(&col3.lane, 4).collect::<Vec<_>>(), [(0, 4)]);
            /* a mat2x3 column: three rows of a row_major matrix */
            assert_eq!(t.block_bytes(ms, 3).unwrap().lane[..3], [64, 80, 96]);
            assert_eq!(t.byte(ms + 4 + 2), Some((0, 64 + 2 * 16 + 4)));
            /* a mat3 column is 4 dwords in the flat array; the 4th is padding */
            assert_eq!(t.block_bytes(mt + 8, 3).unwrap().lane[..3], [112 + 8, 112 + 16 + 8, 112 + 32 + 8]);
            assert_eq!(t.block_bytes(mt + 8, 4), Err(Refusal::Padding));
            assert_eq!(t.byte(mt + 3), None);
        });
    }

    /// A read at a run-time index: element 0's bytes and the bytes from one
    /// element to the next, the array stride; elements that leave the
    /// block are refused.
    #[test]
    fn an_indexed_read_strides_by_the_array_stride() {
        let src = "#version 300 es
precision highp float;
layout(std140) uniform Big { vec4 a0[255]; vec4 a1[255]; vec4 a2[255]; vec4 a3[255]; vec4 tail[4]; } b;
uniform int i;
out vec4 o;
void main() { o = b.a2[i]; }
";
        with_rows(src, |r, t| {
            let a2 = off(r, "a2");
            let (at, step) = t.strided(a2, 4, 255, 4).unwrap();
            assert_eq!((at.block, at.lane, step), (0, [8160, 8164, 8168, 8172], 16));
            /* one element: no step */
            assert_eq!(t.strided(a2, 4, 1, 4).unwrap().1, 0);
            /* every second element: twice the stride */
            assert_eq!(t.strided(a2, 8, 127, 4).unwrap().1, 32);
            /* past the block's last member is the default block */
            assert_eq!(t.strided(off(r, "tail"), 4, 5, 4), Err(Refusal::DefaultAndBlock));
        });
    }
}
