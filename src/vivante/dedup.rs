// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The state groups a draw writes, as the open command stream last wrote
//! them: a draw writes a group only when its words differ from those (fix F2
//! of docs/notes/gl-draw-fixed-cost.md; Mesa's etnaviv keeps `ETNA_DIRTY_*`
//! bits for the same purpose, the V3D back end its `PACK` rows).
//!
//! Each group is written into a scratch buffer first, by the same writer as
//! before (`backend.rs` `emit_draw`), and compared with the words the stream
//! holds last for it. Equal: nothing goes into the stream, and the registers
//! still hold those values. Different: the words are copied into the stream
//! and kept. So the stream a draw ends up with sets every register to the
//! value the stream without the skip would set it to, whatever the GL state:
//! no input of a group has to be listed for this to hold.
//!
//! Writing a group's words costs more CPU than storing them on a host with
//! cacheable command buffers, so the groups that cost most to write
//! (raster, pixel engine, shader wiring, program: about 0.35 us of a host
//! draw; and the textures, whose descriptors are built before there is a
//! word to compare) also carry a key: the inputs their writer reads, listed
//! by the caller ([`group_keyed`], [`look_up`]). A key equal to the one the
//! kept words were written from skips the writer as well. A key that misses
//! an input would skip words that differ, so with [`set_verify`] on -- the
//! default in a `host-test` build, so every host test of the GC7000 runs it
//! -- a key hit writes the words anyway and panics if they are not the kept
//! ones.
//!
//! What it rests on, and where each is kept:
//!
//! * The words kept are the ones the GPU's registers hold, so they are
//!   forgotten ([`invalidate`]) wherever that may stop being true: a new
//!   stream (`frame_open`, which writes the context reset of
//!   `emit_context_init`, and `frame_submit`, after whose resolve the stream
//!   ends), a draw taken back out of the stream (`Mark::restore`), the
//!   mipmap chain's kicks (`mipmap.rs`), the depth resolve, `gc_init` and
//!   `gc_shutdown`, and switching the skip off or on.
//! * No two groups, and nothing else written between two draws of one
//!   stream (the flushes, the stalls, the occlusion counter), write the
//!   same register. The groups'
//!   registers are listed in `backend.rs` above `emit_draw`.
//! * A group holds no register whose write does something beyond setting
//!   its value: the cache flushes, the stalls and the two instruction-cache
//!   prefetches stay outside every group and are written at every draw, as
//!   before. The one exception is the texture descriptors' INVALIDATE in
//!   [`Group::Textures`]: it is needed only when the descriptor a slot reads
//!   changed, and equal words mean the same descriptor at the same address
//!   ([`descriptor`]). The shader code and the constants are one group, so the order
//!   the constant file's steering needs (`shader.rs` `emit_prefetch`) is
//!   kept whenever either is written.
//! * A key names a shader by its address and its code's GPU address: the
//!   code's memory is held while the open frame may use it (the OSAL frees
//!   it for the next kick at the earliest, `frame_open_to_osal`), so no
//!   other shader takes that address inside one stream.
//!
//! The same rule keeps one thing that is no group: what each shader reads of
//! uniform buffers ([`ubo_reads`]), found in its constant table once a stream.
//!
//! [`set_enabled`]`(false)` writes every group at every draw again, as the
//! back end did before; the host tests compare the two.

use crate::shaderc::ShcShader;
use crate::util::Global;

use super::cmd::GcCmd;

/// The groups, in the order `emit_draw` writes them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    /// The vertex elements (`emit_vertex_elements`).
    Vertex,
    /// The index stream's address, type and restart index.
    Index,
    /// The vertex streams' addresses, strides and divisors (`emit_streams`).
    Streams,
    /// Viewport, scissor and rasteriser (`emit_raster_state`).
    Raster,
    /// The rasteriser's varying packing and early depth (`emit_ra_state`).
    Ra,
    /// Multisampling (`emit_msaa_state`).
    Msaa,
    /// Depth, stencil, blending and the colour surfaces (`emit_pe_state`).
    Pe,
    /// The two stages' wiring (`shader::emit_shader_state`).
    Shader,
    /// The instruction ranges and the constant file
    /// (`shader::emit_shader_code`, `shader::emit_uniforms`).
    Program,
    /// VS_SAMPLER_BASE, the samplers, the texture descriptors' addresses and
    /// their INVALIDATEs (`texture::emit_textures`). Equal words name the same
    /// descriptors: an address the stream gave a slot holds the same words
    /// until the stream ends ([`descriptor`]), so the descriptor cache needs
    /// no INVALIDATE for it.
    Textures,
}

