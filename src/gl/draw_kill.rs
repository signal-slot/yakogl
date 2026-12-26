// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Discards that only uniforms decide (issue #31633): a child of
//! `gl::draw`, in a `gpu-powervr` build with the online compiler only.
//!
//! The PowerVR runs every object of a program whose fragment shader can
//! discard as PUNCH_THROUGH, which costs a map page's line draws about
//! 1.4 ms of TA time and 3 ms of 3D time a frame, for a discard behind a
//! uniform test those draws never pass. The compiler says which conditions
//! around a shader's discards only uniforms decide
//! (`shaderc::online::kill_guard`); each draw asks that plan with the
//! values its uniforms have now ([`fate`]):
//!
//! - no discard can be reached: the draw takes the fragment shader compiled
//!   without its discards (`shaderc::LodKey::no_kill`, a sampler-state
//!   variant like any other: kept per program in `lod_variant_for`'s slots,
//!   its blend variants in `fs_variant_for`'s), which the back end runs as
//!   a program that does not discard;
//! - every fragment is discarded: the draw is not recorded, as one that
//!   culls every primitive is not (`culls_everything`);
//! - anything else, a value the plan has no exact answer for included: the
//!   program's own shader, as before.
//!
//! The plan is asked of the compiler once, at the first draw of a program
//! whose fragment shader discards, and kept until the program is linked
//! again or goes (`invalidate_program_in`). The values are read from the
//! program's host-side uniform array at every draw, so glUniform needs no
//! hook: changed values are another answer at the next draw. No lock; one
//! small heap block for a program that has a plan, none for the others.
//!
//! Left to the program's own shader: a condition that reads a uniform
//! block's member (its value is in the bound buffer, not in the array), or
//! one of the rows the draw itself fills (`gl_DepthRange`, a sampler's
//! layer count).

use super::*;
use crate::shaderc::online::kill_guard::KillGuards;

pub(super) use crate::shaderc::online::kill_guard::Fate;

/// The address a program's pointer holds when its fragment shader has no
/// plan: asked, and nothing to keep.
static NO_PLAN: u8 = 0;

/// The plan of one program's discards: null until its first draw asks,
/// [`NO_PLAN`] when the answer was none. All-zero (null) is valid, as
/// `ProgGpu` requires.
pub(super) struct Plan(*mut KillGuards);

/// Draws that took the shader without its discards, and draws left out
/// because every fragment is discarded, since the library started; for the
/// host tests.
static NO_KILL_DRAWS: AtomicU32 = AtomicU32::new(0);
static NOTHING_DRAWS: AtomicU32 = AtomicU32::new(0);
/// Plans taken and not yet given back.
static LIVE_PLANS: AtomicU32 = AtomicU32::new(0);

/// `(draws that took the shader without its discards, draws left out
/// because every fragment is discarded, plans programs hold now)`.
#[cfg(feature = "host-test")]
pub fn discard_plan_counts() -> (u32, u32, u32) {
    (NO_KILL_DRAWS.load(Ordering::Relaxed), NOTHING_DRAWS.load(Ordering::Relaxed), LIVE_PLANS.load(Ordering::Relaxed))
}

impl Plan {
    fn no_plan() -> *mut KillGuards {
        &NO_PLAN as *const u8 as *mut KillGuards
    }

    /// Give the plan back. The program asks again at its next draw.
    pub(super) fn free(&mut self) {
        if !self.0.is_null() && self.0 != Self::no_plan() {
            // SAFETY: the block `ask` allocated with util::calloc, freed
            // once (the pointer is cleared below).
            unsafe { util::free(self.0 as *mut c_void) };
            LIVE_PLANS.fetch_sub(1, Ordering::Relaxed);
        }
        self.0 = core::ptr::null_mut();
    }

