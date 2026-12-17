// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Uniform-value variants (issue #29236): a child of `gl::draw`, in a
//! `gpu-powervr` build with the online compiler only.
//!
//! Mapbox's line vertex shader reads a mask from a uniform block and
//! branches on each of its bits; the mask is the same for a whole draw. The
//! program's vertex shader compiled with that word read as its value
//! (`shaderc::online::backend::uniform_variant`) loses the branches and the
//! block reads only the other side used (`dead_branch.rs`): on the host,
//! 428 groups run a vertex for mask 0 become 281.
//!
//! Which words: the compiler's `uniform_sensitivity`, asked once at the
//! program's first draw. Where a word's value comes from at each draw
//! ([`Src`]): the program's host-side uniform array, or one 4-byte read of
//! the range bound to the block (`program::vertex_block_word`).
//! No allocation, no lock.
//!
//! The variant also carries the draw's vertex-input key and the vertex half
//! of its sampler-state key, so it replaces the vertex-input variant
//! (`draw_vtx.rs`) for its draws. Its interface is the program's (the same
//! source, attribute map, uniforms, blocks and varyings): the fragment
//! shader and the uniform arrays the draw takes are the ones it takes
//! without the key.
//!
//! Bounds, so a program cannot compile without end:
//! - [`SLOTS`] variants per program;
//! - a value whose variant is not at least an eighth smaller than the
//!   program's own shader is kept as "no gain" ([`Variant::missing`]): the
//!   general shader, never compiled again;
//! - when every slot is taken, a new value takes the least recently used
//!   slot only if that one was not used for [`IDLE_DRAWS`] draws of the
//!   program; otherwise the draw takes the general shader. After
//!   [`MAX_REPLACED`] replacements the program keys no more.
//! - the compiler builds none that would take the last sixteenth of its
//!   keep region, and the application's compiles take the room of the
//!   least recently used ones back (`draw_room.rs`): a variant never makes
//!   the application's shader fail.
//!
//! A program whose vertex shader has no such word holds no block (a marker
//! pointer, [`NO_WORDS`]); one that has holds it from its first draw until
//! it goes (`invalidate_program_in`).

use super::*;

/// Uniform-value variants a program keeps: Streets' line program draws
/// with three masks.
const SLOTS: usize = 4;

/// Asks of the program (a draw; a glDrawElements whose arrays are keyed
/// asks twice, `draw_vtx::ready`) a slot must have gone unused for before a
/// new value takes it.
const IDLE_DRAWS: u32 = 64;

/// Slots taken over before the program stops keying (its values change too
/// often for a variant to pay back its compile).
const MAX_REPLACED: u8 = 8;

/// Where the draw reads a keyed word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Src {
    /// Not resolved: never keyed.
    None,
    /// Dword `dword` of the program's vertex uniform array.
    Array { dword: u16 },
    /// Byte `byte` of the range bound to the stage's block `block`; a bool
    /// member's word (any non-zero is true) keyed as the array holds it.
    Block { block: u8, byte: u32, boolean: bool },
}

/// One variant: the vertex shader compiled for (`lod`, `vtx`, `uni`), its
/// code uploaded once.
struct Variant {
    used: bool,
    lod: shaderc::LodKey,
    vtx: shaderc::VtxKey,
    /// Never `UniKey::NONE` in a used slot.
    uni: shaderc::UniKey,
    /// The key's draws take the general shader: the compile or the upload
    /// failed, or the variant saves too little.
    missing: bool,
    /// [`Block::clock`] at its last use.
    stamp: u32,
    /// [`super::variant_tick`] at its last use: its age among every
    /// program's variants, for [`super::room`].
    used_at: u32,
    vs: ShcShader,
    usc: OsalGpuMem,
}

/// A program's keyed words and variants, one `util::calloc` block.
struct Block {
    /// Words keyed, at most `shaderc::UNI_KEY_WORDS`.
    n: u8,
    dword: [u16; shaderc::UNI_KEY_WORDS],
    src: [Src; shaderc::UNI_KEY_WORDS],
    var: [Variant; SLOTS],
    /// Draws that asked for a variant: the variants' age.
    clock: u32,
    /// Slots taken over from another value.
    replaced: u8,
    /// [`MAX_REPLACED`] reached: the general shader for good.
    off: bool,
}

