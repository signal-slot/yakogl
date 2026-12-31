// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A bump arena over GPU-visible memory the caller owns: the place a frame's
//! descriptors, shader programs and vertex data are written.
//!
//! The caller gives the memory as a CPU slice and the GPU address its first
//! byte has; a block's GPU address is that base plus the block's offset.
//! Alignment is reckoned on the GPU address, which is what the hardware
//! sees. A block that does not fit is refused ([`ArenaError::Full`]), never
//! wrapped or clamped, and every block starts zero-filled, so a descriptor
//! field nobody writes is 0 whatever the memory held before; but for one of
//! [`Pool::alloc_gpu_only`], which the CPU neither writes nor reads.
//!
//! The arena keeps the most it held ([`Arena::high_water`]); its owner logs
//! that when it rises past every earlier frame's (`backend.rs`): a limit set
//! while the frames were small is reached later without anyone deciding to
//! reach it (CLAUDE.md).
//!
//! A [`Pool`] chains arenas over several memories, so a frame's data grows
//! past its first chunk without moving a block.
//!
//! An arena may keep a CPU-side copy of what it wrote ([`Arena::with_copy`]):
//! [`Arena::bytes`] then reads the copy, not the GPU memory. On the Zephyr
//! boards the GPU memory is mapped Normal non-cacheable for the CPU
//! (src/osal/zephyr_mali.c, `mem_uncache`), where every load goes to DRAM;
//! the open frame's program table reads its code and descriptors back on
//! every draw (`frame::upload_program_cached`), so those two arenas keep a
//! copy (`backend.rs`, `slot_arenas`; issue #25325).
//!
//! An arena may also compose in the CPU's cached memory
//! ([`Arena::with_stage`]): the blocks allocated from then on are written
//! there and [`Arena::commit`] copies them out in one pass of wide stores.
//! A descriptor is zero-filled and then written field group by field group;
//! on uncached memory each of those is a store to DRAM, and most bytes are
//! stored twice.
//!
//! [`Arena::reset`] gives the whole arena back. It is safe only when the GPU
//! no longer reads anything in it: today no frame is ever submitted
//! (`backend.rs`, "no submit path yet"); the submit path must reset only
//! after the frame's fence.

use core::fmt;

/// Why an arena refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArenaError {
    /// The block does not fit in what is left.
    Full { label: &'static str, need: usize, align: u64, free: usize },
    /// An alignment that is not a power of two.
    BadAlign { label: &'static str, align: u64 },
    /// The memory's last byte would be past the top of the 64-bit space.
    BadBase { label: &'static str, base: u64, len: usize },
    /// A write past the end of the block it names (a builder defect).
    OutOfBlock { label: &'static str, at: usize, len: usize, block_len: usize },
    /// A block this arena did not hand out (or hands out no longer, after a
    /// reset): another arena's, or one forged. Its address or its extent is
    /// not an allocated range of this arena.
    ForeignBlock { label: &'static str, offset: usize, len: usize, gpu: u64 },
}

impl fmt::Display for ArenaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            ArenaError::Full { label, need, align, free } => {
                write!(f, "mali arena '{label}' is full: {need} bytes aligned to {align} do not fit in the {free} left")
            }
            ArenaError::BadAlign { label, align } => {
                write!(f, "mali arena '{label}': alignment {align} is not a power of two")
            }
            ArenaError::BadBase { label, base, len } => {
                write!(f, "mali arena '{label}': {len} bytes at {base:#x} pass the top of the address space")
            }
            ArenaError::ForeignBlock { label, offset, len, gpu } => write!(
                f,
                "mali arena '{label}': a block of {len} bytes at offset {offset} (GPU {gpu:#x}) is not one this arena holds"
            ),
            ArenaError::OutOfBlock { label, at, len, block_len } => write!(
                f,
                "mali arena '{label}': a write of {len} bytes at {at} passes the end of its {block_len}-byte block"
            ),
        }
    }
}

/// A block of an arena: where it is in the memory and on the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub offset: usize,
    pub gpu: u64,
    pub len: usize,
}

/// The cached memory an arena composes in ([`Arena::with_stage`]): it holds
/// the arena's bytes from `start` to the top, which its memory gets at the
/// next [`Arena::commit`]. A block is on one side of `start`, never across.
struct Stage<'m> {
    buf: &'m mut [u8],
    start: usize,
}

/// Copy `from` to `to`, sixteen bytes a store where `to` is so aligned. The
/// target's `memcpy` stores eight at a time (compiler_builtins), and the GPU
/// memory `to` is uncached: a store is a bus write unless the core gathers
/// it with its neighbours.
fn copy_wide(to: &mut [u8], from: &[u8]) {
    let n = to.len().min(from.len());
    let head = to.as_ptr().align_offset(16).min(n);
    to[..head].copy_from_slice(&from[..head]);
    let words = (n - head) / 16;
    for i in 0..words {
        let at = head + 16 * i;
        // SAFETY: `at + 16 <= n`, within both slices, which cannot overlap
        // (one is borrowed mutably); `to` is 16-byte aligned at `head`, and
        // the read asks no alignment. Volatile, so that the loop stays these
        // stores and is not made a call of `memcpy` again.
        unsafe {
            let w = from.as_ptr().add(at).cast::<u128>().read_unaligned();
            to.as_mut_ptr().add(at).cast::<u128>().write_volatile(w);
        }
    }
    let tail = head + 16 * words;
    to[tail..n].copy_from_slice(&from[tail..n]);
}