pub const GROUPS: usize = 10;

/// Room kept for each group's words, in group order. A group whose words
/// are longer than its room is written whole and not kept (the next draw
/// writes it again): the sizes cover what the writers can produce, with
/// margin, so that is not expected to happen.
const ROOM: [usize; GROUPS] = [
    64,   /* 3 x (1 + 16 + 1) */
    8,    /* 3 x 2 */
    96,   /* 3 x 16 x 2 */
    64,   /* 22 registers x 2 */
    8,    /* 2 x 2 */
    48,   /* 18 x 2 + 10, the alpha-to-coverage dither table */
    160,  /* 68 x 2 with seven more hardware targets, plus the W7/W9 tile-status words the tests below count */
    160,  /* about 80 */
    1408, /* 12 x 2 + 2 x 2 + the constant file (1280) in 256-dword pieces */
    528,  /* 2 + 32 slots x (7 x 2 + 2) */
];

/// Room for each group's key; 0: the group has none. Program's holds both
/// uniform blocks (at most the constant file, 1280 dwords) and 16 texture
/// bindings a stage; Textures' the two shaders, the two counts and 32
/// bindings of 14 words (`texture.rs` `textures_key`): 458.
const KEY_ROOM: [usize; GROUPS] = [0, 0, 0, 40, 0, 0, 112, 48, 1600, 464];

const fn offsets(room: [usize; GROUPS]) -> [usize; GROUPS] {
    let mut off = [0; GROUPS];
    let mut i = 1;
    while i < GROUPS {
        off[i] = off[i - 1] + room[i - 1];
        i += 1;
    }
    off
}

const OFF: [usize; GROUPS] = offsets(ROOM);
const KEPT_WORDS: usize = OFF[GROUPS - 1] + ROOM[GROUPS - 1];
const KEY_OFF: [usize; GROUPS] = offsets(KEY_ROOM);
const KEY_WORDS: usize = KEY_OFF[GROUPS - 1] + KEY_ROOM[GROUPS - 1];
/// The scratch a group is written into: larger than any group (the constant
/// file of a linked program is at most 1280 dwords, `shader.rs`
/// `constant_files_fit`).
const SCRATCH_WORDS: usize = 2048;
/// `len` of a group the stream holds nothing known of; `key_len` of a group
/// with no key kept.
const UNKNOWN: u16 = u16::MAX;

struct StateCache {
    /// Off: every group written at every draw.
    off: bool,
    /// A key hit writes the words anyway and checks them ([`set_verify`]).
    verify: bool,
    /// Each group's words as the stream holds them last, at `OFF[g]`.
    kept: [u32; KEPT_WORDS],
    /// Their counts; [`UNKNOWN`] for a group not to be compared.
    len: [u16; GROUPS],
    /// The key the kept words were written from, at `KEY_OFF[g]`.
    keys: [u32; KEY_WORDS],
    key_len: [u16; GROUPS],
    scratch: [u32; SCRATCH_WORDS],
    /// The key being built (Program's is the longest).
    key_scratch: [u32; KEY_ROOM[Group::Program as usize]],
    /// The texture descriptor each sampler slot was last given in the open
    /// stream ([`descriptor`]): its address (0: none) and its words.
    desc_gpu: [u64; DESC_SLOTS],
    desc_words: [[u32; DESC_WORDS]; DESC_SLOTS],
    /// Descriptors placed anew, and descriptors whose earlier copy was used.
    desc_placed: u32,
    desc_kept: u32,
    /// What each shader seen in the open stream reads of uniform buffers
    /// ([`ubo_reads`]), in the slot its code's address picks.
    ubo: [UboSlot; UBO_SLOTS],
    /// Constant tables searched, and answers taken from [`Self::ubo`].
    ubo_found: u32,
    ubo_kept: u32,
    /// Groups written into the stream, and groups skipped as equal (by
    /// their words or by their key).
    written: u32,
    skipped: u32,
}