/// The address a program's pointer holds when its vertex shader keys no
/// word: asked, and nothing to keep.
static NO_WORDS: u8 = 0;

/// The uniform-value variants of one program: null until its first draw
/// asks, [`NO_WORDS`] when the answer was none. All-zero (null) is valid,
/// as `ProgGpu` requires.
pub(super) struct Variants(*mut Block);

/// Blocks taken and not yet given back, and variants compiled since the
/// library started, for the host tests.
static LIVE_BLOCKS: AtomicU32 = AtomicU32::new(0);
static COMPILED: AtomicU32 = AtomicU32::new(0);

/// `(blocks programs hold now, variants compiled since the start)`.
#[cfg(feature = "host-test")]
pub fn uniform_variant_counts() -> (u32, u32) {
    (LIVE_BLOCKS.load(Ordering::Relaxed), COMPILED.load(Ordering::Relaxed))
}

impl Variants {
    fn no_words() -> *mut Block {
        &NO_WORDS as *const u8 as *mut Block
    }

    /// The block, when the program keys a word.
    fn block(&mut self) -> Option<&mut Block> {
        if self.0 == Self::no_words() {
            return None;
        }
        // SAFETY: null, the marker (above), or the block `ask` allocated,
        // owned by this program's `ProgGpu` alone (single-threaded by
        // contract).
        unsafe { self.0.as_mut() }
    }

    /// Count the variants' code in the program's owner tally.
    pub(super) fn tally(&self, t: &mut crate::osal::OwnerTally) {
        if self.0 == Self::no_words() {
            return;
        }
        // SAFETY: as in `block`; read only.
        if let Some(b) = unsafe { self.0.as_ref() } {
            for v in &b.var {
                t.add(&v.usc);
            }
        }
    }

    /// The least recently used variant that holds a compiled shader, as
    /// (its [`super::variant_tick`] stamp, its slot); `None` when none does.
    /// A "no gain" or failed slot holds none.
    pub(super) fn oldest(&self, now: u32) -> Option<(u32, usize)> {
        if self.0 == Self::no_words() {
            return None;
        }
        // SAFETY: as in `block`; read only.
        let b = unsafe { self.0.as_ref() }?;
        b.var
            .iter()
            .enumerate()
            .filter(|(_, v)| v.used && !v.missing)
            .max_by_key(|(_, v)| now.wrapping_sub(v.used_at))
            .map(|(i, v)| (v.used_at, i))
    }

    /// Give variant `slot` back ([`super::room`]): the slot is free, not
    /// taken over ([`Block::replaced`] stays), and a later draw with its
    /// value compiles it again.
    pub(super) fn evict(&mut self, slot: usize) {
        if let Some(v) = self.block().and_then(|b| b.var.get_mut(slot)) {
            free_variant(v);
        }
    }

    /// Give everything back. The program asks again at its next draw.
    pub(super) fn free(&mut self) {
        if let Some(b) = self.block() {
            for v in b.var.iter_mut() {
                free_variant(v);
            }
            // SAFETY: the block `ask` allocated with util::calloc, freed
            // once (the pointer is cleared below).
            unsafe { util::free(self.0 as *mut c_void) };
            LIVE_BLOCKS.fetch_sub(1, Ordering::Relaxed);
        }
        self.0 = core::ptr::null_mut();
    }