/// A bump arena (see the module documentation).
pub struct Arena<'m> {
    label: &'static str,
    base: u64,
    mem: &'m mut [u8],
    /// The CPU-side copy of `mem` ([`Arena::with_copy`]), as long as `mem`.
    copy: Option<&'m mut [u8]>,
    /// The cached memory new blocks are composed in ([`Arena::with_stage`]).
    stage: Option<Stage<'m>>,
    top: usize,
    high_water: usize,
}

impl<'m> Arena<'m> {
    /// An arena over `mem`, whose first byte the GPU sees at `base`.
    pub fn new(label: &'static str, base: u64, mem: &'m mut [u8]) -> Result<Self, ArenaError> {
        let len = mem.len();
        if (len as u64).checked_add(base).is_none() {
            return Err(ArenaError::BadBase { label, base, len });
        }
        Ok(Arena { label, base, mem, copy: None, stage: None, top: 0, high_water: 0 })
    }

    /// A zero-filled block of `len` bytes whose GPU address is a multiple of
    /// `align`.
    pub fn alloc(&mut self, len: usize, align: u64) -> Result<Block, ArenaError> {
        let b = self.take(len, align, true)?;
        let (start, end) = (b.offset, b.offset + b.len);
        if self.stage.as_ref().is_none_or(|s| start < s.start) {
            self.mem[start..end].fill(0);
        }
        if let Some(c) = self.copy.as_deref_mut() {
            c[start..end].fill(0);
        }
        Ok(b)
    }

    /// A block of `len` bytes as [`Arena::alloc`] places it, not filled:
    /// the caller writes every byte of it ([`Arena::upload`]).
    fn reserve(&mut self, len: usize, align: u64) -> Result<Block, ArenaError> {
        self.take(len, align, false)
    }

    /// The place of a block of `len` bytes. In the stage the padding before
    /// it is zeroed, and with `zero` the block too, in one fill.
    #[inline(always)]
    fn take(&mut self, len: usize, align: u64, zero: bool) -> Result<Block, ArenaError> {
        let label = self.label;
        if !align.is_power_of_two() {
            return Err(ArenaError::BadAlign { label, align });
        }
        let free = self.mem.len() - self.top;
        let full = ArenaError::Full { label, need: len, align, free };
        let at = self.base + self.top as u64;
        let pad = (at.wrapping_neg() & (align - 1)) as usize;
        let start = self.top.checked_add(pad).ok_or(full)?;
        let end = start.checked_add(len).ok_or(full)?;
        if end > self.mem.len() {
            return Err(full);
        }
        /* a block past the stage's end: what is composed goes out and the
         * stage starts again at the block; one longer than the stage is
         * written in the memory itself */
        if self.stage.as_ref().is_some_and(|s| end - s.start > s.buf.len()) {
            self.commit();
            if let Some(s) = self.stage.as_mut() {
                s.start = if len <= s.buf.len() { start } else { end };
            }
        }
        /* the padding goes out with the blocks around it; a stage that
         * started again at the block holds only the block */
        if let Some(s) = self.stage.as_mut() {
            let from = self.top.max(s.start);
            let to = if zero && start >= s.start { end } else { start };
            if from < to {
                s.buf[from - s.start..to - s.start].fill(0);
            }
        }
        self.top = end;
        self.high_water = self.high_water.max(end);
        Ok(Block { offset: start, gpu: self.base + start as u64, len })
    }

    /// A block holding `bytes`. Each byte of the block is written once:
    /// the block is `bytes` exactly, so [`Arena::alloc`]'s zero fill would
    /// only be written over (on the boards, a second pass of uncached
    /// writes).
    pub fn upload(&mut self, bytes: &[u8], align: u64) -> Result<Block, ArenaError> {
        let b = self.reserve(bytes.len(), align)?;
        self.write(b, 0, bytes)?;
        Ok(b)
    }

    /// Refuse a block that is not an allocated range of this arena: its GPU
    /// address is this arena's base plus its offset, and the range lies
    /// below the top.
    #[inline]
    fn own(&self, block: Block) -> Result<(), ArenaError> {
        let inside = block.offset.checked_add(block.len).is_some_and(|end| end <= self.top);
        if !inside || block.gpu != self.base.wrapping_add(block.offset as u64) {
            return Err(self.foreign(block));
        }
        Ok(())
    }

    #[cold]
    fn foreign(&self, block: Block) -> ArenaError {
        ArenaError::ForeignBlock { label: self.label, offset: block.offset, len: block.len, gpu: block.gpu }
    }

    #[cold]
    fn out_of_block(&self, at: usize, len: usize, block_len: usize) -> ArenaError {
        ArenaError::OutOfBlock { label: self.label, at, len, block_len }
    }

    /// [`Arena::write`] of a packed descriptor, whose length the compiler
    /// knows: into the stage, where a draw's blocks are, it is a few
    /// comparisons and stores in the caller. Every other case, and every
    /// refusal, is [`Arena::write`].
    #[inline(always)]
    pub fn put<const N: usize>(&mut self, block: Block, at: usize, bytes: &[u8; N]) -> Result<(), ArenaError> {
        if let (Some(s), None) = (self.stage.as_mut(), self.copy.as_ref()) {
            if block.gpu == self.base.wrapping_add(block.offset as u64)
                && block.len <= self.top
                && block.offset <= self.top - block.len
                && at <= block.len
                && N <= block.len - at
                && block.offset >= s.start
            {
                if let Some(to) = s.buf.get_mut(block.offset - s.start + at..).and_then(|b| b.first_chunk_mut::<N>()) {
                    *to = *bytes;
                    return Ok(());
                }
            }
        }
        self.write(block, at, bytes)
    }