static CACHE: Global<StateCache> = Global::new(StateCache {
    off: false,
    verify: cfg!(feature = "host-test"),
    kept: [0; KEPT_WORDS],
    len: [UNKNOWN; GROUPS],
    keys: [0; KEY_WORDS],
    key_len: [UNKNOWN; GROUPS],
    scratch: [0; SCRATCH_WORDS],
    key_scratch: [0; KEY_ROOM[Group::Program as usize]],
    desc_gpu: [0; DESC_SLOTS],
    desc_words: [[0; DESC_WORDS]; DESC_SLOTS],
    desc_placed: 0,
    desc_kept: 0,
    ubo: [NO_UBO_SLOT; UBO_SLOTS],
    ubo_found: 0,
    ubo_kept: 0,
    written: 0,
    skipped: 0,
});

fn cache() -> &'static mut StateCache {
    // SAFETY: single-threaded by contract; each function below takes it once.
    unsafe { CACHE.get() }
}

/// Forget every group: the next draw writes each of them. The descriptors
/// go too: the arena they are in is the stream's (a new stream starts it
/// again, and `Mark::restore` takes a draw's allocations back).
pub fn invalidate() {
    let c = cache();
    c.len = [UNKNOWN; GROUPS];
    c.key_len = [UNKNOWN; GROUPS];
    c.desc_gpu = [0; DESC_SLOTS];
    c.ubo = [NO_UBO_SLOT; UBO_SLOTS];
}

/// Skip equal groups (`true`, the default) or write every group at every
/// draw. Either way the groups are forgotten: a stream written with the skip
/// off holds words the cache never saw.
pub fn set_enabled(on: bool) {
    cache().off = !on;
    invalidate();
}

/// Check every key hit by writing the group anyway (on by default in a
/// `host-test` build, off in every other); a hit whose words differ from the
/// kept ones panics, naming the group: its key misses an input. A timing
/// run turns it off.
pub fn set_verify(on: bool) {
    cache().verify = on;
}

/// (groups written into a stream, groups skipped as equal to the stream's
/// last) since the last [`reset_counts`].
pub fn counts() -> (u32, u32) {
    let c = cache();
    (c.written, c.skipped)
}

pub fn reset_counts() {
    let c = cache();
    c.written = 0;
    c.skipped = 0;
    c.desc_placed = 0;
    c.desc_kept = 0;
    c.ubo_found = 0;
    c.ubo_kept = 0;
}

/// One kept answer of [`ubo_reads`].
#[derive(Clone, Copy)]
struct UboSlot {
    /// The shader's address (0: the slot holds nothing) and its code's.
    shader: usize,
    code: u64,
    reads: u8,
}

const NO_UBO_SLOT: UboSlot = UboSlot { shader: 0, code: 0, reads: 0 };
const UBO_SLOTS: usize = 32;

/// What `find` answers for the shader `sh` whose code is at `code`: searched
/// once a stream, then kept until [`invalidate`]. A slot holds one shader,
/// so two that share it are searched again in turn. With the skip off
/// nothing is kept; with [`set_verify`] on a kept answer is searched again
/// and checked.
pub(super) fn ubo_reads(sh: &ShcShader, code: u64, find: impl Fn(&ShcShader) -> u8) -> u8 {
    let c = cache();
    if c.off {
        return find(sh);
    }
    let shader = sh as *const ShcShader as usize;
    /* the top five bits of the product, whatever the code's alignment */
    let i = ((code as u32 >> 4).wrapping_mul(0x9e37_79b1) >> 27) as usize % UBO_SLOTS;
    let slot = &mut c.ubo[i];
    if slot.shader == shader && slot.code == code {
        c.ubo_kept = c.ubo_kept.wrapping_add(1);
        if c.verify && find(sh) != slot.reads {
            panic!("vivante state dedup: a shader's address and its code's name another constant table");
        }
        return slot.reads;
    }
    let reads = find(sh);
    *slot = UboSlot { shader, code, reads };
    c.ubo_found = c.ubo_found.wrapping_add(1);
    reads
}