    /// The block, asked of the compiler at the program's first draw: `None`
    /// when its vertex shader keys no word. The answer is asked once: a
    /// heap too full for the block is taken as "no word" too (the program
    /// draws with its own shader, as before), not asked again every draw.
    fn ask(&mut self, p: &GlProgram) -> Option<&mut Block> {
        if self.0.is_null() {
            let mut found = [0u16; shaderc::UNI_KEY_WORDS];
            let n = shaderc::online::backend::uniform_sensitivity(&p.rvs, &mut found);
            let mut dword = [0u16; shaderc::UNI_KEY_WORDS];
            let mut src = [Src::None; shaderc::UNI_KEY_WORDS];
            let mut kept = 0;
            for &d in &found[..n.min(shaderc::UNI_KEY_WORDS)] {
                if let Some(s) = resolve(&p.rvs, d) {
                    src[kept] = s;
                    dword[kept] = d;
                    kept += 1;
                }
            }
            let b = if kept == 0 {
                core::ptr::null_mut()
            } else {
                // SAFETY: calloc has no preconditions; all-zero is an empty
                // Block.
                unsafe { util::calloc(1, core::mem::size_of::<Block>()) as *mut Block }
            };
            if b.is_null() {
                self.0 = Self::no_words();
                return None;
            }
            LIVE_BLOCKS.fetch_add(1, Ordering::Relaxed);
            // SAFETY: just allocated, all-zero, ours alone.
            let blk = unsafe { &mut *b };
            blk.n = kept as u8;
            blk.dword = dword;
            blk.src = src;
            self.0 = b;
        }
        self.block()
    }
}

/// Where the draw reads dword `d` of `vs`'s flat uniform array: a block
/// member's byte in the bound range, or the array itself. `None` for a
/// dword no row holds, or a member dword that holds no value.
fn resolve(vs: &ShcShader, d: u16) -> Option<Src> {
    let rows = vs.uniform_table();
    let (r, row) = rows.iter().enumerate().find(|(_, u)| {
        u.dword_off != shaderc::SHC_UNIFORM_NO_BLOCK
            && u.dword_off <= d
            && u32::from(d) < u32::from(u.dword_off) + u32::from(u.dwords)
    })?;
    let t = shaderc::uniform_blocks(vs);
    for (k, blk) in t.blocks.iter().enumerate() {
        if let Some(m) = t.members_of(blk).iter().find(|m| usize::from(m.row) == r) {
            let byte = m.byte_of(row.dwords, u32::from(d - row.dword_off))?;
            let boolean = matches!(u32::from(m.gl_type), GL_BOOL | GL_BOOL_VEC2 | GL_BOOL_VEC3 | GL_BOOL_VEC4);
            return Some(Src::Block { block: k as u8, byte, boolean });
        }
    }
    Some(Src::Array { dword: d })
}

/// The draw's uniform key: each keyed word's value now. `None` when one
/// cannot be read (the draw takes the general shader).
fn draw_key(c: &GlContext, p: &GlProgram, program: GLuint, b: &Block) -> Option<shaderc::UniKey> {
    let mut key = shaderc::UniKey { n: b.n, dword: b.dword, ..shaderc::UniKey::NONE };
    for (v, s) in key.value.iter_mut().zip(&b.src[..usize::from(b.n)]) {
        *v = match *s {
            Src::None => return None,
            Src::Array { dword } => p.vs_block().get(usize::from(dword))?.to_bits(),
            Src::Block { block, byte, boolean } => {
                let w = super::super::program::vertex_block_word(c, program, block, byte)?;
                if boolean && w != 0 {
                    super::super::program::UNIFORM_TRUE
                } else {
                    w
                }
            }
        };
    }
    Some(key)
}

/// Logged once: a uniform-value variant could not be had.
static UNI_VARIANT_LOGGED: AtomicBool = AtomicBool::new(false);

/// Empty variant slot `v`: its upload freed, its shader released.
fn free_variant(v: &mut Variant) {
    if !v.used {
        return;
    }
    if !v.usc.impl_.is_null() {
        osal::gpu_free(&mut v.usc);
    }
    shaderc::release_shader(&v.vs);
    // SAFETY: every field of Variant is valid when all-zero.
    unsafe { core::ptr::write_bytes(v as *mut Variant, 0, 1) };
}