    /// Write `bytes` at `at` within `block`.
    pub fn write(&mut self, block: Block, at: usize, bytes: &[u8]) -> Result<(), ArenaError> {
        self.own(block)?;
        if at.checked_add(bytes.len()).is_none_or(|end| end > block.len) {
            return Err(self.out_of_block(at, bytes.len(), block.len));
        }
        let start = block.offset + at;
        match self.stage.as_mut().filter(|s| block.offset >= s.start) {
            Some(s) => s.buf[start - s.start..start - s.start + bytes.len()].copy_from_slice(bytes),
            None => copy_wide(&mut self.mem[start..start + bytes.len()], bytes),
        }
        if let Some(c) = self.copy.as_deref_mut() {
            c[start..start + bytes.len()].copy_from_slice(bytes);
        }
        Ok(())
    }

    /// [`Arena::alloc`], the block's little-endian words then given by
    /// `fill`, which finds them zero: for a block made of many small values,
    /// each of which would be an [`Arena::write`].
    pub fn alloc_words(
        &mut self,
        words: usize,
        align: u64,
        fill: impl FnOnce(&mut [[u8; 4]]),
    ) -> Result<Block, ArenaError> {
        let b = self.alloc(4 * words, align)?;
        let (start, end) = (b.offset, b.offset + b.len);
        let staged = self.stage.as_mut().filter(|s| start >= s.start);
        let place = match (staged, self.copy.as_deref_mut()) {
            (Some(s), _) => &mut s.buf[start - s.start..end - s.start],
            (None, Some(c)) => &mut c[start..end],
            (None, None) => &mut self.mem[start..end],
        };
        fill(place.as_chunks_mut::<4>().0);
        match (self.stage.as_ref().filter(|s| start >= s.start), self.copy.as_deref_mut()) {
            (Some(s), Some(c)) => c[start..end].copy_from_slice(&s.buf[start - s.start..end - s.start]),
            (None, Some(c)) => copy_wide(&mut self.mem[start..end], &c[start..end]),
            (_, None) => {}
        }
        Ok(b)
    }

    /// The bytes of a block, as written: from the CPU-side copy when the
    /// arena keeps one, never read back from the GPU memory then.
    pub fn bytes(&self, block: Block) -> Result<&[u8], ArenaError> {
        self.own(block)?;
        if let Some(s) = self.stage.as_ref().filter(|s| block.offset >= s.start) {
            return Ok(&s.buf[block.offset - s.start..block.offset - s.start + block.len]);
        }
        Ok(&self.held()[block.offset..block.offset + block.len])
    }

    /// Everything allocated so far, from the first byte (from the copy, as
    /// [`Arena::bytes`]). Of an arena with a stage, after its
    /// [`Arena::commit`].
    pub fn used(&self) -> &[u8] {
        &self.held()[..self.top]
    }

    /// What the arena holds, read where it is cheapest: the copy, else the
    /// GPU memory.
    fn held(&self) -> &[u8] {
        self.copy.as_deref().unwrap_or(&*self.mem)
    }

    /// The arena with a CPU-side copy of its memory in `copy`, which reads
    /// then come from ([`Arena::bytes`]). `copy` must hold what the memory
    /// holds below [`Arena::top`]: an arena at top 0, or one resumed over a
    /// copy that every write since that top 0 also went into. A copy shorter
    /// than the memory is refused.
    pub fn with_copy(mut self, copy: &'m mut [u8]) -> Result<Self, ArenaError> {
        if copy.len() < self.mem.len() {
            return Err(ArenaError::Full { label: self.label, need: self.mem.len(), align: 1, free: copy.len() });
        }
        let n = self.mem.len();
        self.copy = Some(&mut copy[..n]);
        Ok(self)
    }

    /// The arena with `stage`, cached memory of the owner's, to compose in:
    /// the blocks allocated from here on are written there, and reach the
    /// arena's memory at [`Arena::commit`], which the owner calls before the
    /// GPU, or another arena over the same memory, reads them. What `stage`
    /// holds does not matter. A block below the top is written in place.
    pub fn with_stage(mut self, stage: &'m mut [u8]) -> Self {
        self.stage = Some(Stage { buf: stage, start: self.top });
        self
    }

    /// Copy what was composed in the stage out to the arena's memory
    /// ([`Arena::with_stage`]); nothing without one.
    pub fn commit(&mut self) {
        if let Some(s) = self.stage.as_mut() {
            if s.start < self.top {
                copy_wide(&mut self.mem[s.start..self.top], &s.buf[..self.top - s.start]);
            }
            s.start = self.top;
        }
    }

    /// The GPU address of the first byte.
    pub fn base(&self) -> u64 {
        self.base
    }

    /// The most bytes this arena has held.
    pub fn high_water(&self) -> usize {
        self.high_water
    }

    /// The arena's name and size, for its owner's high-water line.
    pub fn label(&self) -> &'static str {
        self.label
    }

    pub fn capacity(&self) -> usize {
        self.mem.len()
    }

    /// Give every block back (see the module documentation for when).
    pub fn reset(&mut self) {
        self.rewind(0);
    }

    /// The first free byte: what [`Arena::rewind`] and [`Arena::resume`]
    /// take.
    pub fn top(&self) -> usize {
        self.top
    }

    /// Give back every block allocated after `top` (an earlier
    /// [`Arena::top`]): a draw that did not fit is undone. A later top is
    /// ignored; nothing is ever given back twice.
    pub fn rewind(&mut self, top: usize) {
        self.top = self.top.min(top);
        if let Some(s) = self.stage.as_mut() {
            s.start = s.start.min(self.top);
        }
    }

    /// The arena over `mem` again, with the blocks below `top` kept: a frame
    /// left open between two calls goes on where it stopped. A `top` past
    /// the memory is the caller's defect and refused.
    pub fn resume(label: &'static str, base: u64, mem: &'m mut [u8], top: usize) -> Result<Self, ArenaError> {
        let mut a = Arena::new(label, base, mem)?;
        if top > a.mem.len() {
            return Err(ArenaError::Full { label, need: top, align: 1, free: a.mem.len() });
        }
        (a.top, a.high_water) = (top, top);
        Ok(a)
    }
}

