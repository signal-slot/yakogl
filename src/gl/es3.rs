// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The OpenGL ES 3.0 entry points this library does not implement elsewhere
//! (`gl_es3.c`).
//!
//! Every function an application can link against has to exist. A conformance
//! run resolves all 246 ES 3.0 entry points up front and calls them without
//! asking whether they are there: dEQP's own state reset between test cases
//! walks queries, transform feedback, samplers and the indexed buffer
//! bindings, so one missing symbol is a jump through a null pointer before the
//! first case has finished, and nothing at all gets measured.
//!
//! What is here, therefore, is the API surface, and it is deliberately honest
//! about the difference between the two kinds of entry point:
//!
//!  - Calls that this library can answer correctly are answered here:
//!    glClearBuffer*, glGetUniformuiv, the program-binary calls (their
//!    error checks here, the binaries in `program_binary`; a `report-es2`
//!    build has no binary formats and refuses them), and object-name
//!    management for queries, samplers and transform feedback objects, which
//!    is pure bookkeeping and behaves exactly as the specification describes.
//!    (glCopyBufferSubData and glGetBufferPointerv live in [`super::buffer`],
//!    the 64-bit and indexed state queries in [`super::state`]: they need
//!    those modules' own helpers.)
//!
//!  - Calls that need a feature the backend does not model - occlusion
//!    counting, transform feedback capture, sampler objects overriding a
//!    texture's own parameters at draw time, uniform blocks - set
//!    GL_INVALID_OPERATION rather than quietly succeeding. A test that fails
//!    loudly is a measurement; one that passes because the driver returned a
//!    plausible zero is a lie, and it would hide the feature for as long as
//!    nobody read the source.
//!
//! The object pools live here rather than in `GlContext` because nothing
//! outside this module looks at them yet; they are per-context arrays keyed on
//! `GlContext::index`, the way [`super::state`] keeps its hints. Sampler
//! objects are the exception: ES 3.0 (appendix D) shares them in a share group,
//! so their pool is keyed on `GlContext::group`, as the group's textures are,
//! and only the binding of each texture unit is the context's. A share group's
//! too are the sync objects, which stay in one table for the library: each
//! slot records the group that made it.
#![allow(non_snake_case)]

use super::consts::*;
use super::context::{self, gl_trace, GlContext, CAP_COMBINED_TEXTURE_UNITS, MAX_CONTEXTS, MAX_SHARE_GROUPS};
use super::draw;
use super::framebuffer::{self, ColorKind};
use super::high_water::{self, Table};
use super::types::*;
use crate::backend;
use crate::util::{self, Global};

pub(super) const MAX_QUERIES: usize = 32;
pub(super) const MAX_SAMPLERS: usize = 32;

/// A name handed out by glGen* is not an object until its first bind (ES 3.0
/// 6.1.10), which is what glIs* reports; `used` is the name, `bound` the
/// object. `held`: the name was deleted while its query was active; the
/// object keeps the slot until the query ends (ES 3.0.6 2.14).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Es3Name {
    used: bool,
    bound: bool,
    held: bool,
}

impl Es3Name {
    const FREE: Es3Name = Es3Name { used: false, bound: false, held: false };
    const HELD: Es3Name = Es3Name { used: false, bound: false, held: true };
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Es3Sampler {
    /// The application holds the name: glGenSamplers gave it out and no
    /// glDeleteSamplers took it back.
    named: bool,
    /// The contexts of the group that have the object bound to a unit or more.
    /// A deleted sampler another context still has bound lives on without its
    /// name until the last of them lets go (ES 3.0 D.1.2).
    holders: u8,
    min_filter: GLenum,
    mag_filter: GLenum,
    wrap_s: GLenum,
    wrap_t: GLenum,
    wrap_r: GLenum,
    compare_mode: GLenum,
    compare_func: GLenum,
    min_lod: GLfloat,
    max_lod: GLfloat,
    /// GL_TEXTURE_SRGB_DECODE_EXT is GL_SKIP_DECODE_EXT (EXT_texture_sRGB_decode).
    srgb_skip: bool,
}

/* `holders` counts contexts in 8 bits */
const _: () = assert!(MAX_CONTEXTS <= u8::MAX as usize);

impl Es3Sampler {
    /// The slot holds an object: a named one, or a deleted one in use.
    fn live(&self) -> bool {
        self.named || self.holders != 0
    }

    /// A slot as memset(0) leaves it (a free one).
    const FREE: Es3Sampler = Es3Sampler {
        named: false,
        holders: 0,
        min_filter: 0,
        mag_filter: 0,
        wrap_s: 0,
        wrap_t: 0,
        wrap_r: 0,
        compare_mode: 0,
        compare_func: 0,
        min_lod: 0.0,
        max_lod: 0.0,
        srgb_skip: false,
    };

    /// A name glGenSamplers just handed out: the ES 3.0 sampler-object
    /// defaults, not yet bound.
    const NEW: Es3Sampler = Es3Sampler {
        named: true,
        holders: 0,
        min_filter: GL_NEAREST_MIPMAP_LINEAR,
        mag_filter: GL_LINEAR,
        wrap_s: GL_REPEAT,
        wrap_t: GL_REPEAT,
        wrap_r: GL_REPEAT,
        compare_mode: GL_NONE,
        compare_func: GL_LEQUAL,
        min_lod: -1000.0,
        max_lod: 1000.0,
        srgb_skip: false,
    };
}

static QUERIES: Global<[[Es3Name; MAX_QUERIES]; MAX_CONTEXTS]> = Global::zeroed();
/// The sampler objects of each share group (index = group).
static SAMPLERS: Global<[[Es3Sampler; MAX_SAMPLERS]; MAX_SHARE_GROUPS]> = Global::zeroed();
/// The sampler bound to each unit of each context slot (index = `GlContext::index`).
static BOUND_SAMPLER: Global<[[GLuint; CAP_COMBINED_TEXTURE_UNITS]; MAX_CONTEXTS]> = Global::zeroed();

/// The query-name pool of context `index`.
fn queries(index: u8) -> &'static mut [Es3Name; MAX_QUERIES] {
    // SAFETY: single-threaded by contract; no other reference to the pool is live.
    unsafe { &mut QUERIES.get()[index as usize % MAX_CONTEXTS] }
}

/// The sampler-object pool of share group `group`.
fn samplers(group: u8) -> &'static mut [Es3Sampler; MAX_SAMPLERS] {
    // SAFETY: single-threaded by contract; no other reference to the pool is live.
    unsafe { &mut SAMPLERS.get()[group as usize % MAX_SHARE_GROUPS] }
}

/// The sampler bound to each texture unit of context `index`.
fn bound_sampler(index: u8) -> &'static mut [GLuint; CAP_COMBINED_TEXTURE_UNITS] {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { &mut BOUND_SAMPLER.get()[index as usize % MAX_CONTEXTS] }
}

/// The sampler object bound to texture unit `unit` of context `c`.
fn sampler_at(c: &GlContext, unit: usize) -> Option<&'static Es3Sampler> {
    let h = *bound_sampler(c.index).get(unit)? as usize;
    samplers(c.group).get(h).filter(|s| h != 0 && s.live())
}

/// Context slot `index`, of share group `group`, no longer has sampler `h` on
/// some unit. When that was its last unit the context lets go of the object,
/// and a deleted object no context holds is freed.
fn sampler_unbound(index: u8, group: u8, h: GLuint) {
    if h == 0 || bound_sampler(index).contains(&h) {
        return;
    }
    let s = &mut samplers(group)[h as usize];
    s.holders = s.holders.saturating_sub(1);
    if !s.live() {
        *s = Es3Sampler::FREE;
        high_water::gave(Table::Samplers, group);
    }
}

/// A context starts in slot `index`: no unit has a sampler bound. The context
/// that had the slot let go of its samplers when it went
/// ([`release_context_samplers`]).
pub(super) fn reset_context_samplers(index: u8) {
    *bound_sampler(index) = [0; CAP_COMBINED_TEXTURE_UNITS];
}

/// The context in slot `index`, of share group `group`, goes: it lets go of
/// the samplers it has bound.
pub(super) fn release_context_samplers(index: u8, group: u8) {
    for unit in 0..CAP_COMBINED_TEXTURE_UNITS {
        let h = core::mem::take(&mut bound_sampler(index)[unit]);
        sampler_unbound(index, group, h);
    }
}

/// Share group `group` starts, or its last holder is gone: no sampler objects,
/// and no sync of the group keeps a slot of the sync table.
pub(super) fn reset_group_es3(group: u8) {
    *samplers(group) = [Es3Sampler::FREE; MAX_SAMPLERS];
    high_water::emptied(Table::Samplers, group);
    for s in syncs().iter_mut().filter(|s| s.used && s.group == group) {
        s.used = false;
        high_water::gave(Table::Syncs, 0);
    }
}

/// The filters and wraps (min, mag, wrap S, wrap T, wrap R) of the sampler
/// object bound to texture unit `unit` of context `c`, which a draw
/// uses in place of the texture's own; None when no sampler is bound. (The
/// swizzle is not here: ES 3.0.6 3.8.2 keeps it texture state.)
pub(super) fn sampler_state(c: &GlContext, unit: usize) -> Option<(GLenum, GLenum, GLenum, GLenum, GLenum)> {
    let s = sampler_at(c, unit)?;
    Some((s.min_filter, s.mag_filter, s.wrap_s, s.wrap_t, s.wrap_r))
}

/// The compare mode and function (GL_TEXTURE_COMPARE_MODE, _FUNC) of the
/// sampler object bound to texture unit `unit` of context `c`, which a
/// draw uses in place of the texture's own; None when no sampler is bound.
pub(super) fn sampler_compare(c: &GlContext, unit: usize) -> Option<(GLenum, GLenum)> {
    let s = sampler_at(c, unit)?;
    Some((s.compare_mode, s.compare_func))
}

/// GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD of the sampler object bound to
/// texture unit `unit` of context `c`, which a draw uses in place of the
/// texture's own (ES 3.0.6 3.8.2); None when no sampler is bound.
pub(super) fn sampler_lod(c: &GlContext, unit: usize) -> Option<(GLfloat, GLfloat)> {
    let s = sampler_at(c, unit)?;
    Some((s.min_lod, s.max_lod))
}

/// GL_TEXTURE_SRGB_DECODE_EXT of the sampler object bound to texture unit
/// `unit` of context `c`, which overrides the texture's (EXT_texture_
/// sRGB_decode): GL_DECODE_EXT or GL_SKIP_DECODE_EXT; None when no sampler
/// is bound.
pub(super) fn sampler_srgb_decode(c: &GlContext, unit: usize) -> Option<GLenum> {
    let s = sampler_at(c, unit)?;
    Some(if s.srgb_skip { GL_SKIP_DECODE_EXT } else { GL_DECODE_EXT })
}

/// GL_SAMPLER_BINDING of the active texture unit, for glGetIntegerv.
pub(super) fn sampler_binding(c: &GlContext) -> GLuint {
    bound_sampler(c.index).get(c.active_texture as usize).copied().unwrap_or(0)
}

/// GL_TRANSFORM_FEEDBACK_BINDING, for glGetIntegerv.
pub(super) fn feedback_binding(c: &GlContext) -> GLuint {
    super::tf::binding(c)
}

/// glGen*: fill `names` from the free slots of a pool, 0 where it is exhausted
/// (0 is never a valid generated name, so a caller that checks sees the
/// failure). Shared by every object kind here because the rule is the same;
/// `table` is the kind's row of the high-water report.
///
/// # Safety
/// `names` must be null or valid for writing `n` GLuints (any alignment).
unsafe fn gen_names(c: &mut GlContext, table: Table, pool: &mut [Es3Name], n: GLsizei, names: *mut GLuint, func: &str) {
    if names.is_null() {
        return;
    }
    if n < 0 {
        c.set_error(GL_INVALID_VALUE, func);
        return;
    }
    let n = n as usize;
    let mut made = 0usize;
    for (h, slot) in pool.iter_mut().enumerate().skip(1) {
        if made >= n {
            break;
        }
        if !slot.used && !slot.held {
            *slot = Es3Name { used: true, bound: false, held: false };
            high_water::took(table, c.index);
            util::app_set(names, made, h as GLuint);
            made += 1;
        }
    }
    for i in made..n {
        util::app_set(names, i, 0);
    }
}

/// glDelete*: free the named slots. 0 and out-of-range names are ignored
/// (deleting a name that is not one is not an error).
///
/// # Safety
/// `names` must be null or valid for reading `n` GLuints (any alignment).
unsafe fn delete_names(
    c: &mut GlContext,
    table: Table,
    pool: &mut [Es3Name],
    n: GLsizei,
    names: *const GLuint,
    func: &str,
) {
    if names.is_null() {
        return;
    }
    if n < 0 {
        c.set_error(GL_INVALID_VALUE, func);
        return;
    }
    for i in 0..n as usize {
        let h = util::app_get(names, i) as usize;
        if h != 0 && h < pool.len() && pool[h].used {
            high_water::gave(table, c.index);
            pool[h] = Es3Name::FREE;
        }
    }
}

/// glIs*: a name is an object only once it has been bound (ES 3.0 6.1.10).
fn is_object(pool: &[Es3Name], name: GLuint) -> GLboolean {
    let h = name as usize;
    if h != 0 && h < pool.len() && pool[h].bound {
        GL_TRUE_B
    } else {
        GL_FALSE_B
    }
}

/* ---------------------------------------------------------------- queries --
 * GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN is counted on the CPU by the
 * transform feedback capture (`tf.rs`, `tf_capture.rs`), which adds each
 * captured draw's primitives to the active query through
 * `add_primitives_written`; the result is available as soon as glEndQuery
 * returns.
 *
 * GL_ANY_SAMPLES_PASSED and GL_ANY_SAMPLES_PASSED_CONSERVATIVE are counted by
 * the backend (docs/es3/occlusion-query.md): each (context, name) owns one
 * backend handle, every draw recorded while the query is active carries it
 * (`GlesDraw::occlusion_query`), and the result is read once the last kick
 * that can hold a counted draw has completed. A backend without
 * `query_begin` counts nothing, and glBeginQuery refuses those two targets
 * rather than let a caller believe a zero sample count; the ES 2.0 report
 * refuses every target, as it always has.
 */

/// What a query object has been used for (a name is a query object once it
/// was bound; its target is fixed by its first Begin).
#[derive(Clone, Copy)]
struct Es3Query {
    target: GLenum,
    active: bool,
    /// The result once known: the primitives written, or 0/1 for an
    /// occlusion target.
    result: u32,
    /// Occlusion: `result` holds the answer (read from the backend once).
    has_result: bool,
    /// Occlusion: the kick that was being recorded at glEndQuery, the last
    /// that can hold a draw the query counted.
    end_kick: u32,
}

impl Es3Query {
    const NONE: Es3Query = Es3Query { target: 0, active: false, result: 0, has_result: false, end_kick: 0 };
}

static QSTATE: Global<[[Es3Query; MAX_QUERIES]; MAX_CONTEXTS]> = Global::zeroed();

/// Per backend occlusion handle: the last kick that can hold a draw counted
/// on it (0: none). A new query on the handle waits for it first, so the
/// backend never resets a counter a kick in flight still adds into. Global,
/// as the handles are: it outlives the name and the context that used it.
static HANDLE_KICK: Global<[u32; backend::GLES_QUERY_HANDLES as usize]> = Global::zeroed();

fn qstate(index: u8) -> &'static mut [Es3Query; MAX_QUERIES] {
    // SAFETY: single-threaded by contract; no other reference to the pool is live.
    unsafe { &mut QSTATE.get()[index as usize % MAX_CONTEXTS] }
}

fn handle_kick(handle: u32) -> &'static mut u32 {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { &mut HANDLE_KICK.get()[handle as usize % backend::GLES_QUERY_HANDLES as usize] }
}

/// The query active on `target` of context `index`, if any.
fn active_query(index: u8, target: GLenum) -> Option<usize> {
    (1..MAX_QUERIES).find(|&h| qstate(index)[h].active && qstate(index)[h].target == target)
}

/// GL_ANY_SAMPLES_PASSED and GL_ANY_SAMPLES_PASSED_CONSERVATIVE.
fn is_occlusion(target: GLenum) -> bool {
    target == GL_ANY_SAMPLES_PASSED || target == GL_ANY_SAMPLES_PASSED_CONSERVATIVE
}

/// The active occlusion query of context `index`, of either target: the two
/// share one binding point (ES 3.0 2.14; Mesa's `get_query_binding_point`,
/// and dEQP "alias to the same target for the purposes of this error").
fn active_occlusion(index: u8) -> Option<usize> {
    (1..MAX_QUERIES).find(|&h| qstate(index)[h].active && is_occlusion(qstate(index)[h].target))
}

/// The backend handle of query name `h` of context `index`: one per
/// (context, name), 1 ..GLES_QUERY_HANDLES; None past it.
fn occlusion_handle_of(index: u8, h: usize) -> Option<u32> {
    let handle = (index as usize % MAX_CONTEXTS) * MAX_QUERIES + h;
    (h != 0 && handle < backend::GLES_QUERY_HANDLES as usize).then_some(handle as u32)
}

/// The handle a draw recorded now is counted on (`GlesDraw::occlusion_query`):
/// the active occlusion query's, 0 when none is active.
pub(super) fn occlusion_query(c: &GlContext) -> u32 {
    active_occlusion(c.index).and_then(|h| occlusion_handle_of(c.index, h)).unwrap_or(0)
}

/// `kick` is the kick that was being recorded when it was noted. If it still
/// is, submit it (ES 3.0 2.14: asking for a result makes it complete in
/// finite time); a flush with nothing recorded submits nothing, and then
/// the last kick actually submitted is the one that holds the counted draws.
/// Returns the kick to wait for.
fn submitted_kick(kick: u32) -> u32 {
    if kick != 0 && kick == backend::kick_id() {
        backend::flush();
        if kick == backend::kick_id() {
            return kick.wrapping_sub(1);
        }
    }
    kick
}

/// Wait until `kick` (from [`submitted_kick`]) has completed: true when it
/// did, false when the work was lost (counted by the backend wrappers).
fn wait_for_kick(kick: u32) -> bool {
    if !backend::kick_pending(kick) {
        return true;
    }
    backend::wait_kick(kick).unwrap_or_else(backend::finish) == 0
}

/// A query on `handle` is about to count again: every kick that counted on
/// it before must be done before the backend resets the counter.
fn settle_handle(handle: u32) {
    let k = *handle_kick(handle);
    if k != 0 {
        let k = submitted_kick(k);
        wait_for_kick(k);
        *handle_kick(handle) = 0;
    }
}