/// (constant tables searched, answers taken from the kept ones) by
/// [`ubo_reads`] since the last [`reset_counts`].
pub fn ubo_counts() -> (u32, u32) {
    let c = cache();
    (c.ubo_found, c.ubo_kept)
}

/// (texture descriptors placed in the arena, descriptors whose copy the
/// stream already held was used) since the last [`reset_counts`].
pub fn descriptor_counts() -> (u32, u32) {
    let c = cache();
    (c.desc_placed, c.desc_kept)
}

/// The sampler slots a descriptor is kept for (`GC_HW_SAMPLER_SLOTS`).
const DESC_SLOTS: usize = super::texture::GC_HW_SAMPLER_SLOTS as usize;
const DESC_WORDS: usize = super::regs::GC_TEXDESC_BYTES / 4;

/// The GPU address of a texture descriptor with the words `words` for
/// sampler slot `slot`: the copy the open stream last placed for that slot
/// when its words are these, else `place`'s (a new copy in the frame arena;
/// None, no room: 0 is returned and nothing kept). The copy stays where it
/// is, unchanged, until the stream ends or a draw is taken back
/// ([`invalidate`]), which is what lets [`Group::Textures`] skip equal words.
/// With the skip off every descriptor is placed anew.
pub fn descriptor(slot: u32, words: &[u32; DESC_WORDS], place: impl FnOnce() -> Option<u64>) -> Option<u64> {
    let c = cache();
    let i = slot as usize;
    if !c.off && i < DESC_SLOTS && c.desc_gpu[i] != 0 && c.desc_words[i] == *words {
        c.desc_kept = c.desc_kept.wrapping_add(1);
        return Some(c.desc_gpu[i]);
    }
    let gpu = place()?;
    c.desc_placed = c.desc_placed.wrapping_add(1);
    if !c.off && i < DESC_SLOTS {
        c.desc_gpu[i] = gpu;
        c.desc_words[i] = *words;
    }
    Some(gpu)
}

/// Write group `g` into `w`, unless its words equal the ones the stream
/// holds last for it. `emit` writes the group into the stream it is given,
/// and is called once (twice only for a group larger than the scratch,
/// which no writer produces: then it writes straight into `w`); its result
/// is returned.
pub fn group<R>(w: &mut GcCmd, g: Group, emit: impl FnMut(&mut GcCmd) -> R) -> R {
    let c = cache();
    if c.off {
        let mut emit = emit;
        return emit(w);
    }
    words(c, w, g, emit)
}

fn words<R>(c: &mut StateCache, w: &mut GcCmd, g: Group, mut emit: impl FnMut(&mut GcCmd) -> R) -> R {
    let i = g as usize;
    let mut s = GcCmd { words: c.scratch.as_mut_ptr(), used: 0, cap: SCRATCH_WORDS as u32, overflow: false };
    let r = emit(&mut s);
    if s.overflow {
        c.len[i] = UNKNOWN;
        c.written = c.written.wrapping_add(1);
        return emit(w);
    }
    let n = s.used as usize;
    let new = &c.scratch[..n];
    let kept = &mut c.kept[OFF[i]..OFF[i] + ROOM[i]];
    if usize::from(c.len[i]) == n && kept[..n] == *new {
        c.skipped = c.skipped.wrapping_add(1);
        return r;
    }
    w.append(new);
    c.written = c.written.wrapping_add(1);
    if w.overflow || n > ROOM[i] {
        /* not in the stream (the draw is taken back: `Mark::restore`), or
         * too long to keep */
        c.len[i] = UNKNOWN;
    } else {
        kept[..n].copy_from_slice(new);
        c.len[i] = n as u16;
    }
    r
}