/// The most chunks a [`Pool`] chains: its first and the ones grown after it.
pub const POOL_CHUNKS: usize = 9;

/// Where a [`Pool`] stands: the chunk it bumps and every chunk's top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolTop {
    pub chunk: usize,
    pub tops: [usize; POOL_CHUNKS],
}

impl PoolTop {
    /// An empty pool's.
    pub const ZERO: PoolTop = PoolTop { chunk: 0, tops: [0; POOL_CHUNKS] };

    /// The bytes held, in all chunks.
    pub fn used(&self) -> usize {
        self.tops.iter().sum()
    }
}

/// Where a [`Pool`] that is kept stands ([`Pool::mark`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolMark {
    chunk: usize,
    top: usize,
}

/// A chain of arenas, as Mesa's batch pool is a chain of BOs (Mesa 26.2.1
/// `panfrost_pool_alloc_aligned`, src/gallium/drivers/panfrost/
/// pan_mempool.c:162-164: a block that does not fit the current BO goes to
/// a new one of `ALIGN_POT(MAX2(slab_size, sz), 4096)` bytes; the stream
/// uploader that holds user vertex arrays grows the same way, u_upload_mgr.c
/// :181). A block that does not
/// fit the chunk being bumped goes to the first later chunk it fits in, and
/// the chunks it passes are left empty; one that fits no chunk is refused
/// ([`ArenaError::Full`], its `need` and `align` the block's), and the owner
/// may add a chunk and try again. Blocks never move, so every GPU address
/// handed out stays what it was: a frame that fits the first chunk is the
/// frame a single [`Arena`] over it builds, byte for byte.
pub struct Pool<'m> {
    label: &'static str,
    chunks: [Option<Chunk<'m>>; POOL_CHUNKS],
    cur: usize,
}

/// One arena of a [`Pool`], as little as it takes to make it again
/// ([`Chunk::arena`]): a back end resumes its pools at every draw, and most
/// have one chunk.
struct Chunk<'m> {
    base: u64,
    mem: &'m mut [u8],
    top: usize,
}

impl Chunk<'_> {
    fn arena(&mut self, label: &'static str) -> Result<Arena<'_>, ArenaError> {
        Arena::resume(label, self.base, self.mem, self.top)
    }
}

impl<'m> Pool<'m> {
    /// A pool of one chunk, `mem` at `base`.
    pub fn new(label: &'static str, base: u64, mem: &'m mut [u8]) -> Result<Self, ArenaError> {
        let mut chunks = [const { None }; POOL_CHUNKS];
        chunks[0] = Some((base, mem));
        Pool::resume(label, chunks, PoolTop::ZERO)
    }