/// End the active occlusion query `h` of context `index` (glEndQuery).
fn end_occlusion(index: u8, h: usize) {
    let kick = backend::kick_id();
    let q = &mut qstate(index)[h];
    q.active = false;
    q.end_kick = kick;
    q.has_result = false;
    if let Some(handle) = occlusion_handle_of(index, h) {
        *handle_kick(handle) = kick;
        backend::query_end(handle);
    }
}

/// Query `h` of context `index` is no longer active: an object whose name
/// was deleted while it was goes now, and its slot is free.
fn release_deleted(index: u8, h: usize) {
    if queries(index)[h].held {
        queries(index)[h] = Es3Name::FREE;
        qstate(index)[h] = Es3Query::NONE;
        high_water::gave(Table::Queries, index);
    }
}

/// The occlusion result of query `h` of context `index` (ended), reading it
/// from the backend once. `wait`: wait for the kick if it is still running;
/// otherwise None while it is. Lost GPU work answers the conservative
/// GL_TRUE (and is counted by the backend wrappers), so a caller polling
/// GL_QUERY_RESULT_AVAILABLE still terminates.
fn occlusion_result(index: u8, h: usize, wait: bool) -> Option<u32> {
    let q = qstate(index)[h];
    if q.has_result {
        return Some(q.result);
    }
    let kick = submitted_kick(q.end_kick);
    qstate(index)[h].end_kick = kick;
    if !wait && backend::kick_pending(kick) {
        return None;
    }
    let passed = if !wait_for_kick(kick) {
        true
    } else {
        match occlusion_handle_of(index, h).map(backend::query_result) {
            Some(Ok(n)) => n != 0,
            _ => true,
        }
    };
    let q = &mut qstate(index)[h];
    q.result = passed as u32;
    q.has_result = true;
    Some(q.result)
}

/// Context slot `index` starts or goes: its query names and objects are
/// gone. An active occlusion query is dropped; its handle remembers the kick
/// so a later query on it waits for that kick first.
pub(super) fn reset_context_queries(index: u8) {
    if let Some(h) = active_occlusion(index) {
        if let Some(handle) = occlusion_handle_of(index, h) {
            *handle_kick(handle) = backend::kick_id();
        }
    }
    *qstate(index) = [Es3Query::NONE; MAX_QUERIES];
    *queries(index) = [Es3Name::FREE; MAX_QUERIES];
    high_water::emptied(Table::Queries, index);
}

/// A captured draw wrote `n` primitives: the active
/// GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN query counts them.
#[cfg(all(feature = "shaderc-online", any(test, feature = "host-test", not(feature = "report-es2"))))]
pub(super) fn add_primitives_written(c: &GlContext, n: u32) {
    if let Some(h) = active_query(c.index, GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN) {
        let q = &mut qstate(c.index)[h];
        q.result = q.result.saturating_add(n);
    }
}

/// A target glBeginQuery / glEndQuery / glGetQueryiv accepts.
fn query_target(target: GLenum) -> bool {
    matches!(
        target,
        GL_ANY_SAMPLES_PASSED | GL_ANY_SAMPLES_PASSED_CONSERVATIVE | GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN
    )
}

#[no_mangle]
pub unsafe extern "C" fn glGenQueries(n: GLsizei, ids: *mut GLuint) {
    gl_trace!(glGenQueries);
    let Some(c) = context::current() else { return };
    let pool = queries(c.index);
    gen_names(c, Table::Queries, pool, n, ids, "glGenQueries");
}

#[no_mangle]
pub unsafe extern "C" fn glDeleteQueries(n: GLsizei, ids: *const GLuint) {
    gl_trace!(glDeleteQueries);
    let Some(c) = context::current() else { return };
    if !ids.is_null() && n > 0 {
        for i in 0..n as usize {
            // SAFETY: the application passes `n` names (n > 0 checked above).
            let h = util::app_get(ids, i) as usize;
            if h != 0 && h < MAX_QUERIES && queries(c.index)[h].used {
                if qstate(c.index)[h].active {
                    /* ES 3.0.6 2.14, D.1.3: the name is unused at once, the
                     * object lives until it is no longer active */
                    queries(c.index)[h] = Es3Name::HELD;
                } else {
                    qstate(c.index)[h] = Es3Query::NONE;
                }
            }
        }
    }
    let pool = queries(c.index);
    delete_names(c, Table::Queries, pool, n, ids, "glDeleteQueries");
}

#[no_mangle]
pub unsafe extern "C" fn glIsQuery(id: GLuint) -> GLboolean {
    gl_trace!(glIsQuery);
    let Some(c) = context::current() else { return GL_FALSE_B };
    is_object(queries(c.index), id)
}

