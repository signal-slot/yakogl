// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which of a stage's flat uniform dwords are default-block rows and which
//! are uniform-block member rows, and where a member dword lies in its
//! bound buffer: the table the PowerVR's and the GC7000's selectors read
//! block members in place with (docs/notes/pvr-ubo-memory-load.md §9,
//! docs/notes/gc-ubo-const-limit.md §9).
//!
//! The front end lays one flat array out per stage: a default uniform at
//! its row's `dword_off`, a block member at its own row's `dword_off`, each
//! row `dwords` long. The IR names every uniform read by that flat dword.
//! A selector reads default dwords from the stage's own uniform storage
//! and member dwords from the bound buffer itself, at the byte the member's
//! std140 layout names ([`crate::shaderc::ShcBlockMember::byte_of`], the
//! same function the GL core copies a block with for the other GPUs). So
//! it asks this table which one a dword is, and for a member, which block
//! and which byte. Each dword is mapped separately.
//!
//! The table is a sorted run of member ranges, one per block member, in the
//! compile's arena; a dword in none is a default one. Its unit tests are
//! the PowerVR's (`powervr/ubo_rows.rs`), which re-exports it.

use crate::shaderc::online::arena::{Arena, ArenaError};
use crate::shaderc::online::reflect::Reflection;
use crate::shaderc::ShcBlockMember;

/// What one flat dword is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// A default-block uniform: read from the stage's own uniform storage.
    Default,
    /// A block member's row: read from its block's bound range.
    Member {
        /// Index into `Reflection::blocks` (one per element of an array of blocks).
        block: u16,
        /// Index into `Reflection::block_members`.
        member: u16,
        /// The member's `Reflection::uniforms` row.
        row: u16,
    },
}

/// A read no single block read or default read serves.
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
    /// Index into `Reflection::blocks`: the block whose bound range the
    /// read addresses.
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
    /// The table of a stage with no block member.
    pub const EMPTY: UboRows<'static> = UboRows { ranges: &[] };

    /// Whether the stage has no block member.
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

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
/// bytes 4 apart, so one burst reads it (the PowerVR's `ld`). `bytes[..lanes]` in order.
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