    /// The pool over `chunks` (each its GPU address and memory, None for a
    /// chunk not there; the first must be), standing at `at`. A top past
    /// its chunk, a missing chunk with a top, or a bumped chunk that is not
    /// there is the caller's defect and refused.
    pub fn resume(
        label: &'static str,
        chunks: [Option<(u64, &'m mut [u8])>; POOL_CHUNKS],
        at: PoolTop,
    ) -> Result<Self, ArenaError> {
        let mut out = Pool { label, chunks: [const { None }; POOL_CHUNKS], cur: at.chunk };
        for (k, (c, o)) in chunks.into_iter().zip(out.chunks.iter_mut()).enumerate() {
            match c {
                Some((base, mem)) => {
                    /* the checks of an arena over it ([`Arena::resume`]) */
                    let (len, top) = (mem.len(), at.tops[k]);
                    if (len as u64).checked_add(base).is_none() {
                        return Err(ArenaError::BadBase { label, base, len });
                    }
                    if top > len {
                        return Err(ArenaError::Full { label, need: top, align: 1, free: len });
                    }
                    *o = Some(Chunk { base, mem, top });
                }
                None if at.tops[k] == 0 && k != 0 && k != at.chunk => {}
                None => return Err(ArenaError::Full { label, need: at.tops[k], align: 1, free: 0 }),
            }
        }
        Ok(out)
    }

    /// A zero-filled block of `len` bytes whose GPU address is a multiple of
    /// `align` (see the type's documentation for where).
    pub fn alloc(&mut self, len: usize, align: u64) -> Result<Block, ArenaError> {
        self.place(len, align, |a, len, align| a.alloc(len, align))
    }

    /// [`Pool::alloc`] for the GPU's use alone (a draw's varying buffers,
    /// which the vertex job writes before anything reads them): what the
    /// memory held stays. Zeroing it would be stores to the GPU's memory
    /// that nothing reads.
    pub fn alloc_gpu_only(&mut self, len: usize, align: u64) -> Result<Block, ArenaError> {
        self.place(len, align, |a, len, align| a.reserve(len, align))
    }

    /// `how` in the chunk the block goes to (see the type's documentation).
    fn place(
        &mut self,
        len: usize,
        align: u64,
        how: impl Fn(&mut Arena<'_>, usize, u64) -> Result<Block, ArenaError>,
    ) -> Result<Block, ArenaError> {
        let label = self.label;
        let mut free = 0;
        for k in self.cur..POOL_CHUNKS {
            let Some(c) = self.chunks[k].as_mut() else { continue };
            let mut a = c.arena(label)?;
            let placed = how(&mut a, len, align);
            let top = a.top();
            match placed {
                Ok(b) => {
                    c.top = top;
                    self.cur = k;
                    return Ok(b);
                }
                Err(ArenaError::Full { free: f, .. }) if k == self.cur => free = f,
                Err(ArenaError::Full { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        Err(ArenaError::Full { label, need: len, align, free })
    }

    /// A block holding `bytes`, each byte written once ([`Arena::upload`]).
    pub fn upload(&mut self, bytes: &[u8], align: u64) -> Result<Block, ArenaError> {
        self.place(bytes.len(), align, |a, _, align| a.upload(bytes, align))
    }

    /// The chunk whose memory holds `block`'s GPU address.
    fn chunk_of(&mut self, block: Block) -> Result<Arena<'_>, ArenaError> {
        let label = self.label;
        let foreign = ArenaError::ForeignBlock { label, offset: block.offset, len: block.len, gpu: block.gpu };
        let holds = |c: &&mut Chunk<'_>| block.gpu.wrapping_sub(c.base) < c.mem.len() as u64;
        self.chunks.iter_mut().flatten().find(holds).ok_or(foreign)?.arena(label)
    }

    /// Write `bytes` at `at` within `block`.
    pub fn write(&mut self, block: Block, at: usize, bytes: &[u8]) -> Result<(), ArenaError> {
        self.chunk_of(block)?.write(block, at, bytes)
    }

    /// The bytes of a block, as written.
    pub fn bytes(&mut self, block: Block) -> Result<&[u8], ArenaError> {
        let a = self.chunk_of(block)?;
        a.own(block)?;
        let mem: &[u8] = a.mem;
        Ok(&mem[block.offset..block.offset + block.len])
    }

    /// Where the pool stands: what [`Pool::rewind`] and [`Pool::resume`]
    /// take.
    pub fn top(&self) -> PoolTop {
        let mut tops = [0; POOL_CHUNKS];
        for (t, c) in tops.iter_mut().zip(&self.chunks) {
            *t = c.as_ref().map_or(0, |c| c.top);
        }
        PoolTop { chunk: self.cur, tops }
    }

    /// Give back every block allocated after `at` (an earlier
    /// [`Pool::top`]); as [`Arena::rewind`], nothing is given back twice.
    pub fn rewind(&mut self, at: PoolTop) {
        for (c, &t) in self.chunks.iter_mut().zip(&at.tops) {
            if let Some(c) = c {
                c.top = c.top.min(t);
            }
        }
        self.cur = self.cur.min(at.chunk);
    }

    /// Where the pool stands, for [`Pool::undo`].
    pub fn mark(&self) -> PoolMark {
        PoolMark { chunk: self.cur, top: self.chunks.get(self.cur).and_then(Option::as_ref).map_or(0, |c| c.top) }
    }

    /// Give back every block allocated after `at`: the bumped chunk's, and
    /// all of the chunks after it, which were empty then
    /// ([`Pool::place`] bumps none before it has passed those before).
    pub fn undo(&mut self, at: PoolMark) {
        for (k, c) in self.chunks.iter_mut().enumerate().skip(at.chunk) {
            if let Some(c) = c {
                c.top = c.top.min(if k == at.chunk { at.top } else { 0 });
            }
        }
        self.cur = self.cur.min(at.chunk);
    }

    /// The chunks there are.
    pub fn chunks(&self) -> usize {
        self.chunks.iter().flatten().count()
    }

    /// The bytes of every chunk.
    pub fn capacity(&self) -> usize {
        self.chunks.iter().flatten().map(|c| c.mem.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_align_on_the_gpu_address_and_start_zeroed() {
        let mut mem = [0xa5u8; 256];
        /* a base 16 past a 64-byte boundary: offset 48 is GPU-aligned */
        let mut a = Arena::new("t", 0x1010, &mut mem).expect("an arena");
        let x = a.alloc(8, 8).expect("fits");
        assert_eq!((x.offset, x.gpu), (0, 0x1010));
        let y = a.alloc(4, 64).expect("fits");
        assert_eq!((y.offset, y.gpu), (48, 0x1040));
        assert_eq!(a.bytes(y).expect("own"), [0, 0, 0, 0]);
        assert_eq!(a.high_water(), 52);
        a.write(y, 1, &[7, 8, 9]).expect("inside");
        assert_eq!(a.bytes(y).expect("own"), [0, 7, 8, 9]);
    }

    #[test]
    fn each_refusal_has_its_own_message() {
        let mut mem = [0u8; 64];
        let mut a = Arena::new("t", 0x1000, &mut mem).expect("an arena");
        let b = a.alloc(60, 4).expect("fits");
        let full = a.alloc(8, 4).unwrap_err();
        assert_eq!(full, ArenaError::Full { label: "t", need: 8, align: 4, free: 4 });
        let align = a.alloc(1, 3).unwrap_err();
        let oob = a.write(b, 58, &[0; 4]).unwrap_err();
        let mut tiny = [0u8; 2];
        let base = Arena::new("t", u64::MAX, &mut tiny).err().expect("refused");
        let msgs = [full, align, oob, base].map(|e| e.to_string());
        for (i, m) in msgs.iter().enumerate() {
            for n in &msgs[i + 1..] {
                assert_ne!(m, n);
            }
        }
        assert!(msgs[0].contains("is full") && msgs[2].contains("passes the end"));
        /* the refused blocks took nothing; a reset gives everything back */
        assert_eq!(a.high_water(), 60);
        a.reset();
        assert_eq!(a.alloc(64, 1).map(|b| b.offset), Ok(0));
    }

    /// An arena that composes in a stage gives the blocks, the bytes and,
    /// after the commit, the memory of one that does not, whatever the
    /// stage's length: blocks that end at it, pass it and are longer than
    /// it, a block written after the ones behind it, and one below the top
    /// the stage began at.
    #[test]
    fn a_stage_changes_no_byte() {
        let run = |mem: &mut [u8], stage: Option<&mut [u8]>| {
            let mut a = Arena::new("t", 0x1010, mem).expect("an arena");
            let first = a.alloc(24, 16).expect("fits");
            if let Some(s) = stage {
                a = a.with_stage(s);
            }
            let mut blocks = vec![first];
            for (i, &(len, align)) in
                [(20, 64), (64, 64), (3, 1), (7, 16), (200, 64), (32, 32), (1, 1), (80, 16)].iter().enumerate()
            {
                let b = a.alloc(len, align).expect("fits");
                let bytes: Vec<u8> = (0..len - 1).map(|k| (k + 16 * i) as u8).collect();
                a.write(b, 1, &bytes).expect("inside");
                assert_eq!(a.bytes(b).expect("own")[1..], bytes[..]);
                /* a job's `Next`: a write into the block before */
                a.write(blocks[i], 0, &[0xee]).expect("inside");
                blocks.push(b);
            }
            /* a draw that is undone, then another in its place */
            let top = a.top();
            a.upload(&[9; 40], 64).expect("fits");
            a.rewind(top);
            blocks.push(a.upload(&[5; 33], 16).expect("fits"));
            a.commit();
            a.write(blocks[2], 0, &[0x77]).expect("inside");
            (blocks, a.used().to_vec())
        };
        let want = run(&mut [0; 1024], None);
        for n in [0, 1, 16, 63, 64, 80, 100, 256, 1024] {
            assert_eq!(run(&mut [0; 1024], Some(&mut vec![0xa5; n])), want, "a stage of {n} bytes");
        }
    }

    /// A block the stage starts again at, after padding, is zero whatever
    /// the stage held at that place: the block before it is non-zero there.
    #[test]
    fn a_block_after_the_stage_restarts_is_zero() {
        for words in [false, true] {
            let (mut mem, mut stage) = ([0xa5u8; 1024], [0u8; 64]);
            let mut a = Arena::new("t", 0x1000, &mut mem).expect("an arena").with_stage(&mut stage);
            a.upload(&[0xaa; 40], 16).expect("fits");
            let b = if words { a.alloc_words(8, 64, |_| {}) } else { a.alloc(32, 64) }.expect("fits");
            assert_eq!(b.offset, 64);
            assert_eq!(a.bytes(b).expect("own"), [0; 32], "words: {words}");
            a.commit();
            assert_eq!(a.bytes(b).expect("own"), [0; 32], "words: {words}");
            assert_eq!(mem[64..96], [0; 32], "words: {words}");
        }
    }

    /// The words of a block filled at once are the ones written one by one,
    /// with and without a stage and a copy.
    #[test]
    fn words_filled_at_once_are_the_words_written() {
        for (staged, copied) in [(false, false), (true, false), (false, true), (true, true)] {
            let (mut mem, mut stage, mut copy) = ([0xa5u8; 64], [0xa5u8; 64], [0u8; 64]);
            let mut a = Arena::new("t", 0x1000, &mut mem).expect("an arena");
            if copied {
                a = a.with_copy(&mut copy).expect("as long");
            }
            if staged {
                a = a.with_stage(&mut stage);
            }
            let b = a.alloc_words(4, 16, |w| {
                w[0] = 0x0403_0201u32.to_le_bytes();
                w[2] = 7u32.to_le_bytes();
            });
            let want = [1, 2, 3, 4, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0];
            assert_eq!(a.bytes(b.expect("fits")).expect("own"), want);
            a.commit();
            assert_eq!(mem[..16], want);
            assert!(!copied || copy[..16] == want);
        }
    }

    /// [`Arena::put`] is [`Arena::write`] of a fixed length: the same bytes
    /// and the same refusals, in the stage, below it, past it, without one
    /// and with a copy.
    #[test]
    fn put_is_write() {
        type Out = (Vec<Result<(), ArenaError>>, Vec<u8>, Vec<u8>);
        fn run(stage: Option<usize>, copied: bool, put: bool) -> Out {
            let (mut mem, mut copy) = (vec![0u8; 256], vec![0u8; 256]);
            let mut buf = vec![0xa5u8; stage.unwrap_or(0)];
            let mut a = Arena::new("t", 0x1000, &mut mem).expect("an arena");
            if copied {
                a = a.with_copy(&mut copy).expect("as long");
            }
            let below = a.alloc(16, 16).expect("fits");
            if stage.is_some() {
                a = a.with_stage(&mut buf);
            }
            let (x, long) = (a.alloc(24, 16).expect("fits"), a.alloc(100, 16).expect("fits"));
            let mut out = Vec::new();
            for (b, at) in [
                (below, 8),
                (x, 0),
                (x, 16),
                (x, 17),
                (x, usize::MAX),
                (long, 92),
                (Block { gpu: x.gpu + 1, ..x }, 0),
                (Block { len: 1000, ..x }, 0),
                (Block { offset: 240, gpu: 0x10f0, len: 16 }, 0),
            ] {
                let bytes = [out.len() as u8 + 1; 8];
                out.push(if put { a.put(b, at, &bytes) } else { a.write(b, at, &bytes) });
            }
            a.commit();
            (out, mem, copy)
        }
        for stage in [None, Some(0), Some(24), Some(64), Some(256)] {
            for copied in [false, true] {
                let want = run(stage, copied, false);
                assert_eq!(want.0.iter().filter(|r| r.is_ok()).count(), 4);
                assert_eq!(run(stage, copied, true), want, "stage {stage:?}, a copy: {copied}");
            }
        }
    }

    /// A block for the GPU alone is placed as any other and keeps what the
    /// memory held.
    #[test]
    fn a_block_for_the_gpu_alone_is_not_zeroed() {
        let mut mem = [7u8; 64];
        let mut p = Pool::new("d", 0x1000, &mut mem).expect("a pool");
        p.alloc(4, 4).expect("fits");
        let b = p.alloc_gpu_only(16, 16).expect("fits");
        assert_eq!((b.gpu, b.offset), (0x1010, 16));
        assert_eq!(p.bytes(b), Ok(&[7u8; 16][..]));
        assert_eq!(p.top().tops[0], 32);
        assert!(matches!(p.alloc_gpu_only(64, 1), Err(ArenaError::Full { .. })));
    }

    /// Nothing composed is in the memory before the commit, and a rewind
    /// below what was committed is written again.
    #[test]
    fn a_stage_goes_out_at_the_commit() {
        let (mut mem, mut stage) = ([0u8; 256], [0u8; 128]);
        let mut a = Arena::new("t", 0x1000, &mut mem).expect("an arena").with_stage(&mut stage);
        let x = a.upload(&[1; 16], 16).expect("fits");
        assert_eq!(a.used(), [0; 16]);
        assert_eq!(a.bytes(x).expect("own"), [1; 16]);
        a.commit();
        assert_eq!(a.used(), [1; 16]);
        a.rewind(4);
        a.upload(&[2; 8], 4).expect("fits");
        a.commit();
        assert_eq!(a.used(), [1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2]);
    }

    /// A block of another arena, a forged one and one from before a reset
    /// are refused with their own line, not an index panic.
    #[test]
    fn a_block_this_arena_did_not_hand_out_is_refused() {
        let (mut mem_a, mut mem_b) = ([0u8; 64], [0u8; 64]);
        let mut a = Arena::new("a", 0x1000, &mut mem_a).expect("an arena");
        let mut b = Arena::new("b", 0x2000, &mut mem_b).expect("an arena");
        let from_b = b.alloc(16, 1).expect("fits");
        let own = a.alloc(16, 1).expect("fits");
        /* the same offset and length, another arena's address */
        let foreign = ArenaError::ForeignBlock { label: "a", offset: from_b.offset, len: 16, gpu: from_b.gpu };
        assert_eq!(a.write(from_b, 0, &[1]), Err(foreign));
        assert_eq!(a.bytes(from_b), Err(foreign));
        /* the right address, past the top (a forged extent) */
        let forged = Block { len: 200, ..own };
        assert!(matches!(a.write(forged, 0, &[1]), Err(ArenaError::ForeignBlock { len: 200, .. })));
        assert!(matches!(a.bytes(forged), Err(ArenaError::ForeignBlock { .. })));
        /* an extent that overflows */
        let wrap = Block { offset: usize::MAX, gpu: 0x1000u64.wrapping_add(usize::MAX as u64), len: 2 };
        assert!(matches!(a.bytes(wrap), Err(ArenaError::ForeignBlock { .. })));
        /* a block from before a reset is no longer held */
        a.reset();
        assert!(matches!(a.bytes(own), Err(ArenaError::ForeignBlock { .. })));
        /* its own block still works, and the message is its own */
        let again = a.alloc(16, 1).expect("fits");
        assert_eq!(a.bytes(again).map(<[u8]>::len), Ok(16));
        assert!(foreign.to_string().contains("is not one this arena holds"));
    }

    /// A pool of one chunk hands out the blocks an arena over the same
    /// memory does: a frame that fits is the frame it was.
    #[test]
    fn a_pool_of_one_chunk_is_its_arena() {
        let (mut ma, mut mp) = ([0x5au8; 256], [0x5au8; 256]);
        let mut a = Arena::new("d", 0x1010, &mut ma).expect("an arena");
        let mut p = Pool::new("d", 0x1010, &mut mp).expect("a pool");
        for (len, align) in [(8, 8), (4, 64), (20, 16), (1, 1), (100, 16)] {
            let (x, y) = (a.alloc(len, align), p.alloc(len, align));
            assert_eq!(x, y);
            if let Ok(b) = y {
                p.write(b, 0, &[len as u8]).expect("inside");
                a.write(b, 0, &[len as u8]).expect("inside");
            }
        }
        assert_eq!(a.alloc(200, 1), p.alloc(200, 1), "the same refusal");
        assert_eq!(p.top().tops[0], a.top());
        assert_eq!(p.top().used(), a.top());
        assert_eq!(ma, mp);
    }

    /// A block that does not fit the chunk being bumped goes to the first
    /// later chunk it fits in, passing one too small; one that fits no
    /// chunk is refused with its own size and alignment; blocks never move
    /// and are read and written in their own chunk; a rewind undoes the
    /// blocks of every chunk after the top it names, and a resume goes on
    /// where the pool stood.
    #[test]
    fn a_pool_goes_on_in_its_next_chunk_that_holds_the_block() {
        let (mut m0, mut m1, mut m2) = ([0u8; 64], [0u8; 16], [0u8; 128]);
        let (b0, b1, b2) = (0x1000u64, 0x2000u64, 0x3000u64);
        fn none<'m>() -> [Option<(u64, &'m mut [u8])>; POOL_CHUNKS] {
            [const { None }; POOL_CHUNKS]
        }
        fn mk<'m>(m: [(u64, &'m mut [u8]); 3], at: PoolTop) -> Pool<'m> {
            let mut c = none();
            for (k, m) in [0, 1, 3].into_iter().zip(m) {
                c[k] = Some(m);
            }
            Pool::resume("d", c, at).expect("a pool")
        }
        let mut p = mk([(b0, &mut m0), (b1, &mut m1), (b2, &mut m2)], PoolTop::ZERO);
        assert_eq!((p.chunks(), p.capacity()), (3, 64 + 16 + 128));
        let x = p.alloc(48, 16).expect("fits chunk 0");
        assert_eq!(x.gpu, b0);
        let mark = p.top();
        /* 32 bytes: not in chunk 0's 16 left, nor in chunk 1's 16; chunk 3 */
        let y = p.alloc(32, 16).expect("fits chunk 3");
        assert_eq!((y.gpu, y.offset), (b2, 0));
        /* chunk 1 was passed: the next small block stays in chunk 3 */
        let z = p.upload(&[1, 2, 3], 4).expect("fits chunk 3");
        assert_eq!(z.gpu, b2 + 32);
        assert_eq!(p.bytes(z), Ok(&[1u8, 2, 3][..]));
        p.write(x, 47, &[9]).expect("its own chunk");
        assert_eq!(p.top(), PoolTop { chunk: 3, tops: [48, 0, 0, 35, 0, 0, 0, 0, 0] });
        let full = p.alloc(129, 1).unwrap_err();
        assert_eq!(full, ArenaError::Full { label: "d", need: 129, align: 1, free: 93 });
        /* a block of no chunk, and one forged past a chunk's top */
        let stray = Block { offset: 0, gpu: 0x9000, len: 1 };
        assert!(matches!(p.write(stray, 0, &[1]), Err(ArenaError::ForeignBlock { gpu: 0x9000, .. })));
        assert!(matches!(p.bytes(Block { len: 100, ..y }), Err(ArenaError::ForeignBlock { .. })));
        /* the pool as it stood, resumed */
        let at = p.top();
        assert_eq!(m0[47], 9);
        let mut p = mk([(b0, &mut m0), (b1, &mut m1), (b2, &mut m2)], at);
        assert_eq!(p.top(), at);
        assert_eq!(p.alloc(4, 4).map(|b| b.gpu), Ok(b2 + 36));
        /* undo everything after the mark: chunk 3 is empty again, and chunk
         * 0 bumped */
        p.rewind(mark);
        assert_eq!(p.top(), mark);
        assert_eq!(p.alloc(16, 16).map(|b| b.gpu), Ok(b0 + 48));
        /* a later top is ignored */
        p.rewind(at);
        assert_eq!(p.top().chunk, 0);
        /* a pool that is kept gives a draw's blocks back the same way */
        let (mark, at) = (p.mark(), p.top());
        assert_eq!(p.alloc(100, 1).map(|b| b.gpu), Ok(b2));
        assert_eq!(p.top().chunk, 3);
        p.undo(mark);
        assert_eq!(p.top(), at);
        assert_eq!(p.upload(&[7; 20], 1).map(|b| b.gpu), Ok(b2));
        p.undo(mark);
        assert_eq!(p.top(), at);
        /* a pool without its first chunk, or whose bumped chunk is not there */
        assert!(Pool::resume("d", none(), PoolTop::ZERO).is_err());
        let mut c = none();
        c[0] = Some((b0, &mut m0[..]));
        assert!(Pool::resume("d", c, PoolTop { chunk: 2, ..PoolTop::ZERO }).is_err());
    }

    /// An arena with a CPU-side copy writes both and reads the copy only
    /// (issue #25325): what `bytes` and `used` give is the copy's, even where
    /// the memory differs, and an upload or an alloc puts the same bytes in
    /// both blocks (an alignment gap is written in neither). A copy shorter than the memory is refused.
    #[test]
    fn an_arena_with_a_copy_reads_the_copy() {
        let (mut mem, mut copy) = ([0xaau8; 64], [0x55u8; 64]);
        let mut a = Arena::new("code", 0x1000, &mut mem).unwrap().with_copy(&mut copy).unwrap();
        let x = a.upload(&[1, 2, 3], 16).unwrap();
        let z = a.alloc(4, 16).unwrap();
        a.write(z, 1, &[9]).unwrap();
        assert_eq!(a.bytes(x).unwrap(), [1, 2, 3]);
        assert_eq!(a.bytes(z).unwrap(), [0, 9, 0, 0]);
        let top = a.top();
        for b in [x, z] {
            let r = b.offset..b.offset + b.len;
            assert_eq!(mem[r.clone()], copy[r], "both hold what was written");
        }
        /* a copy that says otherwise is what is read */
        copy[0] = 7;
        let a = Arena::resume("code", 0x1000, &mut mem, top).unwrap().with_copy(&mut copy).unwrap();
        assert_eq!(a.bytes(x).unwrap(), [7, 2, 3]);
        assert_eq!(a.used()[..3], [7, 2, 3]);
        let (mut mem, mut short) = ([0u8; 64], [0u8; 32]);
        assert!(Arena::new("code", 0x1000, &mut mem).unwrap().with_copy(&mut short).is_err());
    }

    /// An upload is its bytes and nothing else, in an arena and in a pool,
    /// with the alignment's gap before it left as the memory held it (no
    /// zero fill is written over by the upload, issue #25325).
    #[test]
    fn an_upload_writes_its_bytes_only() {
        let mut mem = [0xeeu8; 64];
        let mut a = Arena::new("desc", 0x1001, &mut mem).unwrap();
        let b = a.upload(&[4, 5], 16).unwrap();
        assert_eq!((b.offset, b.len), (15, 2));
        assert_eq!(&mem[..17], &[[0xee; 15].as_slice(), &[4, 5]].concat()[..]);
        let mut m0 = [0xeeu8; 64];
        let mut p = Pool::new("data", 0x1001, &mut m0).unwrap();
        let b = p.upload(&[6], 16).unwrap();
        assert_eq!(p.bytes(b).unwrap(), [6]);
        assert_eq!(&m0[..16], &[[0xee; 15].as_slice(), &[6]].concat()[..]);
    }
}