/// A group's key being listed: the inputs its writer reads, as words.
pub struct Key<'a> {
    buf: &'a mut [u32],
    n: usize,
    /// More words than the room: no key (the group is written).
    over: bool,
}

impl Key<'_> {
    pub fn u32(&mut self, v: u32) {
        match self.buf.get_mut(self.n) {
            Some(slot) => {
                *slot = v;
                self.n += 1;
            }
            None => self.over = true,
        }
    }

    /// `a.len()` words whose count the key's earlier words fix: no length
    /// word, one room check for all of them.
    pub fn array<const N: usize>(&mut self, a: &[u32; N]) {
        match self.buf.get_mut(self.n..).and_then(|b| b.first_chunk_mut::<N>()) {
            Some(dst) => {
                *dst = *a;
                self.n += N;
            }
            None => self.over = true,
        }
    }

    /// A slice, behind its length.
    pub fn words(&mut self, s: &[u32]) {
        self.u32(s.len() as u32);
        match self.buf.get_mut(self.n..self.n + s.len()) {
            Some(dst) => {
                dst.copy_from_slice(s);
                self.n += s.len();
            }
            None => self.over = true,
        }
    }
}

/// What [`group_keyed`] did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Keyed {
    /// The key equals the kept words' one: nothing was written, `emit` was
    /// not called (but with [`set_verify`] on).
    Hit,
    /// `emit` ran, with this result: the words went through [`group`].
    Ran(bool),
}

/// What [`look_up`] found for a group.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Found {
    /// The key equals the kept words' one: there is nothing to do.
    Same,
    /// As `Same`, with [`set_verify`] on: the words are to be made anyway,
    /// for [`write_found`] to check.
    Check,
    /// Another key, of this many words, or (None) no key: the words are to
    /// be made and written.
    New(Option<usize>),
}

/// The first half of [`group_keyed`], for a writer that has work to do
/// before its words exist (the texture descriptors, which go through
/// [`descriptor`]): is `g`'s key the one its kept words were written from?
/// Unless [`Found::Same`], the caller does that work and hands the answer to
/// [`write_found`], with no other group's look-up in between: a new key waits
/// in the scratch. `key` answers false for a draw it cannot list.
pub fn look_up(g: Group, key: impl FnOnce(&mut Key) -> bool) -> Found {
    let c = cache();
    if c.off {
        return Found::New(None);
    }
    let i = g as usize;
    let (ko, room) = (KEY_OFF[i], KEY_ROOM[i]);
    let mut k = Key { buf: &mut c.key_scratch[..room], n: 0, over: false };
    let keyed = key(&mut k) && !k.over;
    let n = k.n;
    if keyed && c.len[i] != UNKNOWN && usize::from(c.key_len[i]) == n && c.keys[ko..ko + n] == c.key_scratch[..n] {
        if c.verify {
            return Found::Check;
        }
        c.skipped = c.skipped.wrapping_add(1);
        return Found::Same;
    }
    Found::New(keyed.then_some(n))
}

/// The second half: `emit` writes the group's words, which go into the
/// stream and are kept with the key `found` holds ([`Found::New`]), or are
/// checked against the kept ones ([`Found::Check`]).
pub fn write_found(w: &mut GcCmd, g: Group, found: Found, mut emit: impl FnMut(&mut GcCmd) -> bool) -> Keyed {
    let c = cache();
    if c.off {
        return Keyed::Ran(emit(w));
    }
    let key = match found {
        Found::Same => return Keyed::Hit,
        Found::Check => {
            verify(c, g, emit);
            c.skipped = c.skipped.wrapping_add(1);
            return Keyed::Hit;
        }
        Found::New(key) => key,
    };
    let i = g as usize;
    let ko = KEY_OFF[i];
    let ok = words(c, w, g, emit);
    match key {
        Some(n) if ok && c.len[i] != UNKNOWN => {
            c.keys[ko..ko + n].copy_from_slice(&c.key_scratch[..n]);
            c.key_len[i] = n as u16;
        }
        _ => c.key_len[i] = UNKNOWN,
    }
    Keyed::Ran(ok)
}

