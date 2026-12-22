// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! High-water use of the static tables, for sizing them from a real run.
//!
//! The object tables are static arrays (`context::MAX_*`), several MB of
//! `.bss` together. An application on a small board runs once, reads
//! [`yakogl_high_water`] at the end and sees how much of each table it used.
//!
//! Each table has a count of the slots in use, kept where the table takes a
//! slot ([`took`]) and gives one back ([`gave`]), and zeroed where the table
//! itself is zeroed ([`emptied`]). The high-water is the largest count seen.
//! A table exists once per owner: per share group for buffers, textures,
//! shaders, programs and renderbuffers, per context for the others. The
//! high-water of a table is the largest count of ONE owner, because that is
//! what the array has to hold; two groups with 10 textures each read 10.
//!
//! A slot in use is a name the application holds, or an object that lost its
//! name and lives on because another object still uses it (a deleted texture
//! a framebuffer holds, a deleted shader a program holds).
//!
//! The counts are Rust-only statics beside the tables, so the `#[repr(C)]`
//! structs that the C suite reads do not change.

use super::buffer_table::MAX_BUFFER_NAMES;
use super::context::{
    MAX_BUFFERS, MAX_CONTEXTS, MAX_FRAMEBUFFERS, MAX_PROGRAMS, MAX_RENDERBUFFERS, MAX_SHADERS, MAX_SHARE_GROUPS,
    MAX_TEXTURES, MAX_VAOS,
};
use super::es3::{MAX_QUERIES, MAX_SAMPLERS, MAX_SYNCS};
use super::tf::MAX_FEEDBACKS;
use super::vao::MAX_VERTEX_ARRAYS;
use crate::util::Global;
use core::ffi::{c_char, c_uint, CStr};

/// The tables that are counted. The value is the row of [`yakogl_high_water`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Table {
    /// The context pool (`context::POOL`). One owner.
    Contexts,
    /// The share groups (`context::GROUPS`). One owner.
    Groups,
    /// Per share group: `GlObjects::buffers`, then the heap records.
    Buffers,
    /// Per share group: the names of `GlObjects::textures`.
    Textures,
    /// Per share group.
    Shaders,
    /// Per share group.
    Programs,
    /// Per share group.
    Renderbuffers,
    /// Per context.
    Framebuffers,
    /// Per context: `GlContext::vaos`, then the heap records.
    VertexArrays,
    /// Per context (ES 3.0).
    Queries,
    /// Per context (ES 3.0).
    Samplers,
    /// Per context (ES 3.0): transform feedback objects.
    Feedbacks,
    /// One table for the library (ES 3.0 sync objects).
    Syncs,
}

const TABLES: usize = Table::Syncs as usize + 1;

/// A row of the C entry: its name and the length of its static table.
struct Row {
    name: &'static CStr,
    capacity: usize,
}

/// Indexed by `Table as usize`. `capacity` is the static table's length, the
/// number a build changes to make the table smaller.
const ROWS: [Row; TABLES] = [
    Row { name: c"contexts", capacity: MAX_CONTEXTS },
    Row { name: c"share groups", capacity: MAX_SHARE_GROUPS },
    Row { name: c"buffers", capacity: MAX_BUFFERS },
    Row { name: c"textures", capacity: MAX_TEXTURES },
    Row { name: c"shaders", capacity: MAX_SHADERS },
    Row { name: c"programs", capacity: MAX_PROGRAMS },
    Row { name: c"renderbuffers", capacity: MAX_RENDERBUFFERS },
    Row { name: c"framebuffers", capacity: MAX_FRAMEBUFFERS },
    Row { name: c"vertex arrays", capacity: MAX_VAOS },
    Row { name: c"queries", capacity: MAX_QUERIES },
    Row { name: c"samplers", capacity: MAX_SAMPLERS },
    Row { name: c"transform feedbacks", capacity: MAX_FEEDBACKS },
    Row { name: c"syncs", capacity: MAX_SYNCS },
];

/* The two tables that go on in heap records past their static array: a
 * high-water above the row's capacity is possible for them and only them. */
const _: () = assert!(MAX_BUFFERS < MAX_BUFFER_NAMES && MAX_VAOS < MAX_VERTEX_ARRAYS);

/// The row after the tables: the shader compiler's scratch arena, in bytes.
#[cfg(feature = "shaderc-online")]
const SCRATCH_ROW: usize = TABLES;

struct Counts {
    /// Slots in use now, per table and owner (a group, a context slot, or 0
    /// for a table that exists once). A row is as long as the context pool:
    /// there are no more groups than contexts (`MAX_SHARE_GROUPS`).
    live: [[u32; MAX_CONTEXTS]; TABLES],
    /// The largest `live` any one owner of the table has had.
    peak: [u32; TABLES],
}