/// The slot for (`lod`, `vtx`, `uni`): found, or compiled into a free slot
/// or one idle for [`IDLE_DRAWS`]. `None`: the draw takes the general
/// shader (see the module's bounds).
fn variant_for(
    b: &mut Block,
    rvs: &ShcShader,
    lod: shaderc::LodKey,
    vtx: shaderc::VtxKey,
    uni: shaderc::UniKey,
) -> Option<usize> {
    b.clock = b.clock.wrapping_add(1);
    let now = b.clock;
    if let Some(i) = b.var.iter().position(|v| v.used && v.lod == lod && v.vtx == vtx && v.uni == uni) {
        b.var[i].stamp = now;
        b.var[i].used_at = super::variant_tick();
        return (!b.var[i].missing).then_some(i);
    }
    let slot = match b.var.iter().position(|v| !v.used) {
        Some(i) => i,
        None => {
            let i = (0..SLOTS).max_by_key(|&i| now.wrapping_sub(b.var[i].stamp)).unwrap_or(0);
            if now.wrapping_sub(b.var[i].stamp) < IDLE_DRAWS {
                return None;
            }
            b.replaced += 1;
            if b.replaced >= MAX_REPLACED {
                b.off = true;
            }
            i
        }
    };
    let v = &mut b.var[slot];
    free_variant(v);
    v.used = true;
    v.lod = lod;
    v.vtx = vtx;
    v.uni = uni;
    v.stamp = now;
    v.used_at = super::variant_tick();
    let mut log = [0 as core::ffi::c_char; 192];
    let fail = |v: &mut Variant, why: &str, log: &[core::ffi::c_char], rc: i32| -> Option<usize> {
        if rc != 0 && !UNI_VARIANT_LOGGED.swap(true, Ordering::Relaxed) {
            glog!(
                "yakogl: no uniform-value variant for {:?} ({}: {}); its draws take the general shader",
                v.uni,
                why,
                log_text(log)
            );
        }
        if rc == VARIANT_NO_ROOM {
            /* not a property of the key: the slot is free again */
            free_variant(v);
        } else {
            if !v.usc.impl_.is_null() {
                osal::gpu_free(&mut v.usc);
            }
            shaderc::release_shader(&v.vs);
            v.vs = ShcShader::ZERO;
            v.missing = true;
        }
        None
    };
    let note = compile_note::start();
    let rc = shaderc::online::backend::uniform_variant(rvs, lod, vtx, uni, &mut v.vs, &mut log);
    note.done(compile_note::Kind::Variant, "uniform-value", SHC_STAGE_VERTEX, rc);
    if rc != 0 {
        return fail(v, "the vertex shader does not compile", &log, rc);
    }
    COMPILED.fetch_add(1, Ordering::Relaxed);
    /* an eighth of the code at least, or the general shader serves */
    if u64::from(v.vs.usc_dw) * 8 > u64::from(rvs.usc_dw) * 7 {
        return fail(v, "no gain", &[0], 0);
    }
    if v.vs.usc_dw != 0 && !v.vs.usc.is_null() {
        let sh = v.vs;
        if osal::gpu_alloc(backend::heap_base(GLES_HEAP_SHADER), sh.usc_dw as usize * 4, OSAL_MEM_DATA, &mut v.usc) != 0
            || put(&mut v.usc, 0, dword_bytes(sh.usc_words())) != 0
        {
            return fail(v, "out of shader memory", &[0], -util::ENOMEM);
        }
    }
    Some(slot)
}

/// The draw's uniform-value variant, for its vertex-input key `vtx` and the
/// vertex half `lod` of its sampler-state key: its shader and the GPU
/// address of its code. `None`: the program keys no word, a word cannot be
/// read, or the variant cannot be had (see the module's bounds), and the
/// draw takes the shader it takes without one.
pub(super) fn for_draw(
    c: &GlContext,
    pg: &mut ProgGpu,
    p: &GlProgram,
    program: GLuint,
    lod: shaderc::LodKey,
    vtx: shaderc::VtxKey,
) -> Option<(*const ShcShader, u64)> {
    let b = pg.uni.ask(p)?;
    if b.off {
        return None;
    }
    let uni = draw_key(c, p, program, b)?;
    let i = variant_for(b, &p.rvs, lod, vtx, uni)?;
    let v = &b.var[i];
    Some((&v.vs, v.usc.gpu))
}