#[no_mangle]
pub unsafe extern "C" fn glBeginQuery(target: GLenum, id: GLuint) {
    gl_trace!(glBeginQuery);
    const FUNC: &str = "glBeginQuery";
    let Some(c) = context::current() else { return };
    if !query_target(target) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    let h = id as usize;
    if h == 0 || h >= MAX_QUERIES || !queries(c.index)[h].used {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    queries(c.index)[h].bound = true;
    let occlusion = is_occlusion(target);
    if crate::REPORT_ES2 || (occlusion && !backend::counts_occlusion()) {
        c.set_error(GL_INVALID_OPERATION, FUNC); /* no counter behind it (see the section comment) */
        return;
    }
    /* ES 3.0 2.14: one active query per target (the two occlusion targets
     * are one); a query keeps the target of its first Begin; one that is
     * active cannot begin again */
    let q = qstate(c.index)[h];
    let busy = if occlusion { active_occlusion(c.index) } else { active_query(c.index, target) };
    if busy.is_some() || q.active || (q.target != 0 && q.target != target) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    if occlusion {
        let Some(handle) = occlusion_handle_of(c.index, h) else {
            c.set_error(GL_OUT_OF_MEMORY, FUNC); /* YAKOGL_MAX_CONTEXTS past the handle space */
            return;
        };
        /* a glClear before the Begin is not counted, and lands before the
         * counted draws */
        draw::flush_pending_clear(c);
        settle_handle(handle);
        if backend::query_begin(handle) != 0 {
            c.set_error(GL_OUT_OF_MEMORY, FUNC);
            return;
        }
    }
    qstate(c.index)[h] = Es3Query { target, active: true, ..Es3Query::NONE };
}

#[no_mangle]
pub unsafe extern "C" fn glEndQuery(target: GLenum) {
    gl_trace!(glEndQuery);
    const FUNC: &str = "glEndQuery";
    if !query_target(target) {
        context::set_error_no_ctx(GL_INVALID_ENUM, FUNC);
        return;
    }
    let Some(c) = context::current() else { return };
    if is_occlusion(target) {
        /* the binding point is shared: ending it with the other occlusion
         * target is an error (Mesa's _mesa_EndQueryIndexed target check) */
        match active_occlusion(c.index) {
            Some(h) if qstate(c.index)[h].target == target => {
                end_occlusion(c.index, h);
                release_deleted(c.index, h);
            }
            _ => c.set_error(GL_INVALID_OPERATION, FUNC),
        }
        return;
    }
    match active_query(c.index, target) {
        /* the capture is synchronous: the result is complete at once */
        Some(h) => {
            qstate(c.index)[h].active = false;
            release_deleted(c.index, h);
        }
        None => c.set_error(GL_INVALID_OPERATION, FUNC), /* no query is active on the target */
    }
}

#[no_mangle]
pub unsafe extern "C" fn glGetQueryiv(target: GLenum, pname: GLenum, params: *mut GLint) {
    gl_trace!(glGetQueryiv);
    const FUNC: &str = "glGetQueryiv";
    if params.is_null() {
        return;
    }
    if !query_target(target) {
        context::set_error_no_ctx(GL_INVALID_ENUM, FUNC);
        return;
    }
    if pname != GL_CURRENT_QUERY {
        context::set_error_no_ctx(GL_INVALID_ENUM, FUNC);
        return;
    }
    /* the active query of exactly this target (Mesa: `q->Target == target`) */
    let id = context::current().and_then(|c| active_query(c.index, target)).unwrap_or(0);
    // SAFETY: params is non-null and valid for one GLint (GL contract), not
    // necessarily aligned.
    util::app_set(params, 0, id as GLint);
}

#[no_mangle]
pub unsafe extern "C" fn glGetQueryObjectuiv(id: GLuint, pname: GLenum, params: *mut GLuint) {
    gl_trace!(glGetQueryObjectuiv);
    const FUNC: &str = "glGetQueryObjectuiv";
    if pname != GL_QUERY_RESULT && pname != GL_QUERY_RESULT_AVAILABLE {
        context::set_error_no_ctx(GL_INVALID_ENUM, FUNC);
        return;
    }
    let Some(c) = context::current() else { return };
    let h = id as usize;
    /* a query object that was counted, and is not active now */
    if h == 0 || h >= MAX_QUERIES || !queries(c.index)[h].bound || qstate(c.index)[h].active {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let q = qstate(c.index)[h];
    if q.target == 0 {
        /* bound but never counted (a refused Begin): nothing to report */
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let value = if !is_occlusion(q.target) {
        if pname == GL_QUERY_RESULT {
            q.result
        } else {
            GL_TRUE
        }
    } else if pname == GL_QUERY_RESULT {
        /* ES 3.0 2.14: the boolean targets answer TRUE or FALSE */
        occlusion_result(c.index, h, true).unwrap_or(GL_TRUE)
    } else {
        occlusion_result(c.index, h, false).is_some() as GLuint
    };
    // SAFETY: params is null or valid for one GLuint (GL contract), not necessarily aligned.
    util::app_put(params, value);
}

/* ------------------------------------------------------ transform feedback --
 * The objects, varyings, binding points and begin/end rules are `tf.rs`, the
 * capture `tf_capture.rs`; these are their entry points.
 */

#[no_mangle]
pub unsafe extern "C" fn glGenTransformFeedbacks(n: GLsizei, ids: *mut GLuint) {
    gl_trace!(glGenTransformFeedbacks);
    let Some(c) = context::current() else { return };
    super::tf::gen(c, n, ids);
}

#[no_mangle]
pub unsafe extern "C" fn glDeleteTransformFeedbacks(n: GLsizei, ids: *const GLuint) {
    gl_trace!(glDeleteTransformFeedbacks);
    let Some(c) = context::current() else { return };
    super::tf::delete(c, n, ids);
}

#[no_mangle]
pub unsafe extern "C" fn glIsTransformFeedback(id: GLuint) -> GLboolean {
    gl_trace!(glIsTransformFeedback);
    let Some(c) = context::current() else { return GL_FALSE_B };
    if super::tf::is(c, id) {
        GL_TRUE_B
    } else {
        GL_FALSE_B
    }
}

#[no_mangle]
pub unsafe extern "C" fn glBindTransformFeedback(target: GLenum, id: GLuint) {
    gl_trace!(glBindTransformFeedback);
    let Some(c) = context::current() else { return };
    super::tf::bind(c, target, id);
}

#[no_mangle]
pub unsafe extern "C" fn glBeginTransformFeedback(primitiveMode: GLenum) {
    gl_trace!(glBeginTransformFeedback);
    const FUNC: &str = "glBeginTransformFeedback";
    if crate::REPORT_ES2 {
        if !matches!(primitiveMode, GL_POINTS | GL_LINES | GL_TRIANGLES) {
            context::set_error_no_ctx(GL_INVALID_ENUM, FUNC);
            return;
        }
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC); /* nothing captures the vertex stage */
        return;
    }
    let Some(c) = context::current() else { return };
    super::tf::begin(c, primitiveMode);
}

#[no_mangle]
pub unsafe extern "C" fn glEndTransformFeedback() {
    gl_trace!(glEndTransformFeedback);
    match context::current() {
        Some(c) if !crate::REPORT_ES2 => super::tf::end(c),
        _ => context::set_error_no_ctx(GL_INVALID_OPERATION, "glEndTransformFeedback"),
    }
}

#[no_mangle]
pub unsafe extern "C" fn glPauseTransformFeedback() {
    gl_trace!(glPauseTransformFeedback);
    match context::current() {
        Some(c) if !crate::REPORT_ES2 => super::tf::pause(c),
        _ => context::set_error_no_ctx(GL_INVALID_OPERATION, "glPauseTransformFeedback"),
    }
}

#[no_mangle]
pub unsafe extern "C" fn glResumeTransformFeedback() {
    gl_trace!(glResumeTransformFeedback);
    match context::current() {
        Some(c) if !crate::REPORT_ES2 => super::tf::resume(c),
        _ => context::set_error_no_ctx(GL_INVALID_OPERATION, "glResumeTransformFeedback"),
    }
}

#[no_mangle]
pub unsafe extern "C" fn glTransformFeedbackVaryings(
    program: GLuint,
    count: GLsizei,
    varyings: *const *const GLchar,
    bufferMode: GLenum,
) {
    gl_trace!(glTransformFeedbackVaryings);
    const FUNC: &str = "glTransformFeedbackVaryings";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    /* ES 3.0 2.11.8's errors, and no others (this call raised
     * GL_INVALID_OPERATION for any count > 0 until 2026-09-24, which no rule
     * allows; dEQP-GLES3 takes an error here as fatal and the lifetime
     * group's init killed its process). Under report-es2 every
     * MAX_TRANSFORM_FEEDBACK_* stays 0: SEPARATE_ATTRIBS with a varying is
     * GL_INVALID_VALUE and an INTERLEAVED request fails the next link
     * (`program::glLinkProgram`). */
    if c.program_ref(program).is_none() {
        let e = super::program::not_a_program(c, program);
        c.set_error(e, FUNC);
        return;
    }
    if count < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if bufferMode != GL_INTERLEAVED_ATTRIBS && bufferMode != GL_SEPARATE_ATTRIBS {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if crate::REPORT_ES2 {
        if bufferMode == GL_SEPARATE_ATTRIBS && count > 0 {
            c.set_error(GL_INVALID_VALUE, FUNC);
            return;
        }
        super::program::set_transform_feedback_varyings(c.group, program, count as u32);
        return;
    }
    if bufferMode == GL_SEPARATE_ATTRIBS && count > super::tf::TF_MAX_SEPARATE_ATTRIBS as GLsizei {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* the repo's NULL convention (as glDrawBuffers): names owed, none given */
    if count > 0 && varyings.is_null() {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if super::tf::is_active(c) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    super::tf::set_varyings(c, program, count, varyings, bufferMode);
}

#[no_mangle]
pub unsafe extern "C" fn glGetTransformFeedbackVarying(
    program: GLuint,
    index: GLuint,
    bufSize: GLsizei,
    length: *mut GLsizei,
    size: *mut GLsizei,
    type_: *mut GLenum,
    name: *mut GLchar,
) {
    gl_trace!(glGetTransformFeedbackVarying);
    const FUNC: &str = "glGetTransformFeedbackVarying";
    if crate::REPORT_ES2 {
        /* no program has any recorded varyings */
        if bufSize < 0 {
            context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
            return;
        }
        // SAFETY: length is null or valid for one GLsizei, name null or valid for
        // bufSize GLchars (GL contract), neither necessarily aligned.
        util::app_put(length, 0);
        if !name.is_null() && bufSize != 0 {
            util::app_set(name, 0, 0);
        }
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return;
    }
    let Some(c) = context::current() else { return };
    super::tf::get_varying(c, program, index, bufSize, length, size, type_, name);
}

/* --------------------------------------------------------------- samplers --
 * A sampler object's parameters are stored and read back exactly, and a draw
 * takes the bound sampler's filters and wraps in place of the texture's own
 * (`sampler_state`, draw.rs). Its compare mode and LOD range are stored
 * only. Until 2026-09-24 the draw ignored samplers and glBindSampler refused
 * a non-zero one with GL_INVALID_OPERATION, after recording it.
 */

#[no_mangle]
pub unsafe extern "C" fn glGenSamplers(count: GLsizei, samplers_out: *mut GLuint) {
    gl_trace!(glGenSamplers);
    const FUNC: &str = "glGenSamplers";
    let Some(c) = context::current() else { return };
    if samplers_out.is_null() {
        return;
    }
    if count < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* gen_names() cannot walk this pool: the slots are not bare names */
    let pool = samplers(c.group);
    let count = count as usize;
    let mut made = 0usize;
    for (h, slot) in pool.iter_mut().enumerate().skip(1) {
        if made >= count {
            break;
        }
        if slot.live() {
            continue;
        }
        *slot = Es3Sampler::NEW;
        high_water::took(Table::Samplers, c.group);
        util::app_set(samplers_out, made, h as GLuint);
        made += 1;
    }
    for i in made..count {
        util::app_set(samplers_out, i, 0);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glDeleteSamplers(count: GLsizei, samplers_in: *const GLuint) {
    gl_trace!(glDeleteSamplers);
    const FUNC: &str = "glDeleteSamplers";
    let Some(c) = context::current() else { return };
    /* a negative count is the error whatever the pointer (dEQP passes null) */
    if count < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if samplers_in.is_null() {
        return;
    }
    let (index, group) = (c.index, c.group);
    for i in 0..count as usize {
        // SAFETY: the application passes `count` names (count >= 0 above).
        let h = util::app_get(samplers_in, i);
        if h == 0 || h as usize >= MAX_SAMPLERS || !samplers(group)[h as usize].named {
            continue;
        }
        /* ES 3.0 D.1.2: the name goes at once, and so do the bindings of the
         * current context. Another context keeps its binding, and the object
         * with it: the slot is not given out again before that one lets go. */
        let s = &mut samplers(group)[h as usize];
        s.named = false;
        if s.holders == 0 {
            *s = Es3Sampler::FREE;
            high_water::gave(Table::Samplers, group);
            continue;
        }
        let mut was_bound = false;
        for u in bound_sampler(index).iter_mut().filter(|u| **u == h) {
            *u = 0;
            was_bound = true;
        }
        if was_bound {
            sampler_unbound(index, group, h);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn glIsSampler(sampler: GLuint) -> GLboolean {
    gl_trace!(glIsSampler);
    let Some(c) = context::current() else { return GL_FALSE_B };
    /* ES 3.0 3.8.2: glGenSamplers CREATES the objects, so a name it handed
     * out is a sampler before any bind (dEQP negative_api.state.is_sampler) */
    let h = sampler as usize;
    if h != 0 && h < MAX_SAMPLERS && samplers(c.group)[h].named {
        GL_TRUE_B
    } else {
        GL_FALSE_B
    }
}

#[no_mangle]
pub unsafe extern "C" fn glBindSampler(unit: GLuint, sampler: GLuint) {
    gl_trace!(glBindSampler);
    const FUNC: &str = "glBindSampler";
    let Some(c) = context::current() else { return };
    if unit as usize >= CAP_COMBINED_TEXTURE_UNITS {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    let h = sampler as usize;
    if h >= MAX_SAMPLERS || (h != 0 && !samplers(c.group)[h].named) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let units = bound_sampler(c.index);
    if h != 0 && !units.contains(&sampler) {
        samplers(c.group)[h].holders += 1;
    }
    let old = core::mem::replace(&mut units[unit as usize], sampler);
    if old != sampler {
        sampler_unbound(c.index, c.group, old);
    }
}

/// The pool slot `sampler` names, or `None` with GL_INVALID_OPERATION recorded
/// (a name glGenSamplers never handed out).
fn sampler_slot(c: &mut GlContext, sampler: GLuint, func: &str) -> Option<usize> {
    let h = sampler as usize;
    if h == 0 || h >= MAX_SAMPLERS || !samplers(c.group)[h].named {
        c.set_error(GL_INVALID_OPERATION, func);
        return None;
    }
    Some(h)
}

/// Store one sampler parameter; false for a pname a sampler object has none of.
fn sampler_set(s: &mut Es3Sampler, pname: GLenum, iv: GLint, fv: GLfloat, is_float: bool) -> bool {
    match pname {
        GL_TEXTURE_MIN_FILTER => s.min_filter = iv as GLenum,
        GL_TEXTURE_MAG_FILTER => s.mag_filter = iv as GLenum,
        GL_TEXTURE_WRAP_S => s.wrap_s = iv as GLenum,
        GL_TEXTURE_WRAP_T => s.wrap_t = iv as GLenum,
        GL_TEXTURE_WRAP_R => s.wrap_r = iv as GLenum,
        GL_TEXTURE_COMPARE_MODE => s.compare_mode = iv as GLenum,
        GL_TEXTURE_COMPARE_FUNC => s.compare_func = iv as GLenum,
        GL_TEXTURE_MIN_LOD => s.min_lod = if is_float { fv } else { iv as GLfloat },
        GL_TEXTURE_MAX_LOD => s.max_lod = if is_float { fv } else { iv as GLfloat },
        GL_TEXTURE_SRGB_DECODE_EXT if super::texture::srgb_decode_exposed() => {
            s.srgb_skip = iv as GLenum == GL_SKIP_DECODE_EXT
        }
        _ => return false,
    }
    true
}

/// Read one sampler parameter as a float; `None` for a pname a sampler object
/// has none of.
fn sampler_get(s: &Es3Sampler, pname: GLenum) -> Option<GLfloat> {
    Some(match pname {
        GL_TEXTURE_MIN_FILTER => s.min_filter as GLfloat,
        GL_TEXTURE_MAG_FILTER => s.mag_filter as GLfloat,
        GL_TEXTURE_WRAP_S => s.wrap_s as GLfloat,
        GL_TEXTURE_WRAP_T => s.wrap_t as GLfloat,
        GL_TEXTURE_WRAP_R => s.wrap_r as GLfloat,
        GL_TEXTURE_COMPARE_MODE => s.compare_mode as GLfloat,
        GL_TEXTURE_COMPARE_FUNC => s.compare_func as GLfloat,
        GL_TEXTURE_MIN_LOD => s.min_lod,
        GL_TEXTURE_MAX_LOD => s.max_lod,
        GL_TEXTURE_SRGB_DECODE_EXT if super::texture::srgb_decode_exposed() => {
            (if s.srgb_skip { GL_SKIP_DECODE_EXT } else { GL_DECODE_EXT }) as GLfloat
        }
        _ => return None,
    })
}

#[no_mangle]
pub unsafe extern "C" fn glSamplerParameteri(sampler: GLuint, pname: GLenum, param: GLint) {
    gl_trace!(glSamplerParameteri);
    const FUNC: &str = "glSamplerParameteri";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    let Some(h) = sampler_slot(c, sampler, FUNC) else { return };
    /* a value the parameter does not take is GL_INVALID_ENUM, as for a
     * texture's (dEQP negative_api.shader.sampler_parameteri: WRAP_S of -1) */
    if !super::texture::valid_tex_param(pname, param) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if !sampler_set(&mut samplers(c.group)[h], pname, param, 0.0, false) {
        c.set_error(GL_INVALID_ENUM, FUNC);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glSamplerParameterf(sampler: GLuint, pname: GLenum, param: GLfloat) {
    gl_trace!(glSamplerParameterf);
    const FUNC: &str = "glSamplerParameterf";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    let Some(h) = sampler_slot(c, sampler, FUNC) else { return };
    if !super::texture::valid_tex_param(pname, param as GLint) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if !sampler_set(&mut samplers(c.group)[h], pname, param as GLint, param, true) {
        c.set_error(GL_INVALID_ENUM, FUNC);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glSamplerParameteriv(sampler: GLuint, pname: GLenum, param: *const GLint) {
    gl_trace!(glSamplerParameteriv);
    if !param.is_null() {
        // SAFETY: param points at one GLint (GL contract), not necessarily aligned.
        glSamplerParameteri(sampler, pname, util::app_get(param, 0));
    }
}

#[no_mangle]
pub unsafe extern "C" fn glSamplerParameterfv(sampler: GLuint, pname: GLenum, param: *const GLfloat) {
    gl_trace!(glSamplerParameterfv);
    if !param.is_null() {
        // SAFETY: param points at one GLfloat (GL contract), not necessarily aligned.
        glSamplerParameterf(sampler, pname, util::app_get(param, 0));
    }
}

#[no_mangle]
pub unsafe extern "C" fn glGetSamplerParameteriv(sampler: GLuint, pname: GLenum, params: *mut GLint) {
    gl_trace!(glGetSamplerParameteriv);
    const FUNC: &str = "glGetSamplerParameteriv";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    let Some(h) = sampler_slot(c, sampler, FUNC) else { return };
    if params.is_null() {
        return;
    }
    match sampler_get(&samplers(c.group)[h], pname) {
        /* a float read as an integer rounds to the nearest (ES 3.0 6.1.2):
         * the LODs; truncated until 2026-09-25 (-74.5 read -74) */
        // SAFETY: params is non-null and valid for one GLint (GL contract).
        Some(v) => util::app_set(params, 0, (if v >= 0.0 { v + 0.5 } else { v - 0.5 }) as GLint),
        None => c.set_error(GL_INVALID_ENUM, FUNC),
    }
}

#[no_mangle]
pub unsafe extern "C" fn glGetSamplerParameterfv(sampler: GLuint, pname: GLenum, params: *mut GLfloat) {
    gl_trace!(glGetSamplerParameterfv);
    const FUNC: &str = "glGetSamplerParameterfv";
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
        return;
    };
    let Some(h) = sampler_slot(c, sampler, FUNC) else { return };
    if params.is_null() {
        return;
    }
    match sampler_get(&samplers(c.group)[h], pname) {
        // SAFETY: params is non-null and valid for one GLfloat (GL contract).
        Some(v) => util::app_set(params, 0, v),
        None => c.set_error(GL_INVALID_ENUM, FUNC),
    }
}

/* ----------------------------------------------------------- sync objects --
 * The same mechanism EGL's fence syncs use: a sync records the kick the
 * commands recorded so far go into, and is signalled once the backend reports
 * that kick complete.
 */

pub(super) const MAX_SYNCS: usize = 8;

#[derive(Clone, Copy)]
struct Es3Sync {
    used: bool,
    /// The share group of the context that made it (ES 3.0 appendix D).
    group: u8,
    kick: u32,
}

static SYNCS: Global<[Es3Sync; MAX_SYNCS]> = Global::zeroed();

fn syncs() -> &'static mut [Es3Sync; MAX_SYNCS] {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { SYNCS.get() }
}

/// The GLsync an application holds for slot `i`: the address of the slot, as
/// in the C (and as `egl`'s fences do it).
fn sync_handle(i: usize) -> GLsync {
    (&raw mut syncs()[i]) as GLsync
}

/// The slot a GLsync names, or `None` for 0, a stale handle, a sync of
/// another share group than the current context's, or a pointer this library
/// never handed out.
fn lookup_sync(sync: GLsync) -> Option<usize> {
    let group = context::current()?.group;
    (0..MAX_SYNCS).find(|&i| syncs()[i].used && syncs()[i].group == group && sync_handle(i) == sync)
}

/// gl_flush_pending_clear(): emit the clear-only kick of a glClear no draw
/// followed.
fn flush_pending_clear() {
    if let Some(c) = context::current() {
        draw::flush_pending_clear(c);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glFenceSync(condition: GLenum, flags: GLbitfield) -> GLsync {
    gl_trace!(glFenceSync);
    const FUNC: &str = "glFenceSync";
    if condition != GL_SYNC_GPU_COMMANDS_COMPLETE {
        context::set_error_no_ctx(GL_INVALID_ENUM, FUNC);
        return core::ptr::null_mut();
    }
    if flags != 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return core::ptr::null_mut();
    }
    /* no current context, no share group to make it in */
    let Some(group) = context::current().map(|c| c.group) else {
        return core::ptr::null_mut();
    };
    let Some(i) = (0..MAX_SYNCS).find(|&i| !syncs()[i].used) else {
        context::set_error_no_ctx(GL_OUT_OF_MEMORY, FUNC);
        return core::ptr::null_mut();
    };
    /* Everything recorded so far goes into the kick being built, so submit it
     * and wait on the last kick actually submitted; a flush with nothing
     * recorded submits none, and the kick "being recorded" never completes. */
    flush_pending_clear();
    if backend::flush() != 0 {
        context::set_error_no_ctx(GL_OUT_OF_MEMORY, FUNC);
        return core::ptr::null_mut();
    }
    syncs()[i].kick = backend::kick_id().wrapping_sub(1);
    syncs()[i].group = group;
    syncs()[i].used = true;
    high_water::took(Table::Syncs, 0);
    sync_handle(i)
}

#[no_mangle]
pub unsafe extern "C" fn glDeleteSync(sync: GLsync) {
    gl_trace!(glDeleteSync);
    let slot = lookup_sync(sync);
    if sync.is_null() {
        return; /* ES 3.0: deleting 0 is silently ignored */
    }
    let Some(i) = slot else {
        context::set_error_no_ctx(GL_INVALID_VALUE, "glDeleteSync");
        return;
    };
    syncs()[i].used = false;
    high_water::gave(Table::Syncs, 0);
}

#[no_mangle]
pub unsafe extern "C" fn glIsSync(sync: GLsync) -> GLboolean {
    gl_trace!(glIsSync);
    if lookup_sync(sync).is_some() {
        GL_TRUE_B
    } else {
        GL_FALSE_B
    }
}

#[no_mangle]
pub unsafe extern "C" fn glClientWaitSync(sync: GLsync, flags: GLbitfield, timeout: GLuint64) -> GLenum {
    gl_trace!(glClientWaitSync);
    const FUNC: &str = "glClientWaitSync";
    let Some(i) = lookup_sync(sync) else {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return GL_WAIT_FAILED;
    };
    if flags & !GL_SYNC_FLUSH_COMMANDS_BIT != 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return GL_WAIT_FAILED;
    }
    if !backend::kick_pending(syncs()[i].kick) {
        return GL_ALREADY_SIGNALED;
    }
    if timeout == 0 {
        return GL_TIMEOUT_EXPIRED;
    }
    /* ES 3.0 5.2.1: the wait flushes only with SYNC_FLUSH_COMMANDS_BIT, and
     * the fence was flushed at glFenceSync. So wait for this sync's own
     * kick and submit nothing recorded since; a backend without that wait
     * finishes (a superset: correct, never early, but it submits the open
     * frame too). The timeout is honoured only at its two ends. */
    let rc = backend::wait_kick(syncs()[i].kick).unwrap_or_else(backend::finish);
    if rc != 0 {
        return GL_WAIT_FAILED;
    }
    GL_CONDITION_SATISFIED
}

#[no_mangle]
pub unsafe extern "C" fn glWaitSync(sync: GLsync, flags: GLbitfield, timeout: GLuint64) {
    gl_trace!(glWaitSync);
    const FUNC: &str = "glWaitSync";
    if lookup_sync(sync).is_none() {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return;
    }
    if flags != 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return;
    }
    if timeout != GL_TIMEOUT_IGNORED {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
    }
    /* Otherwise a server-side wait, and there is one command queue: the
     * ordering it asks for already holds. */
}

#[no_mangle]
pub unsafe extern "C" fn glGetSynciv(
    sync: GLsync,
    pname: GLenum,
    count: GLsizei,
    length: *mut GLsizei,
    values: *mut GLint,
) {
    gl_trace!(glGetSynciv);
    const FUNC: &str = "glGetSynciv";
    let Some(i) = lookup_sync(sync) else {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return;
    };
    if count < 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return;
    }
    let v: GLint = match pname {
        GL_OBJECT_TYPE => GL_SYNC_FENCE as GLint,
        GL_SYNC_STATUS => {
            if backend::kick_pending(syncs()[i].kick) {
                GL_UNSIGNALED as GLint
            } else {
                GL_SIGNALED as GLint
            }
        }
        GL_SYNC_CONDITION => GL_SYNC_GPU_COMMANDS_COMPLETE as GLint,
        GL_SYNC_FLAGS => 0,
        _ => {
            context::set_error_no_ctx(GL_INVALID_ENUM, FUNC);
            return;
        }
    };
    // SAFETY: values is null or valid for `count` GLints, length null or valid
    // for one GLsizei (GL contract); neither is necessarily aligned.
    if count > 0 && !values.is_null() {
        util::app_set(values, 0, v);
        util::app_put(length, 1);
    } else {
        util::app_put(length, 0);
    }
}

/* --------------------------------------------------------- uniform blocks --
 * The block queries and glUniformBlockBinding are in `program`, next to
 * the location tables they extend: a program's blocks are its stages'
 * (`shaderc::uniform_blocks`), matched at link time.
 */

/// gl_lookup_program(): true when `program` names a program object of the
/// current context. Records GL_INVALID_OPERATION and answers false otherwise,
/// which is the first thing the program queries below do.
fn program_exists(program: GLuint, func: &str) -> bool {
    let found = context::current().is_some_and(|c| c.program_ref(program).is_some());
    if !found {
        context::set_error_no_ctx(GL_INVALID_OPERATION, func);
    }
    found
}

/* ------------------------------------------------------- buffers, indexed --
 * The uniform-buffer points are recorded in the context (`uniform_buffers`)
 * and read at draw time; transform feedback is not modelled, so a real
 * buffer is refused there. glCopyBufferSubData is an ordinary copy and is
 * done in `buffer`.
 */

fn indexed_buffer_target(target: GLenum) -> bool {
    target == GL_UNIFORM_BUFFER || target == GL_TRANSFORM_FEEDBACK_BUFFER
}

#[no_mangle]
pub unsafe extern "C" fn glBindBufferBase(target: GLenum, index: GLuint, buffer: GLuint) {
    gl_trace!(glBindBufferBase);
    const FUNC: &str = "glBindBufferBase";
    if !indexed_buffer_target(target) {
        context::set_error_no_ctx(GL_INVALID_ENUM, FUNC);
        return;
    }
    if target == GL_UNIFORM_BUFFER {
        bind_uniform_buffer(index, buffer, 0, 0, FUNC);
        return;
    }
    bind_transform_feedback_buffer(index, buffer, 0, 0, false, FUNC);
}

/// glBindBufferBase / glBindBufferRange for GL_TRANSFORM_FEEDBACK_BUFFER:
/// the bound transform feedback object's indexed point (`tf.rs`). Under
/// report-es2 binding zero is an unbind that succeeds and a real buffer
/// cannot be honoured.
fn bind_transform_feedback_buffer(
    index: GLuint,
    buffer: GLuint,
    offset: GLintptr,
    size: GLsizeiptr,
    ranged: bool,
    func: &str,
) {
    if crate::REPORT_ES2 {
        if buffer != 0 {
            context::set_error_no_ctx(GL_INVALID_OPERATION, func);
        }
        return;
    }
    let Some(c) = context::current() else { return };
    super::tf::bind_buffer(c, index, buffer, offset, size, ranged, func);
}

/// glBindBufferBase / glBindBufferRange for GL_UNIFORM_BUFFER (ES 3.0
/// 2.10.1.1): the indexed point records the buffer and range, and the
/// generic GL_UNIFORM_BUFFER binding takes the buffer too (through
/// glBindBuffer, which creates a generated name and refuses an unknown one).
/// `size` 0 is the whole buffer.
fn bind_uniform_buffer(index: GLuint, buffer: GLuint, offset: GLintptr, size: GLsizeiptr, func: &str) {
    if index as usize >= context::MAX_UNIFORM_BUFFER_BINDINGS {
        context::set_error_no_ctx(GL_INVALID_VALUE, func);
        return;
    }
    // SAFETY: a plain GL call; it records its own errors.
    unsafe { super::buffer::glBindBuffer(GL_UNIFORM_BUFFER, buffer) };
    let Some(c) = context::current() else { return };
    /* the binding holds the name's slot (gl/names.rs) */
    let buffer = match (buffer, super::names::slot_of(c, super::names::Kind::Buffer, buffer)) {
        (0, _) => 0,
        (_, Some(s)) if c.bound_uniform_buffer == s => s,
        /* glBindBuffer refused the name */
        _ => return,
    };
    let new = context::UboBinding { buffer, offset, size };
    let old = core::mem::replace(&mut context::uniform_buffers(c)[index as usize], new).buffer;
    /* a deleted buffer only this point held goes now */
    if old != 0 && old != buffer {
        super::tf::release_slot(c, old);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glBindBufferRange(
    target: GLenum,
    index: GLuint,
    buffer: GLuint,
    offset: GLintptr,
    size: GLsizeiptr,
) {
    gl_trace!(glBindBufferRange);
    const FUNC: &str = "glBindBufferRange";
    if !indexed_buffer_target(target) {
        context::set_error_no_ctx(GL_INVALID_ENUM, FUNC);
        return;
    }
    if offset < 0 || size <= 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return;
    }
    if target == GL_UNIFORM_BUFFER {
        /* GL_UNIFORM_BUFFER_OFFSET_ALIGNMENT is 4 (state.rs) */
        if offset % 4 != 0 {
            context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
            return;
        }
        bind_uniform_buffer(index, buffer, offset, size, FUNC);
        return;
    }
    bind_transform_feedback_buffer(index, buffer, offset, size, true, FUNC);
}

#[no_mangle]
pub unsafe extern "C" fn glGetBufferParameteri64v(target: GLenum, pname: GLenum, params: *mut GLint64) {
    gl_trace!(glGetBufferParameteri64v);
    let Some(c) = context::current() else { return };
    if params.is_null() {
        return;
    }
    /* the value whole (the 32-bit query clamps it), and nothing written on
     * an error: it went through glGetBufferParameteriv and wrote 0 then */
    if let Some(v) = super::buffer::buffer_parameter(c, target, pname, "glGetBufferParameteri64v") {
        // SAFETY: params is valid for one GLint64 (GL contract), not
        // necessarily aligned.
        util::app_put(params, v as GLint64);
    }
}

/* ---------------------------------------------------- glClearBuffer* (4.2.3)
 * The same pending-clear the ES 2.0 path records, addressed per buffer. The
 * clear values are context state, so they are put back afterwards: unlike
 * glClear, these calls do not change them.
 */

/// glClearBuffer{f,i,ui}v's argument rules (ES 3.0 4.2.3), in the order
/// dEQP checks them: a buffer the command does not take is GL_INVALID_ENUM
/// before anything is said about the draw buffer; then GL_COLOR takes a
/// draw buffer below GL_MAX_DRAW_BUFFERS and the others take 0 only
/// (GL_INVALID_VALUE). The draw-buffer test came first until 2026-09-24, so
/// glClearBufferfv(GL_STENCIL, 1, ..) was GL_INVALID_VALUE. Last, the
/// framebuffer must be complete ([`clear_target_complete`]).
fn clear_buffer_args_ok(c: &mut GlContext, buffer: GLenum, drawbuffer: GLint, takes: &[GLenum], func: &str) -> bool {
    if !takes.contains(&buffer) {
        c.set_error(GL_INVALID_ENUM, func);
        return false;
    }
    let ok = if buffer == GL_COLOR {
        (0..context::max_draw_buffers() as GLint).contains(&drawbuffer)
    } else {
        drawbuffer == 0
    };
    if !ok {
        c.set_error(GL_INVALID_VALUE, func);
        return false;
    }
    clear_target_complete(c, func)
}

/// The arguments being right, the framebuffer must be complete (ES 3.0
/// 4.4.4.4): else GL_INVALID_FRAMEBUFFER_OPERATION, before the draw buffer's
/// kind is looked at (its GL_INVALID_OPERATION) and with nothing cleared. The
/// check glClear makes (`state::draw_framebuffer_complete`).
fn clear_target_complete(c: &mut GlContext, func: &str) -> bool {
    if !super::state::draw_framebuffer_complete(c) {
        c.set_error(GL_INVALID_FRAMEBUFFER_OPERATION, func);
        return false;
    }
    true
}

/// The kind of colour image draw buffer `drawbuffer` of the bound framebuffer
/// writes; `None` when it writes none (GL_NONE, no attachment, no storage),
/// where a clear is no error and clears nothing.
fn clear_image_kind(c: &GlContext, drawbuffer: GLint) -> Option<ColorKind> {
    framebuffer::draw_buffer_image_format(c, drawbuffer as usize).map(framebuffer::color_kind)
}

/// glClearBufferiv / glClearBufferuiv on GL_COLOR (ES 3.0 4.2.3): the draw
/// buffer must hold integers of that signedness, else GL_INVALID_OPERATION.
/// The four values travel as raw bits in the pending clear's colour
/// (`GlesDraw::clear_rgba` of an integer target), and the clear colour of the
/// context is put back.
fn clear_color_integer(c: &mut GlContext, drawbuffer: GLint, want: ColorKind, bits: [u32; 4], func: &str) {
    match clear_image_kind(c, drawbuffer) {
        Some(k) if k == want => {}
        Some(_) => {
            c.set_error(GL_INVALID_OPERATION, func);
            return;
        }
        None => return,
    }
    let save = c.clear_color;
    c.clear_color = bits.map(f32::from_bits);
    // SAFETY: a plain GL call, on the current context.
    super::draw::with_clear_target(drawbuffer as u32, || unsafe { super::state::glClear(GL_COLOR_BUFFER_BIT) });
    if let Some(c) = context::current() {
        c.clear_color = save;
    }
}

#[no_mangle]
pub unsafe extern "C" fn glClearBufferfv(buffer: GLenum, drawbuffer: GLint, value: *const GLfloat) {
    gl_trace!(glClearBufferfv);
    const FUNC: &str = "glClearBufferfv";
    let Some(c) = context::current() else { return };
    if value.is_null() {
        return;
    }
    if !clear_buffer_args_ok(c, buffer, drawbuffer, &[GL_COLOR, GL_DEPTH], FUNC) {
        return;
    }
    /* GL_COLOR clears draw buffer `drawbuffer` alone: the draw record says
     * which (`GlesDraw::clear_target_mask`). Until 2026-09-24 a draw buffer
     * above 0 was dropped here and drawbuffer 0 cleared every target. */
    /* The state to put back is read out of the context before the nested entry
     * points take the context themselves. */
    match buffer {
        GL_COLOR => {
            /* ES 3.0 4.2.3: the float form clears a fixed or float buffer,
             * one of another kind being GL_INVALID_OPERATION, and a draw
             * buffer that is GL_NONE or has no image is no error and clears
             * nothing, as in the integer forms (`clear_color_integer`).
             * Until 2026-11-26 only Some(non-float) was refused here, so
             * glClearBufferfv of a GL_NONE draw buffer still cleared that
             * render target through with_clear_target. */
            match clear_image_kind(c, drawbuffer) {
                Some(ColorKind::Float) => {}
                Some(_) => {
                    c.set_error(GL_INVALID_OPERATION, FUNC);
                    return;
                }
                None => return,
            }
            let save = c.clear_color;
            // SAFETY: value points at four GLfloats (GL contract), unaligned.
            let v =
                [util::app_get(value, 0), util::app_get(value, 1), util::app_get(value, 2), util::app_get(value, 3)];
            super::state::glClearColor(v[0], v[1], v[2], v[3]);
            super::draw::with_clear_target(drawbuffer as u32, || super::state::glClear(GL_COLOR_BUFFER_BIT));
            super::state::glClearColor(save[0], save[1], save[2], save[3]);
        }
        GL_DEPTH => {
            let save = c.clear_depth;
            // SAFETY: value points at one GLfloat (GL contract), unaligned.
            super::state::glClearDepthf(util::app_get(value, 0));
            super::state::glClear(GL_DEPTH_BUFFER_BIT);
            super::state::glClearDepthf(save);
        }
        _ => c.set_error(GL_INVALID_ENUM, FUNC),
    }
}

#[no_mangle]
pub unsafe extern "C" fn glClearBufferiv(buffer: GLenum, drawbuffer: GLint, value: *const GLint) {
    gl_trace!(glClearBufferiv);
    const FUNC: &str = "glClearBufferiv";
    let Some(c) = context::current() else { return };
    if value.is_null() {
        return;
    }
    if !clear_buffer_args_ok(c, buffer, drawbuffer, &[GL_COLOR, GL_STENCIL], FUNC) {
        return;
    }
    match buffer {
        GL_STENCIL => {
            let save = c.clear_stencil;
            // SAFETY: value points at one GLint (GL contract), unaligned.
            super::state::glClearStencil(util::app_get(value, 0));
            super::state::glClear(GL_STENCIL_BUFFER_BIT);
            super::state::glClearStencil(save);
        }
        GL_COLOR => {
            // SAFETY: value points at four GLints (GL contract), unaligned.
            let v = [0, 1, 2, 3].map(|i| util::app_get(value, i) as u32);
            clear_color_integer(c, drawbuffer, ColorKind::Int, v, FUNC);
        }
        _ => c.set_error(GL_INVALID_ENUM, FUNC),
    }
}

#[no_mangle]
pub unsafe extern "C" fn glClearBufferuiv(buffer: GLenum, drawbuffer: GLint, value: *const GLuint) {
    gl_trace!(glClearBufferuiv);
    let Some(c) = context::current() else { return };
    if value.is_null() {
        return;
    }
    if !clear_buffer_args_ok(c, buffer, drawbuffer, &[GL_COLOR], "glClearBufferuiv") {
        return;
    }
    // SAFETY: value points at four GLuints (GL contract), unaligned.
    let v = [0, 1, 2, 3].map(|i| util::app_get(value, i));
    clear_color_integer(c, drawbuffer, ColorKind::Uint, v, "glClearBufferuiv");
}

#[no_mangle]
pub unsafe extern "C" fn glClearBufferfi(buffer: GLenum, drawbuffer: GLint, depth: GLfloat, stencil: GLint) {
    gl_trace!(glClearBufferfi);
    const FUNC: &str = "glClearBufferfi";
    let Some(c) = context::current() else { return };
    if buffer != GL_DEPTH_STENCIL {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if drawbuffer != 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if !clear_target_complete(c, FUNC) {
        return;
    }
    let (sd, ss) = (c.clear_depth, c.clear_stencil);
    super::state::glClearDepthf(depth);
    super::state::glClearStencil(stencil);
    super::state::glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
    super::state::glClearDepthf(sd);
    super::state::glClearStencil(ss);
}

/* The 64-bit and indexed state queries live in `state`: they need its
 * per-pname value count, and writing one GLint64 for a pname that yields four
 * smashed the caller's stack (GL_COLOR_WRITEMASK). */

/* ------------------------------------------------------------ programs ---- */

#[no_mangle]
pub unsafe extern "C" fn glGetUniformuiv(program: GLuint, location: GLint, params: *mut GLuint) {
    gl_trace!(glGetUniformuiv);
    // SAFETY: params is the application's array, forwarded unchanged; the
    // signed and unsigned forms have the same storage.
    super::program::glGetUniformiv(program, location, params as *mut GLint);
}

/// ES 3.0 3.9.2: the location of the fragment output variable `name` of
/// the linked `program` -- an element of an array output (`o[1]`) or the
/// array's own name, which is its first element, included -- and -1 for a
/// name that is no output of it. The program's fragment shader's
/// reflection answers ([`crate::shaderc::fragment_outputs`]), so a GLSL ES
/// 1.00 program, which declares no output, answers -1 for every name, the
/// built-ins `gl_FragColor` and `gl_FragData` included.
#[no_mangle]
pub unsafe extern "C" fn glGetFragDataLocation(program: GLuint, name: *const GLchar) -> GLint {
    gl_trace!(glGetFragDataLocation);
    if !program_exists(program, "glGetFragDataLocation") {
        return -1;
    }
    /* ES 3.0 2.12.5: only a linked program has locations to ask about */
    let Some(p) = context::current().and_then(|c| c.program_ref(program)).filter(|p| p.linked) else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, "glGetFragDataLocation");
        return -1;
    };
    if name.is_null() {
        return -1;
    }
    // SAFETY: name is a NUL-terminated string (GL contract).
    let name = util::cstr_bytes(name);
    crate::shaderc::fragment_outputs(&p.rfs).iter().find_map(|o| o.location_of(name)).map_or(-1, GLint::from)
}

/// The name check of the program-binary calls (ES 3.0 2.12.1): true for a
/// program; otherwise the error is recorded, GL_INVALID_OPERATION for a
/// shader's name and GL_INVALID_VALUE for a name that is neither. A
/// `report-es2` build keeps [`program_exists`] (GL_INVALID_OPERATION for
/// every name).
fn binary_call_program(program: GLuint, func: &str) -> bool {
    if crate::REPORT_ES2 {
        return program_exists(program, func);
    }
    let Some(c) = context::current() else {
        context::set_error_no_ctx(GL_INVALID_OPERATION, func);
        return false;
    };
    if c.program_ref(program).is_some() {
        return true;
    }
    let e = super::program::not_a_program(c, program);
    c.set_error(e, func);
    false
}

#[no_mangle]
pub unsafe extern "C" fn glProgramParameteri(program: GLuint, pname: GLenum, value: GLint) {
    gl_trace!(glProgramParameteri);
    const FUNC: &str = "glProgramParameteri";
    if !binary_call_program(program, FUNC) {
        return;
    }
    if pname != GL_PROGRAM_BINARY_RETRIEVABLE_HINT {
        context::set_error_no_ctx(GL_INVALID_ENUM, FUNC);
        return;
    }
    if value != GL_TRUE as GLint && value != GL_FALSE as GLint {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* stored for glGetProgramiv (dEQP state_query.shader.program_binary);
     * it changes nothing else: every linked program keeps its binary
     * whatever the hint (docs/notes/es3-program-binary.md (a)) */
    if let Some(c) = context::current() {
        super::program::set_binary_retrievable_hint(c.group, program, value == GL_TRUE as GLint);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glGetProgramBinary(
    program: GLuint,
    bufSize: GLsizei,
    length: *mut GLsizei,
    binaryFormat: *mut GLenum,
    binary: *mut GLvoid,
) {
    gl_trace!(glGetProgramBinary);
    const FUNC: &str = "glGetProgramBinary";
    if !binary_call_program(program, FUNC) {
        if !crate::REPORT_ES2 {
            // SAFETY: length is null or valid for one GLsizei (GL contract).
            util::app_put(length, 0);
        }
        return;
    }
    #[cfg(not(feature = "report-es2"))]
    if let Some(c) = context::current() {
        // SAFETY: the application's pointers, as the GL contract gives them.
        super::program_binary::get(c, program, bufSize, length, binaryFormat, binary);
    }
    #[cfg(feature = "report-es2")]
    {
        /* ES 2.0 has no binary formats: there is no binary to hand out
         * whatever the buffer, so this is the answer for every bufSize (dEQP
         * negative_api.shader.get_program_binary asks with 0, length - 1 and
         * on an unlinked program, and expects it each time). */
        let _ = (bufSize, binaryFormat, binary);
        // SAFETY: length is null or valid for one GLsizei (GL contract).
        util::app_put(length, 0);
        context::set_error_no_ctx(GL_INVALID_OPERATION, FUNC);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glProgramBinary(
    program: GLuint,
    binaryFormat: GLenum,
    binary: *const GLvoid,
    length: GLsizei,
) {
    gl_trace!(glProgramBinary);
    const FUNC: &str = "glProgramBinary";
    if !binary_call_program(program, FUNC) {
        return;
    }
    if length < 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, FUNC);
        return;
    }
    #[cfg(feature = "report-es2")]
    {
        let _ = (binaryFormat, binary);
        context::set_error_no_ctx(GL_INVALID_ENUM, FUNC); /* no format is accepted */
    }
    #[cfg(not(feature = "report-es2"))]
    {
        let Some(c) = context::current() else {
            return;
        };
        /* An unknown format changes nothing (ES 3.0 2.5: a command that
         * raises an error has no other effect), so a linked program stays
         * linked. Mesa's _mesa_ProgramBinary drops the link before this
         * check; we deliberately do not (docs/notes/es3-program-binary.md
         * (d) 3). */
        if binaryFormat != super::program_binary::GL_PROGRAM_BINARY_FORMAT_YAKOGL {
            c.set_error(GL_INVALID_ENUM, FUNC);
            return;
        }
        /* ES 3.0 2.15.2: not the program of an active transform feedback
         * object, paused or not */
        if super::tf::program_in_use(c, program) {
            c.set_error(GL_INVALID_OPERATION, FUNC);
            return;
        }
        let bytes: &[u8] = if binary.is_null() {
            &[]
        } else {
            // SAFETY: the application's binary of `length` bytes (GL contract).
            core::slice::from_raw_parts(binary.cast::<u8>(), length as usize)
        };
        /* 2.12.4: a binary that does not load sets LINK_STATUS to FALSE and
         * an info log, and raises no error */
        let _ = super::program_binary::load(c, program, bytes);
    }
}

/// The query slots of context slot `index` in use: the generated names, and
/// the deleted objects that are still active.
#[cfg(any(test, feature = "testutil"))]
pub(super) fn queries_in_use(index: u8) -> usize {
    queries(index)[1..].iter().filter(|q| q.used || q.held).count()
}

/// The sampler objects of share group `group` in use, a deleted one that a
/// context still has bound too.
#[cfg(any(test, feature = "testutil"))]
pub(super) fn samplers_in_use(group: u8) -> usize {
    samplers(group)[1..].iter().filter(|s| s.live()).count()
}

/// The sync objects in use.
#[cfg(any(test, feature = "testutil"))]
pub(super) fn syncs_in_use() -> usize {
    syncs().iter().filter(|s| s.used).count()
}

/// Unit tests: empty the object pools and the sync table (process-global, like
/// the C's statics). `testutil::TestGl` does not know about this module, so the
/// tests below call this themselves.
#[cfg(any(test, feature = "testutil"))]
pub(crate) fn reset_for_tests() {
    // SAFETY: tests holding a TestGl are serialised.
    unsafe {
        *QUERIES.get() = [[Es3Name::FREE; MAX_QUERIES]; MAX_CONTEXTS];
        *QSTATE.get() = [[Es3Query::NONE; MAX_QUERIES]; MAX_CONTEXTS];
        *HANDLE_KICK.get() = [0; backend::GLES_QUERY_HANDLES as usize];
        *SAMPLERS.get() = [[Es3Sampler::FREE; MAX_SAMPLERS]; MAX_SHARE_GROUPS];
        *BOUND_SAMPLER.get() = [[0; CAP_COMBINED_TEXTURE_UNITS]; MAX_CONTEXTS];
        super::tf::reset_for_tests();
        *SYNCS.get() = [Es3Sync { used: false, group: 0, kick: 0 }; MAX_SYNCS];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gl::program::glCreateProgram;
    use crate::gl::program::{
        glGetActiveUniformBlockName, glGetActiveUniformBlockiv, glGetActiveUniformsiv, glGetUniformBlockIndex,
        glGetUniformIndices, glUniformBlockBinding,
    };
    use crate::gl::state::{glClearColor, glClearDepthf, glClearStencil, glGetError};
    use crate::testutil::TestGl;

    /// A fresh context with this module's pools empty.
    fn fresh() -> TestGl {
        let gl = TestGl::new(8, 8);
        reset_for_tests();
        gl
    }

    fn gen1(f: unsafe extern "C" fn(GLsizei, *mut GLuint)) -> GLuint {
        let mut h = 0;
        // SAFETY: room for one name.
        unsafe { f(1, &mut h) };
        assert_ne!(h, 0);
        h
    }

    fn gen_query() -> GLuint {
        gen1(glGenQueries)
    }

    fn gen_feedback() -> GLuint {
        gen1(glGenTransformFeedbacks)
    }

    fn gen_sampler() -> GLuint {
        gen1(glGenSamplers)
    }

    /* ---- queries ---- */

    #[test]
    fn query_names_are_distinct_and_run_out_as_zeroes() {
        let gl = fresh();
        let mut names = [7u32; MAX_QUERIES + 1];
        // SAFETY: room for every name asked for.
        unsafe { glGenQueries(names.len() as GLsizei, names.as_mut_ptr()) };
        /* 0 is the reserved name: MAX_QUERIES - 1 names exist */
        assert!(names[..MAX_QUERIES - 1].iter().all(|&n| n != 0));
        for (i, n) in names[..MAX_QUERIES - 1].iter().enumerate() {
            assert!(!names[..i].contains(n));
        }
        assert_eq!(names[MAX_QUERIES - 1..], [0, 0]);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn query_gen_and_delete_reject_a_negative_count_and_tolerate_null() {
        let gl = fresh();
        let mut n = 55;
        // SAFETY: nothing is written for n < 0; null is tolerated.
        unsafe {
            glGenQueries(-1, &mut n);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glDeleteQueries(-1, &n);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGenQueries(2, core::ptr::null_mut());
            glDeleteQueries(2, core::ptr::null());
        }
        assert_eq!(n, 55);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn a_query_name_is_an_object_only_after_begin_query() {
        let gl = fresh();
        let q = gen_query();
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glIsQuery(q), GL_FALSE_B, "a generated name is not yet an object");
            glBeginQuery(GL_ANY_SAMPLES_PASSED, q);
            /* the name became an object, and the counting is refused: the
             * plain mock backend counts no samples (no query_begin) */
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            assert_eq!(glIsQuery(q), GL_TRUE_B);
            glDeleteQueries(1, &q);
            assert_eq!(glIsQuery(q), GL_FALSE_B);
            assert_eq!(glIsQuery(0), GL_FALSE_B);
            assert_eq!(glIsQuery(GLuint::MAX), GL_FALSE_B);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn begin_query_checks_the_target_before_the_name() {
        let gl = fresh();
        let q = gen_query();
        // SAFETY: plain GL calls.
        unsafe {
            glBeginQuery(GL_TRIANGLES, q);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            assert_eq!(glIsQuery(q), GL_FALSE_B, "a rejected target does not create the object");
            glBeginQuery(GL_ANY_SAMPLES_PASSED, q + 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "not a generated name");
            glBeginQuery(GL_ANY_SAMPLES_PASSED_CONSERVATIVE, 0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glBeginQuery(GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN, MAX_QUERIES as GLuint);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
    }

    #[test]
    fn end_query_and_the_object_query_refuse() {
        let gl = fresh();
        // SAFETY: plain GL calls; the output pointer is null.
        unsafe {
            glEndQuery(GL_POINTS);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glEndQuery(GL_ANY_SAMPLES_PASSED);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "no query was ever active");
            glGetQueryObjectuiv(1, GL_CURRENT_QUERY, core::ptr::null_mut());
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glGetQueryObjectuiv(1, GL_QUERY_RESULT, core::ptr::null_mut());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glGetQueryObjectuiv(1, GL_QUERY_RESULT_AVAILABLE, core::ptr::null_mut());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
    }

    #[test]
    fn get_queryiv_answers_that_no_query_is_active() {
        let gl = fresh();
        let mut v = 9;
        // SAFETY: room for one value; null is tolerated.
        unsafe {
            glGetQueryiv(GL_ANY_SAMPLES_PASSED, GL_CURRENT_QUERY, &mut v);
            assert_eq!(v, 0);
            assert_eq!(gl.error(), GL_NO_ERROR);
            glGetQueryiv(GL_ANY_SAMPLES_PASSED, GL_CURRENT_QUERY, core::ptr::null_mut());
            assert_eq!(gl.error(), GL_NO_ERROR);
            v = 9;
            glGetQueryiv(GL_TRIANGLES, GL_CURRENT_QUERY, &mut v);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glGetQueryiv(GL_ANY_SAMPLES_PASSED, GL_QUERY_RESULT, &mut v);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            assert_eq!(v, 9, "a rejected query writes nothing");
        }
    }

    /* ---- occlusion queries (docs/es3/occlusion-query.md section 8) ---- */

    /// The ES 2.0 report refuses the occlusion targets even on a backend
    /// that counts samples, exactly as it did before the backends did.
    #[cfg(feature = "report-es2")]
    #[test]
    fn es2_report_refuses_occlusion_on_a_counting_backend() {
        let gl = fresh();
        gl.backend_counts_samples();
        let q = gen_query();
        // SAFETY: plain GL calls.
        unsafe {
            glBeginQuery(GL_ANY_SAMPLES_PASSED, q);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glBeginQuery(GL_ANY_SAMPLES_PASSED_CONSERVATIVE, q);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glEndQuery(GL_ANY_SAMPLES_PASSED);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
        assert!(gl.query_calls().is_empty(), "the backend never hears of it");
    }

    #[cfg(not(feature = "report-es2"))]
    mod occlusion {
        use super::*;
        use crate::gl::draw::glDrawArrays;
        use crate::gl::program::glUseProgram;
        use crate::gl::state::{glClear, glFinish, glFlush};
        use crate::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
        use crate::testutil::QueryCall;

        static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];

        /// A fresh context on the sample-counting mock backend, with a
        /// program and a client array ready for [`tri`].
        fn counting() -> TestGl {
            let gl = fresh();
            gl.backend_counts_samples();
            let p = gl.program("passthrough.vert", "uniform_color.frag");
            // SAFETY: plain GL calls; TRI is a static.
            unsafe {
                glUseProgram(p);
                glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const GLvoid);
                glEnableVertexAttribArray(0);
            }
            gl.clear_recordings();
            gl
        }

        fn tri(gl: &TestGl) {
            // SAFETY: the array `counting` set up is a static.
            unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
            assert_eq!(gl.error(), GL_NO_ERROR);
        }

        fn handle(gl: &TestGl, q: GLuint) -> u32 {
            gl.ctx().index as u32 * MAX_QUERIES as u32 + q
        }

        fn object(q: GLuint, pname: GLenum) -> GLuint {
            let mut v = 77;
            // SAFETY: room for one value.
            unsafe { glGetQueryObjectuiv(q, pname, &mut v) };
            v
        }

        fn current(target: GLenum) -> GLuint {
            let mut v = -1;
            // SAFETY: room for one value.
            unsafe { glGetQueryiv(target, GL_CURRENT_QUERY, &mut v) };
            v as GLuint
        }

        /// The per-draw field: a draw recorded while the query is active
        /// carries its handle, one before or after it carries 0.
        ///
        /// Deliberate break: drop the `occlusion_query` line in
        /// `build_common` and the middle draw carries 0.
        #[test]
        fn a_draw_inside_the_query_carries_its_handle_and_one_outside_none() {
            let gl = counting();
            let q = gen_query();
            tri(&gl);
            // SAFETY: plain GL calls.
            unsafe { glBeginQuery(GL_ANY_SAMPLES_PASSED, q) };
            assert_eq!(gl.error(), GL_NO_ERROR);
            // SAFETY: plain GL call.
            assert_eq!(unsafe { glIsQuery(q) }, GL_TRUE_B);
            assert_eq!((current(GL_ANY_SAMPLES_PASSED), current(GL_ANY_SAMPLES_PASSED_CONSERVATIVE)), (q, 0));
            tri(&gl);
            // SAFETY: plain GL call.
            unsafe { glEndQuery(GL_ANY_SAMPLES_PASSED) };
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(current(GL_ANY_SAMPLES_PASSED), 0);
            tri(&gl);
            let h = handle(&gl, q);
            let seen: Vec<u32> = gl.draws().iter().map(|r| r.draw.occlusion_query).collect();
            assert_eq!(seen, [0, h, 0]);
            assert_eq!(
                gl.query_calls(),
                [QueryCall::Begin { handle: h, flushes: 0 }, QueryCall::End { handle: h, flushes: 0 }]
            );
        }

        /// RESULT_AVAILABLE submits the open kick once and then answers
        /// from the kick model; RESULT is a boolean (two draws of 7 samples
        /// answer 1, not 14) read from the backend once.
        ///
        /// Deliberate breaks: skip the flush in `submitted_kick` and the
        /// first poll leaves `flushes` at 0 (and dEQP's poll without a
        /// glFlush would spin); return the count instead of `!= 0` and the
        /// result reads 14; drop `has_result` and a second Result call is
        /// recorded.
        #[test]
        fn availability_flushes_once_and_the_result_is_a_cached_boolean() {
            let gl = counting();
            gl.set_draw_samples(7);
            let q = gen_query();
            // SAFETY: plain GL calls.
            unsafe { glBeginQuery(GL_ANY_SAMPLES_PASSED, q) };
            tri(&gl);
            tri(&gl);
            // SAFETY: plain GL call.
            unsafe { glEndQuery(GL_ANY_SAMPLES_PASSED) };
            let f0 = gl.flushes();
            assert_eq!(object(q, GL_QUERY_RESULT_AVAILABLE), GL_FALSE, "the kick is still running");
            assert_eq!(gl.flushes(), f0 + 1, "the poll submitted the kick being recorded");
            assert_eq!(object(q, GL_QUERY_RESULT_AVAILABLE), GL_FALSE);
            assert_eq!(gl.flushes(), f0 + 1, "a submitted kick is not submitted again");
            // SAFETY: plain GL call.
            unsafe { glFinish() };
            assert_eq!(object(q, GL_QUERY_RESULT_AVAILABLE), GL_TRUE);
            assert_eq!(object(q, GL_QUERY_RESULT), 1);
            assert_eq!(object(q, GL_QUERY_RESULT), 1);
            assert_eq!(gl.error(), GL_NO_ERROR);
            let results = gl.query_calls().iter().filter(|c| matches!(c, QueryCall::Result { .. })).count();
            assert_eq!(results, 1, "the answer is cached");
        }

        /// RESULT without a glFinish submits and waits; no sample passing
        /// answers 0. The mock faults a result read while a kick holding a
        /// counted draw is pending, so the wait is proven, not assumed.
        ///
        /// Deliberate break: drop `wait_for_kick` from `occlusion_result`
        /// and the mock reports the early read.
        #[test]
        fn the_result_waits_for_its_kick_and_nothing_passed_is_false() {
            let gl = counting();
            gl.set_draw_samples(0);
            let q = gen_query();
            // SAFETY: plain GL calls.
            unsafe {
                glBeginQuery(GL_ANY_SAMPLES_PASSED_CONSERVATIVE, q);
                tri(&gl);
                glEndQuery(GL_ANY_SAMPLES_PASSED_CONSERVATIVE);
            }
            let (f0, w0) = (gl.flushes(), gl.finishes());
            assert_eq!(object(q, GL_QUERY_RESULT), 0);
            assert_eq!((gl.flushes(), gl.finishes()), (f0 + 1, w0 + 1));
            assert_eq!(object(q, GL_QUERY_RESULT_AVAILABLE), GL_TRUE);
        }

        /// A query whose draws went out in an earlier kick, ended with
        /// nothing recorded since, waits for that kick: the flush at the
        /// poll submits nothing, so the kick to wait for is the last one
        /// submitted. A query that counted no draw at all is available at
        /// once and false.
        ///
        /// Deliberate break: keep `end_kick` when the flush submitted
        /// nothing and the result waits on a kick that never runs (finish
        /// is called, but AVAILABLE stays false before it).
        #[test]
        fn a_query_whose_draws_were_flushed_waits_for_that_kick() {
            let gl = counting();
            gl.set_draw_samples(1);
            let q = gen_query();
            // SAFETY: plain GL calls.
            unsafe {
                glBeginQuery(GL_ANY_SAMPLES_PASSED, q);
                tri(&gl);
                glFlush();
                glEndQuery(GL_ANY_SAMPLES_PASSED);
            }
            let k = gl.kick_id() - 1;
            assert!(gl.kick_pending(k));
            assert_eq!(object(q, GL_QUERY_RESULT_AVAILABLE), GL_FALSE);
            gl.complete_kicks(k);
            assert_eq!(object(q, GL_QUERY_RESULT_AVAILABLE), GL_TRUE);
            assert_eq!(object(q, GL_QUERY_RESULT), 1);

            let empty = gen_query();
            // SAFETY: plain GL calls.
            unsafe {
                glBeginQuery(GL_ANY_SAMPLES_PASSED, empty);
                glEndQuery(GL_ANY_SAMPLES_PASSED);
            }
            assert_eq!(object(empty, GL_QUERY_RESULT_AVAILABLE), GL_TRUE);
            assert_eq!(object(empty, GL_QUERY_RESULT), 0);
            assert_eq!(gl.error(), GL_NO_ERROR);
        }

        /// One query over three kicks: each kick's draws carry the handle,
        /// one wait covers them all (kicks complete in order).
        #[test]
        fn a_query_spans_kicks() {
            let gl = counting();
            gl.set_draw_samples(2);
            let q = gen_query();
            // SAFETY: plain GL calls.
            unsafe {
                glBeginQuery(GL_ANY_SAMPLES_PASSED, q);
                tri(&gl);
                glFlush();
                tri(&gl);
                glFlush();
                tri(&gl);
                glEndQuery(GL_ANY_SAMPLES_PASSED);
            }
            let d = gl.draws();
            let h = handle(&gl, q);
            assert!(d.iter().all(|r| r.draw.occlusion_query == h));
            assert_eq!(d.iter().map(|r| r.kick).collect::<Vec<_>>(), [d[0].kick, d[0].kick + 1, d[0].kick + 2]);
            assert_eq!(object(q, GL_QUERY_RESULT), 1);
        }

        /// dEQP negative_api.fragment.begin_query / end_query: the two
        /// occlusion targets are one binding point; TF primitives is its
        /// own; a query keeps the target of its first Begin.
        ///
        /// Deliberate breaks: look the active query up by exact target in
        /// glBeginQuery and Begin(CONSERVATIVE) succeeds while ANY is
        /// active; drop the target check in glEndQuery and
        /// End(CONSERVATIVE) ends the ANY query.
        #[test]
        fn the_two_occlusion_targets_share_one_binding_point() {
            let gl = counting();
            let (a, b, c) = (gen_query(), gen_query(), gen_query());
            // SAFETY: plain GL calls.
            unsafe {
                glBeginQuery(GL_ANY_SAMPLES_PASSED, a);
                assert_eq!(gl.error(), GL_NO_ERROR);
                glBeginQuery(GL_ANY_SAMPLES_PASSED, b);
                assert_eq!(gl.error(), GL_INVALID_OPERATION);
                glBeginQuery(GL_ANY_SAMPLES_PASSED_CONSERVATIVE, b);
                assert_eq!(gl.error(), GL_INVALID_OPERATION, "aliases ANY_SAMPLES_PASSED");
                glBeginQuery(GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN, b);
                assert_eq!(gl.error(), GL_NO_ERROR, "a target of its own");
                glBeginQuery(GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN, c);
                assert_eq!(gl.error(), GL_INVALID_OPERATION);
                glEndQuery(GL_ANY_SAMPLES_PASSED_CONSERVATIVE);
                assert_eq!(gl.error(), GL_INVALID_OPERATION, "the active query is of the other target");
                assert_eq!(current(GL_ANY_SAMPLES_PASSED), a, "and it is still active");
                glEndQuery(GL_ANY_SAMPLES_PASSED);
                glEndQuery(GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN);
                assert_eq!(gl.error(), GL_NO_ERROR);
                glEndQuery(GL_ANY_SAMPLES_PASSED);
                assert_eq!(gl.error(), GL_INVALID_OPERATION, "nothing active");

                glBeginQuery(GL_ANY_SAMPLES_PASSED, a);
                glBeginQuery(GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN, a);
                assert_eq!(gl.error(), GL_INVALID_OPERATION, "already active");
                glEndQuery(GL_ANY_SAMPLES_PASSED);
                glBeginQuery(GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN, a);
                assert_eq!(gl.error(), GL_INVALID_OPERATION, "a is an ANY_SAMPLES_PASSED query");
                glBeginQuery(GL_ANY_SAMPLES_PASSED_CONSERVATIVE, a);
                assert_eq!(gl.error(), GL_INVALID_OPERATION, "of the other occlusion target too");
                glBeginQuery(GL_ANY_SAMPLES_PASSED, 0);
                assert_eq!(gl.error(), GL_INVALID_OPERATION);
            }
        }

        /// dEQP negative_api.state.get_query_objectuiv: an active query has
        /// no result, and nothing is written.
        #[test]
        fn an_active_query_has_no_result() {
            let gl = counting();
            let q = gen_query();
            // SAFETY: plain GL calls.
            unsafe { glBeginQuery(GL_ANY_SAMPLES_PASSED, q) };
            assert_eq!(object(q, GL_QUERY_RESULT), 77);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            assert_eq!(object(q, GL_QUERY_RESULT_AVAILABLE), 77);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            // SAFETY: plain GL call.
            unsafe { glEndQuery(GL_ANY_SAMPLES_PASSED) };
            assert_eq!(object(q, GL_QUERY_RESULT), 0);
            assert_eq!(gl.error(), GL_NO_ERROR);
        }

        /// A deleted active query counts until glEndQuery; the name generated
        /// again and begun again then waits for the kick that still holds the old use's
        /// draws before the backend resets the counter (the mock faults a
        /// begin while such a kick is pending).
        ///
        /// Deliberate break: skip `settle_handle` in glBeginQuery and the
        /// mock reports query_begin with the kick pending.
        #[test]
        fn a_deleted_active_query_keeps_its_handle_which_waits_before_reuse() {
            let gl = counting();
            gl.set_draw_samples(1);
            let q = gen_query();
            // SAFETY: plain GL calls.
            unsafe {
                glBeginQuery(GL_ANY_SAMPLES_PASSED, q);
                tri(&gl);
                glDeleteQueries(1, &q);
                assert_eq!(gl.error(), GL_NO_ERROR);
                assert_eq!(current(GL_ANY_SAMPLES_PASSED), q);
                assert_eq!(glIsQuery(q), GL_FALSE_B);
            }
            tri(&gl);
            assert_eq!(gl.draws().last().unwrap().draw.occlusion_query, handle(&gl, q), "still counting");
            // SAFETY: plain GL call.
            unsafe { glEndQuery(GL_ANY_SAMPLES_PASSED) };
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(gen_query(), q, "the name comes back");
            let (f0, w0) = (gl.flushes(), gl.finishes());
            // SAFETY: plain GL call.
            unsafe { glBeginQuery(GL_ANY_SAMPLES_PASSED, q) };
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!((gl.flushes(), gl.finishes()), (f0 + 1, w0 + 1), "the old use's kick ran first");
            /* the same name in use again with nothing pending: no wait */
            // SAFETY: plain GL calls.
            unsafe { glEndQuery(GL_ANY_SAMPLES_PASSED) };
            let (s1, w1) = (gl.submitted(), gl.finishes());
            // SAFETY: plain GL call.
            unsafe { glBeginQuery(GL_ANY_SAMPLES_PASSED, q) };
            assert_eq!(
                (gl.submitted(), gl.finishes()),
                (s1, w1),
                "no counted draw is pending: nothing submitted or waited"
            );
        }

        /// Clears are not counted (ES 3.0 4.2.3): a clear pending at
        /// glBeginQuery is carried out before it, uncounted; a clear inside
        /// the query either rides on a counted draw (the backend never counts
        /// the clear part) or goes alone, uncounted.
        ///
        /// Deliberate break: drop the pending-clear flush in glBeginQuery
        /// and the first clear rides on the counted draw.
        #[test]
        fn clears_are_never_counted() {
            let gl = counting();
            let q = gen_query();
            // SAFETY: plain GL calls.
            unsafe {
                glClear(GL_COLOR_BUFFER_BIT);
                glBeginQuery(GL_ANY_SAMPLES_PASSED, q);
                tri(&gl);
                glClear(GL_COLOR_BUFFER_BIT);
                glEndQuery(GL_ANY_SAMPLES_PASSED);
                glFinish();
            }
            let d = gl.draws();
            let h = handle(&gl, q);
            let shape: Vec<(bool, u32)> = d.iter().map(|r| (r.draw.index_count == 0, r.draw.occlusion_query)).collect();
            assert_eq!(shape, [(true, 0), (false, h), (true, 0)], "clear, counted draw, clear");
            assert!(!d[1].draw.do_clear, "the first clear went out before the query");
        }

        /// A backend that cannot start a counter: GL_OUT_OF_MEMORY, and no
        /// query is active. Lost GPU work and a failed read answer the
        /// conservative GL_TRUE, and the query is then available.
        #[test]
        fn failures_answer_out_of_memory_or_true() {
            let gl = counting();
            let q = gen_query();
            gl.set_query_results(-12, 0);
            // SAFETY: plain GL calls.
            unsafe { glBeginQuery(GL_ANY_SAMPLES_PASSED, q) };
            assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
            assert_eq!(current(GL_ANY_SAMPLES_PASSED), 0);
            gl.set_query_results(0, -5);
            gl.set_draw_samples(0);
            // SAFETY: plain GL calls.
            unsafe {
                glBeginQuery(GL_ANY_SAMPLES_PASSED, q);
                tri(&gl);
                glEndQuery(GL_ANY_SAMPLES_PASSED);
            }
            assert_eq!(object(q, GL_QUERY_RESULT), 1, "a failed read is the conservative answer");
            assert_eq!(object(q, GL_QUERY_RESULT_AVAILABLE), GL_TRUE);
            let r = gen_query();
            gl.set_query_results(0, 0);
            gl.set_finish_result(-5);
            // SAFETY: plain GL calls.
            unsafe {
                glBeginQuery(GL_ANY_SAMPLES_PASSED, r);
                tri(&gl);
                glEndQuery(GL_ANY_SAMPLES_PASSED);
            }
            assert_eq!(object(r, GL_QUERY_RESULT), 1, "lost work is the conservative answer");
            assert_eq!(object(r, GL_QUERY_RESULT_AVAILABLE), GL_TRUE);
            gl.set_finish_result(0);
            let _ = gl.logs();
        }

        /// The context's slot is reset: names and objects gone, an active
        /// query dropped, and its handle remembers the kick so the next
        /// context's query on it waits.
        #[test]
        fn a_context_slot_reset_drops_its_queries() {
            let gl = counting();
            gl.set_draw_samples(1);
            let q = gen_query();
            // SAFETY: plain GL calls.
            unsafe { glBeginQuery(GL_ANY_SAMPLES_PASSED, q) };
            tri(&gl);
            reset_context_queries(gl.ctx().index);
            assert_eq!(current(GL_ANY_SAMPLES_PASSED), 0);
            // SAFETY: plain GL call.
            assert_eq!(unsafe { glIsQuery(q) }, GL_FALSE_B);
            assert_eq!(*handle_kick(handle(&gl, q)), gl.kick_id());
            assert_eq!(gen_query(), q);
            // SAFETY: plain GL call.
            unsafe { glBeginQuery(GL_ANY_SAMPLES_PASSED, q) };
            assert_eq!(gl.error(), GL_NO_ERROR, "no fault: the old kick ran before the begin");
        }
    }

    /* ---- transform feedback ---- */

    #[test]
    fn a_transform_feedback_name_is_an_object_only_after_bind() {
        let gl = fresh();
        let f = gen_feedback();
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glIsTransformFeedback(f), GL_FALSE_B);
            glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, f);
            assert_eq!(gl.error(), GL_NO_ERROR, "the binding itself is bookkeeping and succeeds");
            assert_eq!(glIsTransformFeedback(f), GL_TRUE_B);
            assert_eq!(glIsTransformFeedback(0), GL_FALSE_B);
        }
        assert_eq!(feedback_binding(gl.ctx()), f);
    }

    #[test]
    fn bind_transform_feedback_checks_the_target_and_the_name() {
        let gl = fresh();
        let f = gen_feedback();
        // SAFETY: plain GL calls.
        unsafe {
            glBindTransformFeedback(GL_TRANSFORM_FEEDBACK_BUFFER, f);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, super::super::tf::MAX_FEEDBACKS as GLuint);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, f + 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "not a generated name");
            assert_eq!(feedback_binding(gl.ctx()), 0, "a rejected bind changes nothing");
            /* 0 is always bindable: it is the default object */
            glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, 0);
            assert_eq!(gl.error(), GL_NO_ERROR);
        }
    }

    #[test]
    fn deleting_the_bound_transform_feedback_reverts_the_binding() {
        let gl = fresh();
        let (keep, victim) = (gen_feedback(), gen_feedback());
        // SAFETY: plain GL calls.
        unsafe {
            glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, keep);
            glDeleteTransformFeedbacks(1, &victim);
            assert_eq!(feedback_binding(gl.ctx()), keep, "an unbound name does not touch the binding");
            glDeleteTransformFeedbacks(1, &keep);
            assert_eq!(feedback_binding(gl.ctx()), 0);
            assert_eq!(glIsTransformFeedback(keep), GL_FALSE_B);
            glDeleteTransformFeedbacks(-1, &keep);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
    }

    #[test]
    fn transform_feedback_capture_is_refused() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            glBeginTransformFeedback(GL_TRIANGLE_FAN);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            for mode in [GL_POINTS, GL_LINES, GL_TRIANGLES] {
                glBeginTransformFeedback(mode);
                assert_eq!(gl.error(), GL_INVALID_OPERATION);
            }
            glEndTransformFeedback();
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glPauseTransformFeedback();
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glResumeTransformFeedback();
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
    }

    /// A sampler exists from glGenSamplers on (ES 3.0 3.8.2; dEQP-GLES3
    /// negative_api.state.is_sampler), a value its parameter does not take
    /// is GL_INVALID_ENUM (negative_api.shader.sampler_parameter*), and a
    /// negative delete count is GL_INVALID_VALUE before the pointer is
    /// looked at (negative_api.shader.delete_samplers). Each was otherwise
    /// until 2026-09-24.
    #[test]
    fn samplers_exist_from_gen_and_refuse_bad_values() {
        let gl = fresh();
        let mut s: GLuint = 0;
        // SAFETY: plain GL calls; `s` is one name.
        unsafe {
            glGenSamplers(1, &mut s);
            assert_eq!(glIsSampler(s), GL_TRUE_B, "a sampler before any bind");
            glSamplerParameteri(s, GL_TEXTURE_WRAP_S, -1);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glSamplerParameterf(s, GL_TEXTURE_WRAP_S, -1.0);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glSamplerParameteri(s, GL_TEXTURE_COMPARE_MODE, 7);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glSamplerParameteri(s, GL_TEXTURE_WRAP_R, GL_MIRRORED_REPEAT as GLint);
            glSamplerParameterf(s, GL_TEXTURE_MIN_LOD, -3.5);
            assert_eq!(gl.error(), GL_NO_ERROR);
            glDeleteSamplers(-1, core::ptr::null());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glDeleteSamplers(1, &s);
            assert_eq!(glIsSampler(s), GL_FALSE_B);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// glClearBuffer{f,i,ui}v: a buffer the command does not take is
    /// GL_INVALID_ENUM whatever the draw buffer, then the draw buffer's
    /// range (ES 3.0 4.2.3; dEQP-GLES3 negative_api.buffer.clear_buffer*).
    /// The draw buffer was tested first until 2026-09-24.
    #[test]
    fn clear_buffer_checks_the_buffer_before_the_draw_buffer() {
        let gl = fresh();
        let (f, i, u) = ([0.0f32; 4], [0i32; 4], [0u32; 4]);
        let max = context::max_draw_buffers() as GLint;
        // SAFETY: plain GL calls; each value array has four entries.
        unsafe {
            glClearBufferfv(GL_STENCIL, 1, f.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glClearBufferfv(GL_DEPTH_STENCIL, 1, f.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glClearBufferfv(GL_DEPTH, 1, f.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glClearBufferfv(GL_COLOR, max, f.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glClearBufferiv(GL_DEPTH, 1, i.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glClearBufferiv(GL_STENCIL, 1, i.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glClearBufferuiv(GL_DEPTH, 1, u.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glClearBufferuiv(GL_COLOR, max, u.as_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
    }

    /// A linked program has a binary: GL_PROGRAM_BINARY_LENGTH answers its
    /// length, glGetProgramBinary is GL_INVALID_OPERATION for a buffer
    /// smaller than that, and glGetFragDataLocation needs
    /// a linked program (ES 3.0 2.12.5; dEQP negative_api.state.
    /// get_frag_data_location). The program is GLSL ES 1.00: `gl_FragColor`
    /// is a built-in, no output a name finds (-1).
    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn program_binary_buffer_too_small_and_frag_data_needs_a_link() {
        let gl = fresh();
        let p = gl.program("passthrough.vert", "uniform_color.frag");
        let (mut len, mut fmt, mut n): (GLsizei, GLenum, GLint) = (7, 7, 7);
        let mut buf = [0u8; 16];
        // SAFETY: plain GL calls; every out pointer has room.
        unsafe {
            crate::gl::program::glGetProgramiv(p, GL_PROGRAM_BINARY_LENGTH, &mut n);
            assert!(n > 16, "a linked program has a binary");
            assert_eq!(gl.error(), GL_NO_ERROR);
            glGetProgramBinary(p, 0, &mut len, &mut fmt, buf.as_mut_ptr() as *mut GLvoid);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glGetProgramBinary(p, 16, &mut len, &mut fmt, buf.as_mut_ptr() as *mut GLvoid);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            assert_eq!(glGetFragDataLocation(p, c"gl_FragColor".as_ptr()), -1);
            assert_eq!(gl.error(), GL_NO_ERROR);
            let q = glCreateProgram();
            assert_eq!(glGetFragDataLocation(q, c"gl_FragColor".as_ptr()), -1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "not linked");
        }
    }

    /// ES 3.0 2.11.8 with every MAX_TRANSFORM_FEEDBACK_* at 0: an
    /// interleaved request is accepted and fails the next link; a separate
    /// one past MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS is GL_INVALID_VALUE;
    /// a name that is no program is an error. This test pinned
    /// GL_INVALID_OPERATION for any count > 0 until 2026-09-24, which no
    /// rule of the spec allows: dEQP-GLES3 treats an error from this call
    /// as fatal, and the lifetime group's init (an interleaved
    /// `gl_Position`) killed the process.
    ///
    /// Revert check: raise GL_INVALID_OPERATION for count > 0 again and the
    /// interleaved call below errs; drop the link check and the program
    /// links.
    #[cfg(feature = "report-es2")] // the ES 3.0 rules are tests/es3_tf_api.rs and gl/tf_tests.rs
    #[test]
    fn transform_feedback_varyings_fail_the_link_not_the_call() {
        let gl = fresh();
        let p = gl.program("passthrough.vert", "uniform_color.frag");
        let names = [c"gl_Position".as_ptr()];
        let link_status = |p: GLuint| {
            let mut ok: GLint = -1;
            // SAFETY: one GLint.
            unsafe { crate::gl::program::glGetProgramiv(p, GL_LINK_STATUS, &mut ok) };
            ok
        };
        // SAFETY: `names` holds one NUL-terminated name; plain GL calls.
        unsafe {
            glTransformFeedbackVaryings(p, 0, core::ptr::null(), GL_SEPARATE_ATTRIBS);
            assert_eq!(gl.error(), GL_NO_ERROR, "asking for nothing");
            glTransformFeedbackVaryings(p, 1, names.as_ptr(), GL_SEPARATE_ATTRIBS);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "one past MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS (0)");
            glTransformFeedbackVaryings(p, -1, names.as_ptr(), GL_INTERLEAVED_ATTRIBS);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glTransformFeedbackVaryings(p, 0, core::ptr::null(), GL_POINTS);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glTransformFeedbackVaryings(p + 100, 0, core::ptr::null(), GL_INTERLEAVED_ATTRIBS);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "no such program");

            glTransformFeedbackVaryings(p, 1, names.as_ptr(), GL_INTERLEAVED_ATTRIBS);
            assert_eq!(gl.error(), GL_NO_ERROR, "accepted: the link is where it fails");
            crate::gl::program::glLinkProgram(p);
            assert_eq!(link_status(p), 0, "MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS is 0");
            glTransformFeedbackVaryings(p, 0, core::ptr::null(), GL_INTERLEAVED_ATTRIBS);
            crate::gl::program::glLinkProgram(p);
            assert_eq!(link_status(p), 1, "the request cleared, the program links again");
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[cfg(feature = "report-es2")] // the ES 3.0 rules are tests/es3_tf_api.rs and gl/tf_tests.rs
    #[test]
    fn get_transform_feedback_varying_empties_its_outputs_and_refuses() {
        let gl = fresh();
        let mut len: GLsizei = 7;
        let mut name = [b'x' as GLchar; 4];
        // SAFETY: len is one GLsizei, name four GLchars; the rest is null.
        unsafe {
            glGetTransformFeedbackVarying(
                1,
                0,
                name.len() as GLsizei,
                &mut len,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                name.as_mut_ptr(),
            );
            assert_eq!(gl.error(), GL_INVALID_VALUE, "no program has any recorded varyings");
            assert_eq!(len, 0);
            assert_eq!(name[0], 0);
            glGetTransformFeedbackVarying(
                1,
                0,
                -1,
                &mut len,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                name.as_mut_ptr(),
            );
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
    }

    /* ---- samplers ---- */

    #[test]
    fn a_new_sampler_holds_the_specification_defaults() {
        let gl = fresh();
        let s = gen_sampler();
        let geti = |pname| {
            let mut v: GLint = -1;
            // SAFETY: room for one value.
            unsafe { glGetSamplerParameteriv(s, pname, &mut v) };
            v
        };
        let getf = |pname| {
            let mut v: GLfloat = -1.0;
            // SAFETY: room for one value.
            unsafe { glGetSamplerParameterfv(s, pname, &mut v) };
            v
        };
        assert_eq!(geti(GL_TEXTURE_MIN_FILTER), GL_NEAREST_MIPMAP_LINEAR as GLint);
        assert_eq!(geti(GL_TEXTURE_MAG_FILTER), GL_LINEAR as GLint);
        assert_eq!(geti(GL_TEXTURE_WRAP_S), GL_REPEAT as GLint);
        assert_eq!(geti(GL_TEXTURE_WRAP_T), GL_REPEAT as GLint);
        assert_eq!(geti(GL_TEXTURE_WRAP_R), GL_REPEAT as GLint);
        assert_eq!(geti(GL_TEXTURE_COMPARE_MODE), GL_NONE as GLint);
        assert_eq!(geti(GL_TEXTURE_COMPARE_FUNC), GL_LEQUAL as GLint);
        assert_eq!(getf(GL_TEXTURE_MIN_LOD), -1000.0);
        assert_eq!(getf(GL_TEXTURE_MAX_LOD), 1000.0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn sampler_parameters_are_stored_and_read_back_exactly() {
        let gl = fresh();
        let s = gen_sampler();
        let mut i: GLint = 0;
        let mut f: GLfloat = 0.0;
        // SAFETY: each pointer has room for one value.
        unsafe {
            glSamplerParameteri(s, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
            glSamplerParameterf(s, GL_TEXTURE_MIN_LOD, -2.5);
            glSamplerParameteriv(s, GL_TEXTURE_MAG_FILTER, &(GL_NEAREST as GLint));
            glSamplerParameterfv(s, GL_TEXTURE_MAX_LOD, &3.5);
            assert_eq!(gl.error(), GL_NO_ERROR);

            glGetSamplerParameteriv(s, GL_TEXTURE_WRAP_S, &mut i);
            assert_eq!(i, GL_CLAMP_TO_EDGE as GLint);
            glGetSamplerParameteriv(s, GL_TEXTURE_MAG_FILTER, &mut i);
            assert_eq!(i, GL_NEAREST as GLint);
            glGetSamplerParameterfv(s, GL_TEXTURE_MIN_LOD, &mut f);
            assert_eq!(f, -2.5);
            glGetSamplerParameterfv(s, GL_TEXTURE_MAX_LOD, &mut f);
            assert_eq!(f, 3.5);
            /* the integer form of a float parameter rounds to the nearest
             * (ES 3.0 6.1.2; it truncated until 2026-09-25), halves away
             * from zero */
            glGetSamplerParameteriv(s, GL_TEXTURE_MIN_LOD, &mut i);
            assert_eq!(i, -3);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn sampler_parameter_calls_check_the_name_and_the_pname() {
        let gl = fresh();
        let s = gen_sampler();
        let mut i: GLint = 0;
        // SAFETY: room for one value; the null forms write nothing.
        unsafe {
            glSamplerParameteri(s + 1, GL_TEXTURE_WRAP_S, 0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "not a generated name");
            glSamplerParameteri(0, GL_TEXTURE_WRAP_S, 0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glSamplerParameteri(MAX_SAMPLERS as GLuint, GL_TEXTURE_WRAP_S, 0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glSamplerParameteri(s, GL_TEXTURE_BASE_LEVEL, 0);
            assert_eq!(gl.error(), GL_INVALID_ENUM, "not a sampler-object parameter");
            glSamplerParameterf(s, GL_TEXTURE_BASE_LEVEL, 0.0);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glGetSamplerParameteriv(s, GL_TEXTURE_BASE_LEVEL, &mut i);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glSamplerParameteriv(s, GL_TEXTURE_WRAP_S, core::ptr::null());
            glSamplerParameterfv(s, GL_TEXTURE_MIN_LOD, core::ptr::null());
            glGetSamplerParameteriv(s, GL_TEXTURE_WRAP_S, core::ptr::null_mut());
            glGetSamplerParameterfv(s, GL_TEXTURE_MIN_LOD, core::ptr::null_mut());
            assert_eq!(gl.error(), GL_NO_ERROR);
        }
    }

    #[test]
    fn binding_a_sampler_keeps_the_binding() {
        let gl = fresh();
        let s = gen_sampler();
        let index = gl.ctx().index;
        // SAFETY: plain GL calls.
        unsafe {
            /* ES 3.0 3.8.2: glGenSamplers creates the object (this pinned
             * GL_FALSE until 2026-09-24; dEQP negative_api.state.is_sampler) */
            assert_eq!(glIsSampler(s), GL_TRUE_B, "a generated name is a sampler");
            glBindSampler(2, s);
            /* the draw applies it (draw.rs); GL_INVALID_OPERATION until 2026-09-24 */
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(glIsSampler(s), GL_TRUE_B);
            assert_eq!(bound_sampler(index)[2], s, "the binding is kept so the state query is right");

            glBindSampler(2, 0);
            assert_eq!(gl.error(), GL_NO_ERROR, "unbinding needs no feature");
            assert_eq!(bound_sampler(index)[2], 0);

            glBindSampler(CAP_COMBINED_TEXTURE_UNITS as GLuint, s);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glBindSampler(0, s + 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glBindSampler(0, MAX_SAMPLERS as GLuint);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            assert_eq!(bound_sampler(index)[0], 0);
        }
    }

    #[test]
    fn deleting_a_sampler_frees_its_slot_and_unbinds_it() {
        let gl = fresh();
        let s = gen_sampler();
        let index = gl.ctx().index;
        // SAFETY: plain GL calls; null and the reserved names are tolerated.
        unsafe {
            glBindSampler(1, s);
            glBindSampler(5, s);
            assert_eq!(gl.error(), GL_NO_ERROR);
            glDeleteSamplers(1, &s);
            assert_eq!((bound_sampler(index)[1], bound_sampler(index)[5]), (0, 0));
            assert_eq!(glIsSampler(s), GL_FALSE_B);
            assert_eq!(gen_sampler(), s, "a deleted name is available again");

            let ignored = [0, MAX_SAMPLERS as GLuint, GLuint::MAX];
            glDeleteSamplers(ignored.len() as GLsizei, ignored.as_ptr());
            glDeleteSamplers(1, core::ptr::null());
            assert_eq!(gl.error(), GL_NO_ERROR);
            glDeleteSamplers(-1, &s);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGenSamplers(-1, core::ptr::null_mut());
            assert_eq!(gl.error(), GL_NO_ERROR, "a null array is checked before the count");
        }
    }

    #[test]
    fn a_reused_sampler_name_starts_from_the_defaults_again() {
        let gl = fresh();
        let s = gen_sampler();
        let mut v: GLint = 0;
        // SAFETY: room for one value.
        unsafe {
            glSamplerParameteri(s, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
            glDeleteSamplers(1, &s);
            assert_eq!(gen_sampler(), s);
            glGetSamplerParameteriv(s, GL_TEXTURE_WRAP_S, &mut v);
        }
        assert_eq!(v, GL_REPEAT as GLint);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn sampler_names_run_out_as_zeroes() {
        let gl = fresh();
        let mut names = [7u32; MAX_SAMPLERS + 1];
        // SAFETY: room for every name asked for.
        unsafe { glGenSamplers(names.len() as GLsizei, names.as_mut_ptr()) };
        assert!(names[..MAX_SAMPLERS - 1].iter().all(|&n| n != 0));
        assert_eq!(names[MAX_SAMPLERS - 1..], [0, 0]);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- sync objects ---- */

    #[test]
    fn a_fence_flushes_and_names_the_kick_just_submitted() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        let s = unsafe { glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0) };
        assert!(!s.is_null());
        // SAFETY: `s` is a live sync.
        unsafe {
            assert_eq!(glIsSync(s), GL_TRUE_B);
            assert_eq!(glIsSync(core::ptr::null_mut()), GL_FALSE_B);
        }
        assert_eq!(syncs()[0].kick, backend::kick_id().wrapping_sub(1));
        assert_eq!(gl.flushes(), 1);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn fence_sync_checks_its_arguments_and_the_pool() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            assert!(glFenceSync(GL_SYNC_FENCE, 0).is_null());
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            assert!(glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 1).is_null());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            for _ in 0..MAX_SYNCS {
                assert!(!glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0).is_null());
            }
            assert!(glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0).is_null());
            assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        }
    }

    #[test]
    fn deleting_a_sync_frees_its_slot_and_zero_is_ignored() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            let s = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
            glDeleteSync(core::ptr::null_mut());
            assert_eq!(gl.error(), GL_NO_ERROR, "deleting 0 is silently ignored");
            glDeleteSync(s);
            assert_eq!(glIsSync(s), GL_FALSE_B);
            glDeleteSync(s);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "a stale handle is not a sync");
        }
    }

    #[test]
    fn client_wait_sync_reports_the_kick_and_waits_only_when_asked() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            let s = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
            let kick = backend::kick_id().wrapping_sub(1);
            gl.set_kick_pending(kick, false);
            assert_eq!(glClientWaitSync(s, 0, 0), GL_ALREADY_SIGNALED);
            assert_eq!(gl.finishes(), 0);

            gl.set_kick_pending(kick, true);
            assert_eq!(glClientWaitSync(s, 0, 0), GL_TIMEOUT_EXPIRED);
            assert_eq!(gl.finishes(), 0);
            assert_eq!(glClientWaitSync(s, GL_SYNC_FLUSH_COMMANDS_BIT, 1000), GL_CONDITION_SATISFIED);
            assert_eq!(gl.finishes(), 1);

            assert_eq!(glClientWaitSync(s, 2, 0), GL_WAIT_FAILED);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "no other flag bit is defined");
            assert_eq!(glClientWaitSync(core::ptr::null_mut(), 0, 0), GL_WAIT_FAILED);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
    }

    /// A backend that waits for one kick: glClientWaitSync waits for the
    /// fence's kick alone and submits nothing (ES 3.0 5.2.1 flushes only with
    /// SYNC_FLUSH_COMMANDS_BIT; glFenceSync flushed). Revert check: the
    /// wait back on finish() counts a finish.
    #[test]
    fn client_wait_sync_waits_for_its_kick_alone_and_submits_nothing() {
        let gl = fresh();
        gl.backend_waits_for_kicks();
        // SAFETY: plain GL calls.
        unsafe {
            let s = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
            let kick = backend::kick_id().wrapping_sub(1);
            gl.set_kick_pending(kick, true);
            let flushes = gl.flushes();
            assert_eq!(glClientWaitSync(s, GL_SYNC_FLUSH_COMMANDS_BIT, 1000), GL_CONDITION_SATISFIED);
            assert_eq!(gl.waited_kicks(), [kick], "the fence's own kick");
            assert_eq!((gl.flushes(), gl.finishes()), (flushes, 0), "nothing submitted, no finish");
            assert_eq!(glClientWaitSync(s, 0, 0), GL_ALREADY_SIGNALED);
        }
    }

    #[test]
    fn wait_sync_is_a_no_op_with_the_arguments_the_specification_pins() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            let s = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
            glWaitSync(s, 0, GL_TIMEOUT_IGNORED);
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(gl.finishes(), 0, "one command queue: the ordering already holds");
            glWaitSync(s, 1, GL_TIMEOUT_IGNORED);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glWaitSync(s, 0, 0);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glWaitSync(core::ptr::null_mut(), 0, GL_TIMEOUT_IGNORED);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
    }

    #[test]
    fn get_synciv_reports_the_fence_and_its_status() {
        let gl = fresh();
        let mut len: GLsizei = 7;
        let mut v: GLint = -1;
        // SAFETY: len is one GLsizei, v one GLint.
        unsafe {
            let s = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
            let kick = backend::kick_id().wrapping_sub(1);

            glGetSynciv(s, GL_OBJECT_TYPE, 1, &mut len, &mut v);
            assert_eq!((len, v), (1, GL_SYNC_FENCE as GLint));
            glGetSynciv(s, GL_SYNC_CONDITION, 1, &mut len, &mut v);
            assert_eq!(v, GL_SYNC_GPU_COMMANDS_COMPLETE as GLint);
            glGetSynciv(s, GL_SYNC_FLAGS, 1, &mut len, &mut v);
            assert_eq!(v, 0);

            gl.set_kick_pending(kick, true);
            glGetSynciv(s, GL_SYNC_STATUS, 1, &mut len, &mut v);
            assert_eq!(v, GL_UNSIGNALED as GLint);
            gl.set_kick_pending(kick, false);
            glGetSynciv(s, GL_SYNC_STATUS, 1, &mut len, &mut v);
            assert_eq!(v, GL_SIGNALED as GLint);
            assert_eq!(gl.error(), GL_NO_ERROR);

            /* no room asked for: nothing is written, the length says so */
            len = 7;
            glGetSynciv(s, GL_OBJECT_TYPE, 0, &mut len, &mut v);
            assert_eq!((len, v), (0, GL_SIGNALED as GLint));

            glGetSynciv(s, GL_SYNC_STATUS, -1, &mut len, &mut v);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGetSynciv(s, GL_TEXTURE_WRAP_S, 1, &mut len, &mut v);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glGetSynciv(core::ptr::null_mut(), GL_OBJECT_TYPE, 1, &mut len, &mut v);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
    }

    /* ---- uniform blocks ---- */

    #[test]
    fn a_program_has_no_uniform_blocks_and_says_so() {
        let gl = fresh();
        // SAFETY: plain GL call.
        let p = unsafe { glCreateProgram() };
        let mut idx = [1u32, 2];
        let mut len: GLsizei = 7;
        let mut name = [b'x' as GLchar; 4];
        // SAFETY: each pointer has room for the values asked for.
        unsafe {
            assert_eq!(glGetUniformBlockIndex(p, core::ptr::null()), GL_INVALID_INDEX);
            assert_eq!(gl.error(), GL_NO_ERROR);

            glGetUniformIndices(p, 2, core::ptr::null(), idx.as_mut_ptr());
            assert_eq!(idx, [GL_INVALID_INDEX; 2]);
            assert_eq!(gl.error(), GL_NO_ERROR);

            glGetActiveUniformsiv(p, 0, core::ptr::null(), GL_UNIFORM_TYPE, core::ptr::null_mut());
            assert_eq!(gl.error(), GL_NO_ERROR, "asking about no uniform is not an error");
            glGetActiveUniformsiv(p, 1, core::ptr::null(), GL_UNIFORM_TYPE, core::ptr::null_mut());
            assert_eq!(gl.error(), GL_INVALID_VALUE, "every index is out of range");

            glGetActiveUniformBlockiv(p, 0, GL_UNIFORM_BLOCK_BINDING, core::ptr::null_mut());
            assert_eq!(gl.error(), GL_INVALID_VALUE);

            glGetActiveUniformBlockName(p, 0, name.len() as GLsizei, &mut len, name.as_mut_ptr());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            /* A command that errs has no other effect (ES 3.0 2.5); the stub
             * this replaced wrote an empty name before refusing. */
            assert_eq!((len, name[0]), (7, b'x' as GLchar));

            glUniformBlockBinding(p, 0, 0);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
    }

    /// ES 3.0 2.5: a name that is no object at all is GL_INVALID_VALUE (dEQP
    /// negative_api.shader.uniform_block_binding asks exactly that of
    /// glUniformBlockBinding(-1, ..)); a shader's name is
    /// GL_INVALID_OPERATION. The stubs these calls replaced answered
    /// GL_INVALID_OPERATION to both.
    #[test]
    fn the_uniform_block_calls_reject_a_name_that_is_not_a_program() {
        let gl = fresh();
        // SAFETY: plain GL call.
        let shader = unsafe { crate::gl::shader::glCreateShader(GL_VERTEX_SHADER) };
        /* no object of either kind: shaders and programs are numbered apart,
         * so "the next program" may well be a shader */
        let bad = 1000;
        let mut len: GLsizei = 7;
        for (name, want) in [(bad, GL_INVALID_VALUE), (shader, GL_INVALID_OPERATION)] {
            // SAFETY: len is one GLsizei; the rest is null.
            unsafe {
                assert_eq!(glGetUniformBlockIndex(name, core::ptr::null()), GL_INVALID_INDEX);
                assert_eq!(gl.error(), want);
                glGetUniformIndices(name, 1, core::ptr::null(), core::ptr::null_mut());
                assert_eq!(gl.error(), want);
                glGetActiveUniformsiv(name, 1, core::ptr::null(), GL_UNIFORM_TYPE, core::ptr::null_mut());
                assert_eq!(gl.error(), want);
                glGetActiveUniformBlockiv(name, 0, GL_UNIFORM_BLOCK_BINDING, core::ptr::null_mut());
                assert_eq!(gl.error(), want);
                glGetActiveUniformBlockName(name, 0, 0, &mut len, core::ptr::null_mut());
                assert_eq!(gl.error(), want);
                glUniformBlockBinding(name, 0, 0);
                assert_eq!(gl.error(), want);
            }
        }
        assert_eq!(len, 7, "a rejected query writes nothing");
    }

    #[test]
    fn get_uniform_indices_and_block_name_reject_a_negative_count() {
        let gl = fresh();
        // SAFETY: plain GL call.
        let p = unsafe { glCreateProgram() };
        // SAFETY: the output pointers are null.
        unsafe {
            glGetUniformIndices(p, -1, core::ptr::null(), core::ptr::null_mut());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGetActiveUniformsiv(p, -1, core::ptr::null(), GL_UNIFORM_TYPE, core::ptr::null_mut());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGetActiveUniformBlockName(p, 0, -1, core::ptr::null_mut(), core::ptr::null_mut());
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
    }

    /* ---- indexed buffer bindings ---- */

    /// Transform feedback is not modelled: its points take an unbind and
    /// refuse a buffer.
    #[test]
    fn an_indexed_binding_point_takes_an_unbind_and_refuses_a_buffer() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            {
                let target = GL_TRANSFORM_FEEDBACK_BUFFER;
                glBindBufferBase(target, 0, 0);
                assert_eq!(gl.error(), GL_NO_ERROR, "there is nothing bound to undo");
                glBindBufferRange(target, 0, 0, 0, 16);
                assert_eq!(gl.error(), GL_NO_ERROR);
                /* a real buffer: refused only where nothing captures (the
                 * ES 3.0 binding is gl/tf_tests.rs) */
                if crate::REPORT_ES2 {
                    glBindBufferBase(target, 0, 1);
                    assert_eq!(gl.error(), GL_INVALID_OPERATION);
                    glBindBufferRange(target, 0, 1, 0, 16);
                    assert_eq!(gl.error(), GL_INVALID_OPERATION);
                }
            }
            glBindBufferBase(GL_ARRAY_BUFFER, 0, 0);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glBindBufferRange(GL_ARRAY_BUFFER, 0, 0, 0, 16);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glBindBufferRange(GL_UNIFORM_BUFFER, 0, 0, -1, 16);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glBindBufferRange(GL_UNIFORM_BUFFER, 0, 0, 0, 0);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "an empty range is not a range");
        }
    }

    /// The uniform-buffer points record what is bound to them (ES 3.0
    /// 2.10.1.1), for the draw to read: the buffer, the range, and the
    /// generic binding too; an index past the points, an offset that is not
    /// a multiple of GL_UNIFORM_BUFFER_OFFSET_ALIGNMENT, and an empty range
    /// are refused; deleting the buffer unbinds it.
    ///
    /// Revert check: make `bind_uniform_buffer` record nothing and the
    /// queried binding stays 0.
    #[cfg(not(feature = "report-es2"))]
    #[test]
    fn a_uniform_buffer_point_records_its_buffer_and_range() {
        use crate::gl::context::MAX_UNIFORM_BUFFER_BINDINGS;
        let gl = fresh();
        let q = |pname: GLenum, i: GLuint| {
            let mut v: GLint64 = -1;
            // SAFETY: one GLint64.
            unsafe { crate::gl::state::glGetInteger64i_v(pname, i, &mut v) };
            v
        };
        let mut b = [0u32; 1];
        // SAFETY: plain GL calls; room for one name.
        unsafe {
            crate::gl::buffer::glGenBuffers(1, b.as_mut_ptr());
            crate::gl::buffer::glBindBuffer(GL_UNIFORM_BUFFER, b[0]);
            crate::gl::buffer::glBufferData(GL_UNIFORM_BUFFER, 256, core::ptr::null(), GL_STATIC_DRAW);
            crate::gl::buffer::glBindBuffer(GL_UNIFORM_BUFFER, 0);
            glBindBufferRange(GL_UNIFORM_BUFFER, 5, b[0], 64, 32);
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(gl.ctx().bound_uniform_buffer, b[0], "the generic point too");
            glBindBufferBase(GL_UNIFORM_BUFFER, 2, b[0]);
        }
        assert_eq!(
            (q(GL_UNIFORM_BUFFER_BINDING, 5), q(GL_UNIFORM_BUFFER_START, 5), q(GL_UNIFORM_BUFFER_SIZE, 5)),
            (i64::from(b[0]), 64, 32)
        );
        assert_eq!(
            (q(GL_UNIFORM_BUFFER_BINDING, 2), q(GL_UNIFORM_BUFFER_START, 2), q(GL_UNIFORM_BUFFER_SIZE, 2)),
            (i64::from(b[0]), 0, 0)
        );
        assert_eq!(q(GL_UNIFORM_BUFFER_BINDING, 0), 0);
        // SAFETY: plain GL calls.
        unsafe {
            glBindBufferBase(GL_UNIFORM_BUFFER, MAX_UNIFORM_BUFFER_BINDINGS as GLuint, b[0]);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glBindBufferRange(GL_UNIFORM_BUFFER, 1, b[0], 2, 16);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "an offset not a multiple of the alignment");
            glBindBufferRange(GL_UNIFORM_BUFFER, 1, b[0], 0, 0);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
        let mut v: GLint = 0;
        // SAFETY: one GLint.
        unsafe {
            crate::gl::state::glGetIntegeri_v(GL_UNIFORM_BUFFER_BINDING, MAX_UNIFORM_BUFFER_BINDINGS as GLuint, &mut v)
        };
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        // SAFETY: room for one name.
        unsafe { crate::gl::buffer::glDeleteBuffers(1, b.as_ptr()) };
        assert_eq!((q(GL_UNIFORM_BUFFER_BINDING, 5), q(GL_UNIFORM_BUFFER_BINDING, 2)), (0, 0));
    }

    #[test]
    fn the_64_bit_buffer_query_answers_what_the_32_bit_one_does() {
        let gl = fresh();
        let mut h = 0;
        let mut v64: GLint64 = -1;
        let mut v32: GLint = -1;
        // SAFETY: each pointer has room for one value.
        unsafe {
            crate::gl::buffer::glGenBuffers(1, &mut h);
            crate::gl::buffer::glBindBuffer(GL_ARRAY_BUFFER, h);
            crate::gl::buffer::glBufferData(GL_ARRAY_BUFFER, 64, core::ptr::null(), GL_STATIC_DRAW);
            crate::gl::buffer::glGetBufferParameteriv(GL_ARRAY_BUFFER, GL_BUFFER_SIZE, &mut v32);
            glGetBufferParameteri64v(GL_ARRAY_BUFFER, GL_BUFFER_SIZE, &mut v64);
            assert_eq!((v32, v64), (64, 64));
            /* an error names the 64-bit query and leaves `params` alone (it
             * wrote 0 until 2026-10-10) */
            glGetBufferParameteri64v(GL_ARRAY_BUFFER, GL_TEXTURE_WRAP_S, &mut v64);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            assert_eq!(v64, 64, "params untouched on an error");
            glGetBufferParameteri64v(GL_TEXTURE_2D, GL_BUFFER_SIZE, &mut v64);
            assert_eq!((gl.error(), v64), (GL_INVALID_ENUM, 64));
            glGetBufferParameteri64v(GL_ARRAY_BUFFER, GL_BUFFER_SIZE, core::ptr::null_mut());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- glClearBuffer* ---- */

    #[test]
    fn clear_bufferfv_clears_and_puts_the_clear_values_back() {
        let gl = fresh();
        // SAFETY: each value array has the four / one elements the call reads.
        unsafe {
            glClearColor(0.25, 0.5, 0.75, 1.0);
            glClearDepthf(0.5);
            glClearBufferfv(GL_COLOR, 0, [1.0f32, 0.0, 0.0, 0.5].as_ptr());
        }
        let p = draw::pending_clear();
        assert!(p.color && !p.depth);
        assert_eq!(p.rgba, [1.0, 0.0, 0.0, 0.5]);
        assert_eq!(gl.ctx().clear_color, [0.25, 0.5, 0.75, 1.0], "the clear colour is context state");

        // SAFETY: one GLfloat.
        unsafe { glClearBufferfv(GL_DEPTH, 0, [0.125f32].as_ptr()) };
        let p = draw::pending_clear();
        assert!(p.depth);
        assert_eq!(p.depth_value, 0.125);
        assert_eq!(gl.ctx().clear_depth, 0.5);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn clear_bufferiv_clears_the_stencil_and_the_colour() {
        let gl = fresh();
        // SAFETY: each value array has the four / one elements the call reads.
        unsafe {
            glClearStencil(3);
            glClearBufferiv(GL_STENCIL, 0, [9i32].as_ptr());
            let p = draw::pending_clear();
            assert!(p.stencil);
            assert_eq!(p.stencil_value, 9);
            assert_eq!(gl.ctx().clear_stencil, 3, "the clear stencil is context state");

            /* the default framebuffer is fixed point: the integer forms do not
             * apply to it (ES 3.0 4.2.3), and a refused clear records nothing */
            glClearBufferiv(GL_COLOR, 0, [1i32, 0, 0, 1].as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            assert!(!draw::pending_clear().color);
        }
    }

    /// A framebuffer with one integer renderbuffer of `format`, bound.
    #[cfg(not(feature = "report-es2"))]
    fn integer_fbo(format: GLenum) {
        use crate::gl::framebuffer::*;
        let (rb, fb) = (gen1(glGenRenderbuffers), gen1(glGenFramebuffers));
        // SAFETY: plain GL calls on names just generated.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, format, 4, 4);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        }
    }

    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn clear_bufferiv_and_uiv_record_the_raw_integers_for_an_integer_buffer() {
        let gl = fresh();
        integer_fbo(GL_RGBA16I);
        // SAFETY: four values each; plain GL calls.
        unsafe {
            glClearColor(0.25, 0.5, 0.75, 1.0);
            glClearBufferiv(GL_COLOR, 0, [-1i32, 7, i32::MIN, 3].as_ptr());
            assert_eq!(gl.error(), GL_NO_ERROR);
            let bits = draw::pending_clear().rgba.map(f32::to_bits);
            assert_eq!(bits, [-1i32 as u32, 7, i32::MIN as u32, 3], "the integers, bit for bit");
            assert_eq!(gl.ctx().clear_color, [0.25, 0.5, 0.75, 1.0], "the clear colour is context state");
            glClearBufferuiv(GL_COLOR, 0, [1u32, 2, 3, 4].as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "unsigned form on a signed buffer");
        }
    }

    #[test]
    fn clear_bufferuiv_clears_the_colour_only() {
        let gl = fresh();
        // SAFETY: four GLuints, or null.
        unsafe {
            /* the default framebuffer is fixed point (ES 3.0 4.2.3) */
            glClearBufferuiv(GL_COLOR, 0, [0u32, 1, 2, 3].as_ptr());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            assert!(!draw::pending_clear().color);
            glClearBufferuiv(GL_DEPTH, 0, [0u32; 4].as_ptr());
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            /* draw buffer 1: past GL_MAX_DRAW_BUFFERS on the GC7000 (1), in
             * range and a no-op on the PowerVR (3); this pinned
             * GL_INVALID_VALUE for both until 2026-09-24 */
            glClearBufferuiv(GL_COLOR, 1, [0u32; 4].as_ptr());
            let want = if context::max_draw_buffers() == 1 { GL_INVALID_VALUE } else { GL_NO_ERROR };
            assert_eq!(gl.error(), want, "draw buffer 1 against MAX_DRAW_BUFFERS");
            /* draw buffer 0 of the default framebuffer is fixed point, so a null value is the only no-op */
            glClearBufferuiv(GL_COLOR, 0, core::ptr::null());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn clear_bufferfi_clears_depth_and_stencil_together() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            glClearDepthf(1.0);
            glClearStencil(0);
            glClearBufferfi(GL_DEPTH_STENCIL, 0, 0.25, 7);
            let p = draw::pending_clear();
            assert!(p.depth && p.stencil);
            assert_eq!((p.depth_value, p.stencil_value), (0.25, 7));
            assert_eq!((gl.ctx().clear_depth, gl.ctx().clear_stencil), (1.0, 0));
            assert_eq!(gl.error(), GL_NO_ERROR);

            glClearBufferfi(GL_DEPTH, 0, 0.0, 0);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glClearBufferfi(GL_DEPTH_STENCIL, 1, 0.0, 0);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
        }
    }

    #[test]
    fn clear_buffer_calls_reject_a_second_draw_buffer_and_an_unknown_one() {
        let gl = fresh();
        // SAFETY: each value array has four elements, or is null.
        unsafe {
            /* as in clear_bufferuiv_clears_the_colour_only: the range is
             * GL_MAX_DRAW_BUFFERS' (this pinned one draw buffer everywhere) */
            let want = if context::max_draw_buffers() == 1 { GL_INVALID_VALUE } else { GL_NO_ERROR };
            glClearBufferfv(GL_COLOR, 1, [0.0f32; 4].as_ptr());
            assert_eq!(gl.error(), want);
            glClearBufferiv(GL_COLOR, 1, [0i32; 4].as_ptr());
            assert_eq!(gl.error(), want);
            glClearBufferfv(GL_STENCIL, 0, [0.0f32; 4].as_ptr());
            assert_eq!(gl.error(), GL_INVALID_ENUM, "the stencil buffer has no float form");
            glClearBufferiv(GL_DEPTH, 0, [0i32; 4].as_ptr());
            assert_eq!(gl.error(), GL_INVALID_ENUM, "the depth buffer has no integer form");
            glClearBufferfv(GL_COLOR, 0, core::ptr::null());
            glClearBufferiv(GL_COLOR, 0, core::ptr::null());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- programs ---- */

    /// ES 3.0 (2.12.1, 2.12.4): the name rule of the binary calls, an
    /// unlinked program's refusal, and the format check. The loads and the
    /// binaries themselves are `program_binary`'s tests.
    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn the_program_binary_calls_check_names_links_and_formats() {
        let gl = fresh();
        // SAFETY: plain GL call.
        let p = unsafe { glCreateProgram() };
        let mut len: GLsizei;
        // SAFETY: len is one GLsizei; the rest is null.
        unsafe {
            for size in [0, -1, 1 << 20] {
                len = 7;
                glGetProgramBinary(p, size, &mut len, core::ptr::null_mut(), core::ptr::null_mut());
                assert_eq!((gl.error(), len), (GL_INVALID_OPERATION, 0), "unlinked, bufSize {size}");
            }
            len = 7;
            glGetProgramBinary(p + 1, 0, &mut len, core::ptr::null_mut(), core::ptr::null_mut());
            assert_eq!((gl.error(), len), (GL_INVALID_VALUE, 0), "no object");
            glGetProgramBinary(0, 0, &mut len, core::ptr::null_mut(), core::ptr::null_mut());
            assert_eq!(gl.error(), GL_INVALID_VALUE, "name 0");

            glProgramBinary(p, 0, core::ptr::null(), 0);
            assert_eq!(gl.error(), GL_INVALID_ENUM, "format 0");
            glProgramBinary(p, 0, core::ptr::null(), -1);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glProgramBinary(p + 1, 0, core::ptr::null(), 0);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "no object");
            /* the format's own token with no bytes: a failed load, no error */
            glProgramBinary(p, crate::gl::program_binary::GL_PROGRAM_BINARY_FORMAT_YAKOGL, core::ptr::null(), 0);
            assert_eq!(gl.error(), GL_NO_ERROR);
        }
    }

    #[test]
    #[cfg(feature = "report-es2")]
    fn the_program_binary_calls_refuse_because_there_are_no_formats() {
        let gl = fresh();
        // SAFETY: plain GL call.
        let p = unsafe { glCreateProgram() };
        let mut len: GLsizei = 7;
        // SAFETY: len is one GLsizei; the rest is null.
        unsafe {
            glGetProgramBinary(p, 0, &mut len, core::ptr::null_mut(), core::ptr::null_mut());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            assert_eq!(len, 0);
            /* the refusal is the answer for every bufSize, a negative one
             * too (dEQP get_program_binary expects it on an unlinked program
             * with bufSize -1; this pinned GL_INVALID_VALUE until 2026-09-24) */
            glGetProgramBinary(p, -1, &mut len, core::ptr::null_mut(), core::ptr::null_mut());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glGetProgramBinary(p + 1, 0, &mut len, core::ptr::null_mut(), core::ptr::null_mut());
            assert_eq!(gl.error(), GL_INVALID_OPERATION);

            glProgramBinary(p, 0, core::ptr::null(), 0);
            assert_eq!(gl.error(), GL_INVALID_ENUM, "no format is accepted");
            glProgramBinary(p, 0, core::ptr::null(), -1);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glProgramBinary(p + 1, 0, core::ptr::null(), 0);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
    }

    #[test]
    fn the_program_binary_hint_is_accepted_and_stored() {
        let gl = fresh();
        // SAFETY: plain GL calls.
        unsafe {
            let p = glCreateProgram();
            glProgramParameteri(p, GL_PROGRAM_BINARY_RETRIEVABLE_HINT, GL_TRUE as GLint);
            assert_eq!(gl.error(), GL_NO_ERROR);
            glProgramParameteri(p, GL_PROGRAM_BINARY_RETRIEVABLE_HINT, GL_FALSE as GLint);
            assert_eq!(gl.error(), GL_NO_ERROR);
            glProgramParameteri(p, GL_PROGRAM_BINARY_RETRIEVABLE_HINT, 2);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glProgramParameteri(p, GL_TEXTURE_WRAP_S, GL_TRUE as GLint);
            assert_eq!(gl.error(), GL_INVALID_ENUM);
            glProgramParameteri(p + 1, GL_PROGRAM_BINARY_RETRIEVABLE_HINT, GL_TRUE as GLint);
            /* ES 3.0 2.12.1: a name that is no object; report-es2 keeps
             * GL_INVALID_OPERATION for every name */
            let want = if crate::REPORT_ES2 { GL_INVALID_OPERATION } else { GL_INVALID_VALUE };
            assert_eq!(gl.error(), want);
        }
    }

    /// A GLSL ES 1.00 program declares no fragment output, so no name --
    /// not `gl_FragColor`, not `gl_FragData[0]`, not a null name -- has a
    /// location, and asking is no error; an unlinked program has no
    /// locations to ask about (ES 3.0 2.12.5, GL_INVALID_OPERATION; dEQP
    /// negative_api.state.get_frag_data_location). This pinned 0 for an
    /// unlinked program until 2026-09-24, and 0 for every name of a linked
    /// one until issue #29148.
    #[test]
    fn an_es100_program_has_no_fragment_output_a_name_finds() {
        let gl = fresh();
        let linked = gl.program("passthrough.vert", "uniform_color.frag");
        // SAFETY: plain GL calls; the names are NUL-terminated or null.
        unsafe {
            for name in [c"gl_FragColor".as_ptr(), c"gl_FragData[0]".as_ptr(), c"".as_ptr(), core::ptr::null()] {
                assert_eq!(glGetFragDataLocation(linked, name), -1);
                assert_eq!(gl.error(), GL_NO_ERROR);
            }
            let p = glCreateProgram();
            assert_eq!(glGetFragDataLocation(p, core::ptr::null()), -1, "not linked");
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            assert_eq!(glGetFragDataLocation(p + 1, core::ptr::null()), -1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
    }

    /// ES 3.0 3.9.2: glGetFragDataLocation answers the location of the
    /// fragment output of that name, from the fragment shader's reflection:
    /// one output; two at locations 0 and 1 declared in the other order; an
    /// array, whose own name is its first element and whose `name[k]` is
    /// element k; -1 for any other name (an unknown one, a built-in, an
    /// element past the array, a subscript on an output that is not an
    /// array, a partial name). The embedded-webgl introspection test found
    /// this (issue #29148: `o_none` gave 0, and the second output 0).
    ///
    /// Revert check: answer 0 for every name of a linked program (the stub
    /// before #29148) and the -1 and location-1 rows fail.
    #[cfg(feature = "shaderc-online")]
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    #[test]
    fn frag_data_location_is_the_output_s_declared_location() {
        struct BackEnd(*const crate::shaderc::ShcBackend);
        impl Drop for BackEnd {
            fn drop(&mut self) {
                // SAFETY: restoring what was saved, under the suite's guard.
                unsafe { crate::shaderc::g_shaderc = self.0 };
            }
        }
        let gl = fresh();
        // SAFETY: the guard serialises the suite; the restorer puts it back.
        let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
        // SAFETY: as above; a static table pointer.
        unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
        const VS: &str = "#version 300 es\nin vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n";
        let link = |outs: &str, body: &str| -> GLuint {
            let fs = std::format!("#version 300 es\nprecision mediump float;\n{outs}\nvoid main() {{ {body} }}\n");
            let shader = |ty: GLenum, src: &str| {
                let src = std::ffi::CString::new(src).unwrap();
                // SAFETY: plain GL calls; one NUL-terminated source.
                unsafe {
                    let s = crate::gl::shader::glCreateShader(ty);
                    crate::gl::shader::glShaderSource(s, 1, &src.as_ptr(), core::ptr::null());
                    crate::gl::shader::glCompileShader(s);
                    s
                }
            };
            // SAFETY: plain GL calls on the shaders just made.
            unsafe {
                let p = glCreateProgram();
                crate::gl::program::glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
                crate::gl::program::glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
                crate::gl::program::glLinkProgram(p);
                let mut ok: GLint = 0;
                crate::gl::program::glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
                assert_eq!(ok, 1, "{fs}: link failed");
                p
            }
        };
        let at = |p: GLuint, name: &str| -> GLint {
            let name = std::ffi::CString::new(name).unwrap();
            // SAFETY: a linked program; a NUL-terminated name.
            let loc = unsafe { glGetFragDataLocation(p, name.as_ptr()) };
            assert_eq!(gl.error(), GL_NO_ERROR, "{name:?}");
            loc
        };
        let one = link("layout(location = 0) out vec4 o_color;", "o_color = vec4(1.0);");
        assert_eq!(at(one, "o_color"), 0);
        for name in ["o_none", "gl_FragColor", "o_color[0]", "o_colo", "o_color2", ""] {
            assert_eq!(at(one, name), -1, "{name}");
        }
        let two = link(
            "layout(location = 1) out vec4 o_second;\nlayout(location = 0) out vec4 o_first;",
            "o_first = vec4(1.0); o_second = vec4(0.5);",
        );
        assert_eq!((at(two, "o_first"), at(two, "o_second"), at(two, "o_none")), (0, 1, -1));
        let array = link("layout(location = 0) out vec4 o[2];", "o[0] = vec4(1.0); o[1] = vec4(0.5);");
        let got: std::vec::Vec<GLint> =
            ["o", "o[0]", "o[1]", "o[2]", "o[", "o[]", "o[-1]", "o[1]x"].iter().map(|n| at(array, n)).collect();
        assert_eq!(got, [0, 0, 1, -1, -1, -1, -1, -1]);
    }

    #[test]
    fn get_uniformuiv_is_the_signed_query_with_the_same_storage() {
        let gl = fresh();
        let mut u: GLuint = 5;
        let mut i: GLint = 5;
        // SAFETY: each pointer has room for one value.
        unsafe {
            let p = glCreateProgram();
            glGetUniformuiv(p, 0, &mut u);
            let e_u = glGetError();
            crate::gl::program::glGetUniformiv(p, 0, &mut i);
            let e_i = glGetError();
            assert_eq!((e_u, u), (e_i, i as GLuint), "the two forms answer alike");
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- application pointers ---- */

    #[test]
    fn the_name_arrays_are_read_and_written_unaligned() {
        let gl = fresh();
        /* names at an odd byte offset: a GLuint* the ABI does not align */
        let mut buf = [0u8; 1 + 2 * 4];
        let p = buf[1..].as_mut_ptr() as *mut GLuint;
        // SAFETY: `p` has room for two names (unaligned).
        unsafe {
            glGenSamplers(2, p);
            let a = u32::from_ne_bytes(buf[1..5].try_into().unwrap());
            let b = u32::from_ne_bytes(buf[5..9].try_into().unwrap());
            assert!(a != 0 && b != 0 && a != b);
            glBindSampler(0, a);
            assert_eq!(gl.error(), GL_NO_ERROR);
            let p = buf[1..].as_ptr() as *const GLuint;
            glDeleteSamplers(2, p);
            assert_eq!(glIsSampler(a), GL_FALSE_B);
            assert_eq!(bound_sampler(gl.ctx().index)[0], 0);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- per context, per share group ---- */

    #[test]
    fn queries_are_per_context_and_samplers_per_share_group() {
        let gl = fresh();
        let q = gen_query();
        let s = gen_sampler();
        let other: u8 = if gl.ctx().index == 0 { 1 } else { 0 };
        assert!(!queries(other)[q as usize].used, "another context's pool is untouched");
        assert!(queries(gl.ctx().index)[q as usize].used);
        for group in (0..MAX_SHARE_GROUPS as u8).filter(|&g| g != gl.ctx().group) {
            assert_eq!(samplers(group)[s as usize], Es3Sampler::FREE, "another group's pool is untouched");
        }
        assert!(samplers(gl.ctx().group)[s as usize].named);
    }
}