static COUNTS: Global<Counts> = Global::zeroed();

fn counts() -> &'static mut Counts {
    // SAFETY: single-threaded by contract (util::Global); no caller keeps
    // the reference across a call to this module.
    unsafe { COUNTS.get() }
}

/// Table `t` of `owner` took a free slot.
#[inline]
pub(super) fn took(t: Table, owner: u8) {
    let c = counts();
    let live = &mut c.live[t as usize][owner as usize % MAX_CONTEXTS];
    *live += 1;
    if *live > c.peak[t as usize] {
        c.peak[t as usize] = *live;
    }
}

/// Table `t` of `owner` gave a used slot back.
#[inline]
pub(super) fn gave(t: Table, owner: u8) {
    let live = &mut counts().live[t as usize][owner as usize % MAX_CONTEXTS];
    *live = live.saturating_sub(1);
}

/// Table `t` of `owner` was zeroed: a new share group or context starts in
/// the slot. The high-water stays.
pub(super) fn emptied(t: Table, owner: u8) {
    counts().live[t as usize][owner as usize % MAX_CONTEXTS] = 0;
}

/// The slots of table `t` one owner has in use now.
pub fn live(t: Table, owner: u8) -> usize {
    counts().live[t as usize][owner as usize % MAX_CONTEXTS] as usize
}

/// Unit tests: nothing in use, no high-water (process-global;
/// `context::reset_for_tests` calls this with the pools it empties).
#[cfg(any(test, feature = "testutil"))]
pub(crate) fn reset_for_tests() {
    *counts() = Counts { live: [[0; MAX_CONTEXTS]; TABLES], peak: [0; TABLES] };
}

/// DIAGNOSTIC entry, not API: row `row` of the high-water report, for an
/// application that sizes the static tables from a real run. Returns the
/// row's name (a static string), or null when `row` is past the last row,
/// so a caller prints every row with one loop from 0 and needs no list of
/// them. `peak` and `capacity` are written for a row that exists; either may
/// be null.
///
/// The object rows ("contexts", "share groups", "buffers", "textures",
/// "shaders", "programs", "renderbuffers", "framebuffers", "vertex arrays",
/// "queries", "samplers", "transform feedbacks", "syncs"):
///
/// - `peak`: the most slots of the table in use at once since the library
///   started. A table exists once per share group (buffers, textures,
///   shaders, programs, renderbuffers) or once per context (framebuffers,
///   vertex arrays, queries, samplers, transform feedbacks); the number is
///   the largest count of ONE group or context, not a sum over them.
///   Contexts, share groups and syncs have one table each. A slot in use is
///   a name the application holds, or a deleted object another object still
///   uses.
/// - `capacity`: the length of the static table, `MAX_*` of gl/context.rs
///   (`MAX_SHARE_GROUPS` for the share groups). Slot 0 of an object table is
///   never an object, so `peak` reaches `capacity - 1` at most; contexts,
///   share groups and syncs use every slot. Buffers and vertex arrays go on
///   in heap records past their static table, so their `peak` can pass
///   `capacity`; the default object of a kind (name 0) is not counted.
///
/// The last row, "shader compiler scratch bytes", exists only in a build
/// with the online compiler (cargo feature shaderc-online): `peak` is the
/// most scratch one compile has used, `capacity` the scratch region's size
/// (the lent one, else the build's own; 0 before an image lent one).
///
/// Like `shc_online_keep_stats`, it is in the static archive only.
///
/// # Safety
/// Each pointer is null or valid for one `size_t` write.
#[no_mangle]
pub unsafe extern "C" fn yakogl_high_water(row: c_uint, peak: *mut usize, capacity: *mut usize) -> *const c_char {
    let row = row as usize;
    let (name, high, cap) = match ROWS.get(row) {
        Some(r) => (r.name, counts().peak[row] as usize, r.capacity),
        #[cfg(feature = "shaderc-online")]
        None if row == SCRATCH_ROW => {
            use crate::shaderc::online::store;
            (c"shader compiler scratch bytes", store::scratch_peak(), store::scratch_size())
        }
        None => return core::ptr::null(),
    };
    // SAFETY: the caller's contract: null or valid for one write.
    unsafe {
        if !peak.is_null() {
            peak.write(high);
        }
        if !capacity.is_null() {
            capacity.write(cap);
        }
    }
    name.as_ptr()
}