    /// The plan, asked of the compiler at the program's first draw: `None`
    /// when its fragment shader has none the draw can use. Asked once: a
    /// heap too full for the block is taken as "none" too (the program
    /// draws with its own shader, as before).
    fn ask(&mut self, p: &GlProgram) -> Option<&KillGuards> {
        if self.0.is_null() {
            let plan =
                shaderc::online::backend::kill_guards(&p.rfs).filter(|g| g.words().all(|d| array_word(&p.rfs, d)));
            let b = match plan {
                // SAFETY: calloc has no preconditions.
                Some(_) => unsafe { util::calloc(1, core::mem::size_of::<KillGuards>()) as *mut KillGuards },
                None => core::ptr::null_mut(),
            };
            match plan {
                Some(g) if !b.is_null() => {
                    // SAFETY: just allocated, of the plan's size and (the C
                    // heap's) alignment, ours alone.
                    unsafe { b.write(g) };
                    LIVE_PLANS.fetch_add(1, Ordering::Relaxed);
                    self.0 = b;
                }
                _ => self.0 = Self::no_plan(),
            }
        }
        if self.0 == Self::no_plan() {
            return None;
        }
        // SAFETY: the block written above, owned by this program's
        // `ProgGpu` alone (single-threaded by contract).
        unsafe { self.0.as_ref() }
    }
}

/// Is dword `d` of `fs`'s flat uniform array a word the application's
/// glUniform calls alone write, so that the array holds at the start of a
/// draw what the shader will read in it? Not a block member's (the bound
/// buffer holds its value), not a row the draw fills (`gl_DepthRange.*`,
/// `pvr_layers_*`), not a dword no row holds.
fn array_word(fs: &ShcShader, d: u16) -> bool {
    let rows = fs.uniform_table();
    let Some((r, _)) = rows.iter().enumerate().find(|(_, u)| {
        u.dword_off != shaderc::SHC_UNIFORM_NO_BLOCK
            && u.dword_off <= d
            && u32::from(d) < u32::from(u.dword_off) + u32::from(u.dwords)
    }) else {
        return false;
    };
    let name = shaderc::uniform_row_name(fs, r);
    if name.starts_with(b"gl_") || name.starts_with(b"pvr_layers_") {
        return false;
    }
    let t = shaderc::uniform_blocks(fs);
    !t.blocks.iter().any(|blk| t.members_of(blk).iter().any(|m| usize::from(m.row) == r))
}

/// What this draw of program `p` does about its fragment shader's
/// discards, for the uniform values the program has now.
/// [`Fate::Program`] for a shader that does not discard or has no plan.
pub(super) fn fate(pg: &mut ProgGpu, p: &GlProgram) -> Fate {
    if p.rfs.uses_discard == 0 {
        return Fate::Program;
    }
    let Some(g) = pg.kill.ask(p) else {
        return Fate::Program;
    };
    let block = p.fs_block();
    g.decide(|d| block.get(usize::from(d)).map(|f| f.to_bits()))
}

/// Does every fragment of a draw with program `program` discard
/// ([`Fate::Nothing`])? Such a draw changes no colour, depth or stencil
/// value and passes no sample (ES 2.0 3.8: a discarded fragment goes no
/// further), so there is nothing to record.
pub(super) fn discards_everything(pgs: &mut [ProgGpu; MAX_PROGRAMS], group: u8, program: GLuint) -> bool {
    let i = obj_index(program);
    if i >= MAX_PROGRAMS {
        return false;
    }
    let p = &context::objects(group).programs[i];
    let nothing = fate(&mut pgs[i], p) == Fate::Nothing;
    if nothing {
        NOTHING_DRAWS.fetch_add(1, Ordering::Relaxed);
    }
    nothing
}

/// Does this draw take its fragment shader without the discards
/// ([`Fate::NoKill`], `shaderc::LodKey::no_kill`)? Not when the draw's
/// sample state kills samples (`sample_state_kills`): the shader's own
/// epilogue applies the sample mask and alpha to coverage, and the variant
/// has none.
pub(super) fn no_kill(pg: &mut ProgGpu, p: &GlProgram, d: &GlesDraw) -> bool {
    let take = !sample_state_kills(d) && fate(pg, p) == Fate::NoKill;
    if take {
        NO_KILL_DRAWS.fetch_add(1, Ordering::Relaxed);
    }
    take
}