/// [`group`] for a writer whose inputs `key` lists: when they equal the
/// ones the kept words were written from, neither the words nor the writer
/// run. `key` answers false for a draw it cannot list (the group is then
/// written and keeps no key), and `emit` false for a refused draw (its key
/// is not kept).
pub fn group_keyed(
    w: &mut GcCmd,
    g: Group,
    key: impl FnOnce(&mut Key) -> bool,
    emit: impl FnMut(&mut GcCmd) -> bool,
) -> Keyed {
    match look_up(g, key) {
        Found::Same => Keyed::Hit,
        found => write_found(w, g, found, emit),
    }
}

/// A key hit, checked: the writer's words must be the kept ones.
fn verify(c: &mut StateCache, g: Group, mut emit: impl FnMut(&mut GcCmd) -> bool) {
    let i = g as usize;
    let mut s = GcCmd { words: c.scratch.as_mut_ptr(), used: 0, cap: SCRATCH_WORDS as u32, overflow: false };
    let ok = emit(&mut s);
    let n = s.used as usize;
    let same = ok && !s.overflow && usize::from(c.len[i]) == n && c.kept[OFF[i]..OFF[i] + n] == c.scratch[..n];
    if !same {
        panic!("vivante state dedup: group {g:?}'s key is equal and its words are not: the key misses an input");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /* The headroom check gc-tiled-wire.md W7 asks for ("the PE ROOM of 128
     * words holds about 12 more words; check it in the test"): the PE
     * group's room must hold the words `emit_pe_state` writes today *and*
     * the tile-status words W7 to W9 add with the tiled render targets
     * (`gc_tiled_rt`), each programmed as its own one-register LOAD_STATE —
     * a header and a value, `cmd.rs` `state_words(1)` — the way Mesa
     * programs the TS registers (`etnaviv_emit.c:586-597`). A group longer
     * than its room is written whole and not kept ([`words`]), so room is
     * speed only, never a stream: when the headroom test trips, raise ROOM
     * (KEY_ROOM too, if the key grows) and no emitted word moves. */

    /// The tile-status registers W7 to W9 program on the draws the PE group
    /// covers, with their addresses ([`super::regs`], next to the
    /// `VIVS_TS_*` twins of `driver/src/vivante/hw/state_3d.xml.h`):
    ///
    /// ```text
    /// W7/W8, a 32-bit target's tiled shadow: its colour tile status and
    /// its fast colour clear —
    ///   GC_TS_COLOR_STATUS_BASE          0x1658   W7
    ///   GC_TS_COLOR_SURFACE_BASE         0x165c   W7
    ///   GC_TS_COLOR_CLEAR_VALUE          0x1660   W7
    ///   GC_TS_COLOR_CLEAR_VALUE_EXT      0x16bc   W7, the `_EXT` half (0)
    ///   GC_TS_COLOR_AUTO_DISABLE_COUNT   0x1674   W8
    /// W9, a PE-private super-tiled depth surface: the depth twins (no
    /// `TS_DEPTH_CLEAR_VALUE_EXT` exists for this part) —
    ///   GC_TS_DEPTH_STATUS_BASE          0x1664
    ///   GC_TS_DEPTH_SURFACE_BASE         0x1668
    ///   GC_TS_DEPTH_CLEAR_VALUE          0x166c
    ///   GC_TS_DEPTH_AUTO_DISABLE_COUNT   0x1670
    /// ```
    ///
    /// Three more names in those sections take no room: `PE_MEM_CONFIG` and
    /// `TS_MEM_CONFIG` (the colour and depth TS modes, the fast clear and
    /// auto-disable bits) are LOAD_STATEs `emit_pe_state` already writes —
    /// its last two — and W7 to W9 change their values only;
    /// `TS_FLUSH_CACHE` is written at every draw outside the groups
    /// (`backend.rs` `emit_flushes`), before any change of TS state, as
    /// Mesa orders it (`:294-297`); W9's in-place resolve is an RS kick.
    const TS_REGISTERS_W7_W9: [&str; 9] = [
        "GC_TS_COLOR_STATUS_BASE",
        "GC_TS_COLOR_SURFACE_BASE",
        "GC_TS_COLOR_CLEAR_VALUE",
        "GC_TS_COLOR_CLEAR_VALUE_EXT",
        "GC_TS_COLOR_AUTO_DISABLE_COUNT",
        "GC_TS_DEPTH_STATUS_BASE",
        "GC_TS_DEPTH_SURFACE_BASE",
        "GC_TS_DEPTH_CLEAR_VALUE",
        "GC_TS_DEPTH_AUTO_DISABLE_COUNT",
    ];

    /// Each of them as a one-register LOAD_STATE: header plus value.
    const TS_WORD_COST: usize = 2;

    /// `emit_pe_state`'s body as `backend.rs` writes it today: from its
    /// `fn` line to its column-0 `}` (no other column-0 brace lives
    /// inside it).
    fn pe_state_body() -> &'static str {
        let src = include_str!("backend.rs");
        let start = src
            .find("fn emit_pe_state(")
            .expect("no emit_pe_state in backend.rs: follow this test to the writer of the PE group");
        let body = &src[start..];
        let end = body.find("\n}").expect("emit_pe_state no longer ends at column 0: follow its end here");
        &body[..end + 2]
    }

    /// Lines of `s` whose code — every comment cut out, whole-line and
    /// inline, block comments carried across lines — contains `pat`. A
    /// call site starts on its own line (`c.state(` opening a call, its
    /// continuation lines calling nothing), so this counts LOAD_STATE
    /// sites, not arguments.
    fn code_sites(s: &str, pat: &str) -> usize {
        let mut n = 0;
        let mut block = false;
        for line in s.lines() {
            let mut t = line.trim_start();
            let mut found = false;
            loop {
                if block {
                    match t.find("*/") {
                        Some(i) => {
                            t = &t[i + 2..];
                            block = false;
                        }
                        None => break,
                    }
                }
                let line_c = t.find("//");
                let block_c = t.find("/*");
                match (line_c, block_c) {
                    (Some(i), Some(j)) if i < j => {
                        found |= t[..i].contains(pat);
                        break;
                    }
                    (Some(_i), Some(j)) => {
                        found |= t[..j].contains(pat);
                        t = &t[j + 2..];
                        block = true;
                    }
                    (Some(i), None) => {
                        found |= t[..i].contains(pat);
                        break;
                    }
                    (None, Some(j)) => {
                        found |= t[..j].contains(pat);
                        t = &t[j + 2..];
                        block = true;
                    }
                    (None, None) => {
                        found |= t.contains(pat);
                        break;
                    }
                }
            }
            n += usize::from(found);
        }
        n
    }

    /// Today's largest PE-group emit, in words: `emit_pe_state`'s
    /// one-register LOAD_STATEs (2 words apiece: `state_words(1)`), the
    /// sites inside its render-target loop written once per hardware target
    /// past the first (`hw_target_list`: up to eight, a 128-bit attachment
    /// taking two; the loop skips RT0). Today that is 26 single sites and
    /// six in the loop (the last two each target's constant blend colour):
    /// 26 + 7 x 6 = 68 LOAD_STATEs, 136 words (no draw past four targets
    /// arrives while RGBA32I/UI targets are refused).
    fn pe_words_today(body: &str) -> usize {
        let single = code_sites(body, "c.state(");
        let batched = code_sites(body, "c.state_multi(") + code_sites(body, "c.state_fixp(");
        let other = code_sites(body, "c.stall(")
            + code_sites(body, "c.word(")
            + code_sites(body, "c.pad(")
            + code_sites(body, "c.append(");
        assert_eq!(
            batched, 0,
            "emit_pe_state writes a batched LOAD_STATE: its payload words are not counted \
             here; count them and recount the PE room (Mesa programs the TS registers one by \
             one, so W7 to W9 should not batch them either)"
        );
        assert_eq!(other, 0, "emit_pe_state writes a stall, a pad or a plain word: the PE room must count it too");
        let l0 =
            body.find("for (rt, &ht)").expect("emit_pe_state's render-target loop renamed: follow this test to it");
        let l1 = l0
            + body[l0..]
                .find("\n    }")
                .expect("the render-target loop no longer ends at four spaces of indentation: follow it here");
        let in_loop = code_sites(&body[l0..l1], "c.state(");
        const TARGETS: usize = super::super::backend::GC_MAX_HW_TARGETS; /* `hw_target_list` (backend.rs) */
        2 * (single - in_loop + (TARGETS - 1) * in_loop)
    }

    /// The headroom W7 asks to check: today's largest PE emit plus the
    /// tile-status words W7/W9 have not wired yet. Wiring them moves a
    /// register from "to add" into today's emit and the sum stands; PE
    /// words beyond them raise it and trip this test, which is its point.
    /// Today: 136 + 9 x 2 = 154 against a room of 160 — ROOM stands.
    #[test]
    fn the_pe_room_holds_the_tiled_target_ts_words() {
        let body = pe_state_body();
        let today = pe_words_today(body);
        let (mut to_add, mut wired) = (0usize, 0usize);
        for name in TS_REGISTERS_W7_W9 {
            /* written today if its LOAD_STATE names it (`NAME,` on a code
             * line, so a comment naming it does not count) */
            if code_sites(body, &format!("{name},")) > 0 {
                wired += 1;
            } else {
                to_add += 1;
            }
        }
        let need = today + TS_WORD_COST * to_add;
        let room = ROOM[Group::Pe as usize];
        assert!(
            room >= need,
            "the PE group's room {room} cannot hold today's {today} words plus the {to_add} \
             tile-status registers of gc-tiled-wire.md W7/W9 not written yet ({} of {} are): \
             raise ROOM (and KEY_ROOM if pe_key grows) — the cache falls back to writing the \
             group whole on overflow, so no stream moves",
            wired,
            TS_REGISTERS_W7_W9.len(),
        );
        println!("dedup PE room: {today} words today, +{TS_WORD_COST} x {to_add} TS words = {need}, room {room}");
    }

    /// Today's PE key (`backend.rs` `pe_key`, as the room counts it): 20
    /// plain `u32`s (the early-Z inputs, the draw's flags, the depth func,
    /// the packed blend/stencil masks and refs, the target's w, h and
    /// pitch, `num_targets`, the two standing surfaces, the depth stride
    /// and address, the single-buffer bit), 2 `u64`s (the tiled-shadow
    /// pick, the target's GPU address), the four blend colours, the eight
    /// stencil functions, and the four target slots at a `u64` plus two
    /// `u32`s each: 20 + 4 + 4 + 8 + 16 = 52 words.
    const PE_KEY_WORDS_TODAY: usize = 52;

    /// What W7 and W9 key with the TS buffers ("pe_key keys `ts_gpu` and
    /// the valid bit", "pe_key keys the TS"): the shadow's TS buffer and
    /// the depth surface's, each an address (a `u64`: 2 words) and a flag.
    /// W8's clear value may enter the key as the clear colour (4 floats)
    /// too: 52 + 6 + 4 = 62 still stands in the room of 112.
    const PE_KEY_WORDS_W7_W9: usize = 2 * (2 + 1);

    /// The same headroom for the key: a key without room is dropped and the
    /// group is written ([`group_keyed`], [`Key`]), so raising KEY_ROOM
    /// moves no stream either.
    #[test]
    fn the_pe_key_room_holds_the_ts_key_words() {
        let room = KEY_ROOM[Group::Pe as usize];
        assert!(
            room >= PE_KEY_WORDS_TODAY + PE_KEY_WORDS_W7_W9,
            "the PE group's key room {room} cannot hold today's {PE_KEY_WORDS_TODAY} words \
             plus the {} W7/W9 key for the TS buffers: raise KEY_ROOM — a key that runs out \
             of room is dropped and the group written whole, so no stream moves",
            PE_KEY_WORDS_W7_W9,
        );
        println!(
            "dedup PE key room: {PE_KEY_WORDS_TODAY} words today, +{} for the TS buffers, room {room}",
            PE_KEY_WORDS_W7_W9
        );
    }
}