/// The counts are the mirror of the tables: for every live context and share
/// group, each count is the number of used slots of its table. `TestGl`
/// checks this when a test ends, so a new path that takes or frees a slot
/// without counting it fails the tests that reach it.
#[cfg(any(test, feature = "testutil"))]
pub(crate) fn assert_counts_mirror_the_tables() {
    use super::context;
    let used = |n: usize| n as u32;
    let c = counts();
    let (mut contexts, mut groups) = (0, 0);
    for i in 0..MAX_CONTEXTS as u8 {
        if context::group_is_held(i) {
            groups += 1;
            let o = context::objects(i);
            let want = [
                (Table::Buffers, used(super::buffer_table::live_slots(i).count())),
                (Table::Textures, used(o.textures[1..MAX_TEXTURES].iter().filter(|t| t.used).count())),
                (Table::Shaders, used(o.shaders[1..].iter().filter(|s| s.used).count())),
                (Table::Programs, used(o.programs[1..].iter().filter(|p| p.used).count())),
                (Table::Renderbuffers, used(o.renderbuffers[1..].iter().filter(|r| r.used).count())),
            ];
            for (t, n) in want {
                assert_eq!(c.live[t as usize][i as usize], n, "high-water count of {t:?}, share group {i}");
            }
        }
        if let Some(ctx) = context::pool_context(i) {
            contexts += 1;
            let want = [
                (Table::Framebuffers, used(ctx.framebuffers[1..].iter().filter(|f| f.used).count())),
                (Table::VertexArrays, used(super::vao::names_in_use(ctx))),
                (Table::Queries, used(super::es3::queries_in_use(i))),
                (Table::Feedbacks, used(super::tf::feedbacks_in_use(i))),
            ];
            for (t, n) in want {
                assert_eq!(c.live[t as usize][i as usize], n, "high-water count of {t:?}, context {i}");
            }
        }
        /* the sampler pool of a context slot is not emptied when a context
         * takes the slot, so its count holds for every slot */
        let samplers = used(super::es3::samplers_in_use(i));
        assert_eq!(c.live[Table::Samplers as usize][i as usize], samplers, "high-water count of samplers, slot {i}");
    }
    assert_eq!(c.live[Table::Contexts as usize][0], contexts, "high-water count of contexts");
    assert_eq!(c.live[Table::Groups as usize][0], groups, "high-water count of share groups");
    assert_eq!(c.live[Table::Syncs as usize][0], used(super::es3::syncs_in_use()), "high-water count of syncs");
    for t in 0..TABLES {
        let most = c.live[t].iter().copied().max().unwrap_or(0);
        assert!(c.peak[t] >= most, "the high-water of row {t} is below a count in use");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::GLES_SURF_RGBA8888;
    use crate::gl::buffer::{glBindBuffer, glDeleteBuffers, glGenBuffers};
    use crate::gl::consts::*;
    use crate::gl::context;
    use crate::gl::framebuffer::{
        glBindFramebuffer, glBindRenderbuffer, glDeleteFramebuffers, glDeleteRenderbuffers, glFramebufferTexture2D,
        glGenFramebuffers, glGenRenderbuffers,
    };
    use crate::gl::program::{glCreateProgram, glDeleteProgram};
    use crate::gl::shader::{glCreateShader, glDeleteShader};
    use crate::gl::texture::{glBindTexture, glDeleteTextures, glGenTextures, glTexImage2D};
    use crate::gl::types::*;
    use crate::gl::vao::{glDeleteVertexArraysOES, glGenVertexArraysOES};
    use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
    use crate::testutil::TestGl;

    /// Row `row` of the C entry: its name, high-water and capacity.
    fn row(row: usize) -> Option<(&'static str, usize, usize)> {
        let (mut peak, mut capacity) = (usize::MAX, usize::MAX);
        // SAFETY: two valid out pointers; a returned name is a static C string.
        let name = unsafe { yakogl_high_water(row as c_uint, &mut peak, &mut capacity) };
        if name.is_null() {
            assert_eq!((peak, capacity), (usize::MAX, usize::MAX), "a row that does not exist writes nothing");
            return None;
        }
        // SAFETY: as above.
        Some((unsafe { CStr::from_ptr(name) }.to_str().unwrap(), peak, capacity))
    }

    /// What the C entry answers for table `t`: (high-water, capacity).
    fn c_row(t: Table) -> (usize, usize) {
        let (name, peak, capacity) = row(t as usize).expect("every table has a row");
        assert_eq!(name, ROWS[t as usize].name.to_str().unwrap());
        (peak, capacity)
    }

    fn gen(f: unsafe extern "C" fn(GLsizei, *mut GLuint), n: usize) -> Vec<GLuint> {
        let mut names = vec![0; n];
        // SAFETY: room for `n` names.
        unsafe { f(n as GLsizei, names.as_mut_ptr()) };
        assert!(names.iter().all(|&h| h != 0));
        names
    }

    fn delete(f: unsafe extern "C" fn(GLsizei, *const GLuint), names: &[GLuint]) {
        // SAFETY: `names` holds that many names.
        unsafe { f(names.len() as GLsizei, names.as_ptr()) };
    }

    /// Create, delete some, create fewer: the high-water stays at the most
    /// that lived at once, and the capacity is the table's constant.
    #[test]
    fn the_high_water_is_the_most_at_once_and_survives_deletes() {
        let gl = TestGl::new(8, 8);
        let textures = gen(glGenTextures, 7);
        let buffers = gen(glGenBuffers, 5);
        let renderbuffers = gen(glGenRenderbuffers, 3);
        // SAFETY: plain GL calls.
        let programs: Vec<GLuint> = (0..4).map(|_| unsafe { glCreateProgram() }).collect();
        assert_eq!(c_row(Table::Textures), (7, MAX_TEXTURES));
        assert_eq!(c_row(Table::Buffers), (5, MAX_BUFFERS));
        assert_eq!(c_row(Table::Renderbuffers), (3, MAX_RENDERBUFFERS));
        assert_eq!(c_row(Table::Programs), (4, MAX_PROGRAMS));

        delete(glDeleteTextures, &textures[..5]);
        delete(glDeleteBuffers, &buffers);
        delete(glDeleteRenderbuffers, &renderbuffers[..1]);
        for &p in &programs[1..] {
            // SAFETY: plain GL calls.
            unsafe { glDeleteProgram(p) };
        }
        assert_eq!(live(Table::Textures, gl.ctx().group), 2);
        assert_eq!(live(Table::Buffers, gl.ctx().group), 0);
        assert_eq!(live(Table::Renderbuffers, gl.ctx().group), 2);
        assert_eq!(live(Table::Programs, gl.ctx().group), 1);

        /* fewer again: 2 + 3 textures, 2 buffers, 1 + 2 programs */
        let _ = (gen(glGenTextures, 3), gen(glGenBuffers, 2));
        // SAFETY: plain GL calls.
        let _ = unsafe { (glCreateProgram(), glCreateProgram()) };
        assert_eq!(c_row(Table::Textures), (7, MAX_TEXTURES));
        assert_eq!(c_row(Table::Buffers), (5, MAX_BUFFERS));
        assert_eq!(c_row(Table::Renderbuffers), (3, MAX_RENDERBUFFERS));
        assert_eq!(c_row(Table::Programs), (4, MAX_PROGRAMS));

        /* more than ever before moves it */
        let _ = gen(glGenTextures, 4);
        assert_eq!(c_row(Table::Textures), (9, MAX_TEXTURES));
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_counts_mirror_the_tables();
    }

    /// The other tables: shaders, framebuffers and vertex arrays, and the
    /// contexts and share groups themselves.
    #[test]
    fn shaders_framebuffers_vertex_arrays_contexts_and_groups_are_counted() {
        let gl = TestGl::new(8, 8);
        // SAFETY: plain GL calls.
        let shaders: Vec<GLuint> = (0..3).map(|_| unsafe { glCreateShader(GL_VERTEX_SHADER) }).collect();
        let framebuffers = gen(glGenFramebuffers, 6);
        let arrays = gen(glGenVertexArraysOES, 2);
        // SAFETY: plain GL calls.
        unsafe { glDeleteShader(shaders[0]) };
        delete(glDeleteFramebuffers, &framebuffers[2..]);
        delete(glDeleteVertexArraysOES, &arrays);
        let _ = (gen(glGenFramebuffers, 1), gen(glGenVertexArraysOES, 1));
        assert_eq!(c_row(Table::Shaders), (3, MAX_SHADERS));
        assert_eq!(c_row(Table::Framebuffers), (6, MAX_FRAMEBUFFERS));
        assert_eq!(c_row(Table::VertexArrays), (2, MAX_VAOS));
        assert_eq!(live(Table::Framebuffers, gl.ctx().index), 3);
        assert_eq!(c_row(Table::Contexts), (1, MAX_CONTEXTS));
        assert_eq!(c_row(Table::Groups), (1, MAX_SHARE_GROUPS));
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// Two contexts in one share group use one group slot, and their shared
    /// tables are one table. A context of its own group takes a second
    /// slot, and its textures are not added to the first group's.
    #[test]
    fn two_contexts_of_one_share_group_use_one_group_slot() {
        let gl = TestGl::new(8, 8);
        let first = gl.ctx() as *mut context::GlContext;
        let group = gl.ctx().group;
        let _ = gen(glGenTextures, 4);
        let mut surface = OsalGpuMem::ZERO;
        assert_eq!(osal::gpu_alloc(context::heap_data(), 64, OSAL_MEM_DATA, &mut surface), 0);
        // SAFETY: the first context is live; each new one is destroyed here.
        unsafe {
            let shared = context::gl_context_create_for_surface(&mut surface, 4, 4, GLES_SURF_RGBA8888, 1, group);
            assert!(!shared.is_null());
            assert_eq!((*shared).group, group);
            let _ = gen(glGenTextures, 2);
            assert_eq!(c_row(Table::Contexts), (2, MAX_CONTEXTS));
            assert_eq!(c_row(Table::Groups), (1, MAX_SHARE_GROUPS), "two contexts, one group slot");
            assert_eq!(c_row(Table::Textures), (6, MAX_TEXTURES), "one table for both contexts");
            assert_counts_mirror_the_tables();
            context::gl_context_destroy(shared);

            let own = context::gl_context_create(4, 4);
            assert!(!own.is_null());
            assert_ne!((*own).group, group);
            let _ = gen(glGenTextures, 5);
            assert_eq!(c_row(Table::Groups), (2, MAX_SHARE_GROUPS));
            assert_eq!(c_row(Table::Textures), (6, MAX_TEXTURES), "the largest group, not the sum");
            assert_counts_mirror_the_tables();
            context::gl_context_destroy(own);
            context::gl_context_set_current(first);
        }
        osal::gpu_free(&mut surface);
        assert_eq!((live(Table::Contexts, 0), live(Table::Groups, 0)), (1, 1));
        assert_eq!(c_row(Table::Contexts), (2, MAX_CONTEXTS));
        assert_eq!(c_row(Table::Groups), (2, MAX_SHARE_GROUPS));
    }

    /// An object that lost its name but lives on holds its slot: a deleted
    /// texture a framebuffer still has attached. A name bound without
    /// glGen* (names.rs) is counted once, however often it is bound.
    #[test]
    fn an_orphan_and_a_name_bound_without_gen_hold_one_slot_each() {
        let gl = TestGl::new(8, 8);
        let (fb, other) = (gen(glGenFramebuffers, 1)[0], gen(glGenFramebuffers, 1)[0]);
        let tex = gen(glGenTextures, 1)[0];
        let texel = [0u8; 16];
        let group = gl.ctx().group;
        // SAFETY: plain GL calls; `texel` holds a 2x2 RGBA image.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, texel.as_ptr().cast());
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
            glBindFramebuffer(GL_FRAMEBUFFER, other);
            glDeleteTextures(1, &tex);
            assert_eq!(live(Table::Textures, group), 1, "the framebuffer still holds the image");
            glDeleteFramebuffers(1, &fb);
            assert_eq!(live(Table::Textures, group), 0, "the last holder went");

            for _ in 0..3 {
                glBindBuffer(GL_ARRAY_BUFFER, 0xdead_beef);
                glBindRenderbuffer(GL_RENDERBUFFER, 40);
                glBindBuffer(GL_ARRAY_BUFFER, 0);
            }
        }
        assert_eq!((live(Table::Buffers, group), live(Table::Renderbuffers, group)), (1, 1));
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_counts_mirror_the_tables();
    }

    /// The rows end with null, a null pointer is not written, and the
    /// compiler's scratch row is there exactly when the compiler is.
    #[test]
    fn the_rows_end_with_null_and_the_scratch_row_needs_the_compiler() {
        let _gl = TestGl::new(8, 8);
        let names: Vec<&str> = (0..).map_while(row).map(|(name, _, _)| name).collect();
        assert_eq!(names[..TABLES], ROWS.each_ref().map(|r| r.name.to_str().unwrap()));
        #[cfg(feature = "shaderc-online")]
        {
            use crate::shaderc::online::store;
            assert_eq!(names[TABLES..], ["shader compiler scratch bytes"]);
            let (_, peak, capacity) = row(SCRATCH_ROW).unwrap();
            assert_eq!((peak, capacity), (store::scratch_peak(), store::scratch_size()));
            assert!(capacity >= store::MIN_SCRATCH_BYTES);
        }
        #[cfg(not(feature = "shaderc-online"))]
        assert_eq!(names.len(), TABLES);
        assert!(row(names.len() + 7).is_none());
        // SAFETY: null pointers are allowed.
        assert!(!unsafe { yakogl_high_water(0, core::ptr::null_mut(), core::ptr::null_mut()) }.is_null());
    }
}
