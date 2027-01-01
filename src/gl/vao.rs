// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Vertex array objects (GL_OES_vertex_array_object; core in ES 3.0).
//!
//! A VAO snapshots the vertex-attribute arrays (glVertexAttribPointer layout +
//! the enable bits) and the ELEMENT_ARRAY_BUFFER binding. The library keeps the
//! currently bound VAO's state *live* in the context (`attribs` +
//! `bound_element_buffer`), exactly where the ES 2.0 path already reads it, so a
//! VAO object is just a saved copy swapped in on glBindVertexArray. The
//! ARRAY_BUFFER binding is deliberately not VAO state: glVertexAttribPointer
//! captures it into each attribute's `buffer` at call time.
//!
//! `vaos[0]` backs the default VAO (name 0): it holds the default's state while a
//! non-default VAO is bound. Generated names are 1..MAX_VERTEX_ARRAYS-1: the
//! first ones are the slots 1..MAX_VAOS-1 of `GlContext::vaos`, the rest are
//! records in heap chunks of the context slot, taken when a name first needs
//! one and kept until the context slot is reset (docs/notes/vertex-array-storage.md).
#![allow(non_snake_case)]

use super::buffer::debug_bind_hist;
use super::consts::*;
use super::context::{self, gl_trace, GlContext, GlVao, GlVertexAttrib, MAX_CONTEXTS, MAX_VAOS, MAX_VERTEX_ATTRIBS};
use super::high_water::{self, Table};
use super::types::*;
use crate::util::{self, Global};
use core::ffi::c_void;

/// Vertex array names a context can hold at once, the default one (0)
/// included: glGenVertexArrays answers GL_OUT_OF_MEMORY past them. The
/// first MAX_VAOS are `GlContext::vaos`; the others cost nothing until a
/// name needs one (heap chunks of [`CHUNK`] records), so this bounds only
/// the chunk directory and the used bitmap of each context slot.
pub const MAX_VERTEX_ARRAYS: usize = 4096;
/// Records per heap chunk.
const CHUNK: usize = 64;
/// Names past `GlContext::vaos`.
const HEAP_NAMES: usize = MAX_VERTEX_ARRAYS - MAX_VAOS;
const CHUNKS: usize = HEAP_NAMES.div_ceil(CHUNK);
const USED_WORDS: usize = HEAP_NAMES.div_ceil(64);

/// The vertex arrays of one context slot past `GlContext::vaos`: record
/// `i` (name `MAX_VAOS + i`) is `chunks[i / CHUNK][i % CHUNK]`, and bit `i`
/// of `used` mirrors its `GlVao::used`, so a new name is found without
/// reading the records. A chunk is a `util::calloc` block (all-zero is a
/// free record); chunks are taken lowest first and kept until
/// [`reset_context`], so the lowest free name is always in a chunk that
/// exists or in the next one to take.
struct VaoHeap {
    chunks: [*mut GlVao; CHUNKS],
    used: [u64; USED_WORDS],
}

/// Per context slot (index = `GlContext::index`), beside the pool, so that
/// the `#[repr(C)]` context the C suite reads does not change.
static HEAPS: Global<[VaoHeap; MAX_CONTEXTS]> = Global::zeroed();

fn heap(index: u8) -> &'static mut VaoHeap {
    // SAFETY: single-threaded by contract (util::Global); no caller keeps a
    // reference into HEAPS across a call to this module.
    unsafe { &mut HEAPS.get()[index as usize % MAX_CONTEXTS] }
}

/// The heap record of name `v` (`MAX_VAOS <= v < MAX_VERTEX_ARRAYS`) in
/// context slot `index`, used or free; `None` while its chunk is not taken.
fn heap_record(index: u8, v: usize) -> Option<&'static mut GlVao> {
    let i = v.checked_sub(MAX_VAOS).filter(|&i| i < HEAP_NAMES)?;
    let chunk = heap(index).chunks[i / CHUNK];
    // SAFETY: a non-null chunk is a live block of CHUNK records that only
    // this module reaches, freed only by `reset_context`.
    (!chunk.is_null()).then(|| unsafe { &mut *chunk.add(i % CHUNK) })
}

/// The record of name `v`, used or free: `GlContext::vaos[v]` or a heap
/// record. `None` for a name past the pool or whose chunk is not taken.
fn record(c: &mut GlContext, v: usize) -> Option<&mut GlVao> {
    if v < MAX_VAOS {
        c.vaos.get_mut(v)
    } else {
        heap_record(c.index, v)
    }
}

/// Is `v` a name glGenVertexArrays returned and nothing deleted since?
fn generated(c: &mut GlContext, v: GLuint) -> bool {
    v != 0 && record(c, v as usize).is_some_and(|o| o.used)
}

/// The heap names in use in context slot `index`.
fn heap_names(index: u8) -> impl Iterator<Item = usize> {
    let used = heap(index).used;
    (0..USED_WORDS).flat_map(move |w| {
        let mut bits = used[w];
        core::iter::from_fn(move || {
            (bits != 0).then(|| {
                let b = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                MAX_VAOS + w * 64 + b
            })
        })
    })
}

/// The lowest free name, its record taken (a chunk allocated for it when
/// it is the first of one), or `None`: every name is in use, or the heap
/// refused the chunk.
fn take_name(c: &mut GlContext) -> Option<usize> {
    if let Some(v) = (1..MAX_VAOS).find(|&v| !c.vaos[v].used) {
        return Some(v);
    }
    let h = heap(c.index);
    let i =
        h.used.iter().enumerate().find(|(_, w)| **w != u64::MAX).map(|(w, x)| w * 64 + x.trailing_ones() as usize)?;
    if i >= HEAP_NAMES {
        return None;
    }
    let chunk = &mut h.chunks[i / CHUNK];
    if chunk.is_null() {
        // SAFETY: a plain heap allocation; all-zero records are free ones.
        *chunk = unsafe { util::calloc(CHUNK, core::mem::size_of::<GlVao>()) } as *mut GlVao;
        if chunk.is_null() {
            return None;
        }
    }
    h.used[i / 64] |= 1 << (i % 64);
    Some(MAX_VAOS + i)
}

/// A context slot starts with no heap vertex arrays: the chunks a context
/// that had the slot before took go back to the heap. That context, if it is
/// only going now, lets go of the deleted buffers it holds.
pub(super) fn reset_context(index: u8) {
    super::tf::context_gone(index);
    let h = heap(index);
    for chunk in h.chunks.iter_mut().filter(|p| !p.is_null()) {
        // SAFETY: a block `take_name` took from util::calloc, freed once
        // (the pointer is cleared with it).
        unsafe { util::free(*chunk as *mut c_void) };
        *chunk = core::ptr::null_mut();
    }
    h.used = [0; USED_WORDS];
    high_water::emptied(Table::VertexArrays, index);
}

/// The generated names of `c` in use: `GlContext::vaos` past the default
/// object, then the heap records.
#[cfg(any(test, feature = "testutil"))]
pub(super) fn names_in_use(c: &GlContext) -> usize {
    c.vaos[1..].iter().filter(|v| v.used).count() + heap_names(c.index).count()
}

/// A VAO slot as memset(0) leaves it.
const fn zeroed_vao() -> GlVao {
    const ATTRIB: GlVertexAttrib = GlVertexAttrib {
        enabled: false,
        buffer: 0,
        size: 0,
        type_: 0,
        normalized: 0,
        stride: 0,
        offset: 0,
        divisor: 0,
        integer: false,
    };
    GlVao { used: false, attribs: [ATTRIB; MAX_VERTEX_ATTRIBS], element_buffer: 0 }
}

/// `GlVao::element_buffer` of a name glGenVertexArrays returned that has not
/// been bound yet. ES 3.0 6.1.10: such a name is not a vertex array object
/// until the first glBindVertexArray creates it, so glIsVertexArray answers
/// GL_FALSE for it. `GlVao` (a C-view struct, see context.rs) has no field for
/// that state; no buffer name reaches `u32::MAX` (names are table indices), so
/// the element binding carries it and the first bind replaces it with 0.
const VAO_NOT_YET_BOUND: GLuint = GLuint::MAX;

/// Application pointers to GLuint arrays carry no alignment guarantee: the
/// names are read and written one by one, unaligned.
///
/// # Safety
/// `p` must be valid for reading `i + 1` GLuints.
unsafe fn name_at(p: *const GLuint, i: usize) -> GLuint {
    p.wrapping_add(i).read_unaligned()
}

/// Does a vertex array object of `c` still attach buffer slot `slot`?
/// Deleting a buffer resets its bindings in the current context and the bound
/// vertex array object only; the attachments of the other vertex array objects stay
/// (ES 3.0 D.1.2), so the storage has to outlive the name for them
/// (`tf::on_buffer_delete`, which asks every context of the share group). The
/// bound object's state is the live one.
pub(super) fn holds_buffer(c: &GlContext, slot: GLuint) -> bool {
    let holds =
        |attribs: &[GlVertexAttrib], element: GLuint| element == slot || attribs.iter().any(|a| a.buffer == slot);
    let bound = c.bound_vertex_array as usize;
    holds(&c.attribs, c.bound_element_buffer)
        || c.vaos.iter().enumerate().any(|(v, o)| v != bound && holds(&o.attribs, o.element_buffer))
        || heap_names(c.index)
            .filter(|&v| v != bound)
            .filter_map(|v| heap_record(c.index, v))
            .any(|o| holds(&o.attribs, o.element_buffer))
}

/// The orphan in buffer slot `from` moved to slot `to` (`buffer::move_orphan`):
/// every vertex array object of `c` that attaches it follows. That includes
/// the bound one, whose state is the live `c.attribs` / `c.bound_element_buffer`:
/// an object unbound at the delete keeps the orphan and may be bound again
/// before the name is. `to` 0: the orphan was freed, the attachments go.
pub(super) fn orphan_moved(c: &mut GlContext, from: GLuint, to: GLuint) {
    let follow = |attribs: &mut [GlVertexAttrib], element: &mut GLuint| {
        for a in attribs.iter_mut().filter(|a| a.buffer == from) {
            a.buffer = to;
        }
        if *element == from {
            *element = to;
        }
    };
    follow(&mut c.attribs, &mut c.bound_element_buffer);
    /* every slot, as `holds_buffer`: `vaos[0]` keeps the default object's
     * state while another one is bound, and a free slot attaches nothing */
    for o in c.vaos.iter_mut() {
        follow(&mut o.attribs, &mut o.element_buffer);
    }
    for v in heap_names(c.index) {
        if let Some(o) = heap_record(c.index, v) {
            follow(&mut o.attribs, &mut o.element_buffer);
        }
    }
}

/// The buffer slots vertex array object `v` attaches (the element array
/// buffer first, 0 where there is none).
fn buffers_of(c: &GlContext, v: usize) -> [GLuint; MAX_VERTEX_ATTRIBS + 1] {
    let mut out = [0; MAX_VERTEX_ATTRIBS + 1];
    let (attribs, element) = if v == c.bound_vertex_array as usize {
        (&c.attribs, c.bound_element_buffer)
    } else if v < MAX_VAOS {
        (&c.vaos[v].attribs, c.vaos[v].element_buffer)
    } else {
        match heap_record(c.index, v) {
            Some(o) => (&o.attribs, o.element_buffer),
            None => return out,
        }
    };
    out[0] = element;
    for (o, a) in out[1..].iter_mut().zip(attribs.iter()) {
        *o = a.buffer;
    }
    out
}

/// Copy the live state into the record of `v` (a generated name or 0).
fn vao_save_live(c: &mut GlContext, v: usize) {
    if v < MAX_VAOS {
        c.vaos[v].attribs = c.attribs;
        c.vaos[v].element_buffer = c.bound_element_buffer;
    } else if let Some(o) = heap_record(c.index, v) {
        o.attribs = c.attribs;
        o.element_buffer = c.bound_element_buffer;
    }
}

/// Make the record of `v` (a generated name or 0) the live state.
fn vao_load_live(c: &mut GlContext, v: usize) {
    if v < MAX_VAOS {
        c.attribs = c.vaos[v].attribs;
        c.bound_element_buffer = c.vaos[v].element_buffer;
    } else if let Some(o) = heap_record(c.index, v) {
        c.attribs = o.attribs;
        c.bound_element_buffer = o.element_buffer;
    }
}

#[no_mangle]
pub unsafe extern "C" fn glGenVertexArraysOES(n: GLsizei, arrays: *mut GLuint) {
    gl_trace!(glGenVertexArraysOES);
    let Some(c) = context::current() else { return };
    if arrays.is_null() {
        return;
    }
    if n < 0 {
        c.set_error(GL_INVALID_VALUE, "glGenVertexArraysOES");
        return;
    }
    let n = n as usize;
    let mut made = 0usize;
    while made < n {
        let Some(h) = take_name(c) else { break };
        if let Some(vao) = record(c, h) {
            *vao = zeroed_vao();
            vao.used = true;
            vao.element_buffer = VAO_NOT_YET_BOUND;
            high_water::took(Table::VertexArrays, c.index);
        }
        // SAFETY: the application passes room for `n` names (n >= 0
        // checked above); written unaligned (see name_at).
        arrays.wrapping_add(made).write_unaligned(h as GLuint);
        made += 1;
    }
    if made < n {
        /* every name in use, or no heap for the next chunk, as a full
         * buffer or texture pool: 0 is not a vertex array name */
        for i in made..n {
            // SAFETY: as above.
            arrays.wrapping_add(i).write_unaligned(0);
        }
        c.set_error(GL_OUT_OF_MEMORY, "glGenVertexArraysOES");
    }
}

#[no_mangle]
pub unsafe extern "C" fn glBindVertexArrayOES(array: GLuint) {
    gl_trace!(glBindVertexArrayOES);
    let Some(c) = context::current() else { return };
    if array != 0 && !generated(c, array) {
        c.set_error(GL_INVALID_OPERATION, "glBindVertexArrayOES"); /* not a name returned by glGenVertexArrays */
        return;
    }
    debug_bind_hist(3, array);
    if array == c.bound_vertex_array {
        return;
    }
    if let Some(o) = record(c, array as usize).filter(|o| o.element_buffer == VAO_NOT_YET_BOUND) {
        o.element_buffer = 0; /* the first bind creates the object */
    }
    vao_save_live(c, c.bound_vertex_array as usize);
    vao_load_live(c, array as usize);
    c.bound_vertex_array = array;
}

#[no_mangle]
pub unsafe extern "C" fn glDeleteVertexArraysOES(n: GLsizei, arrays: *const GLuint) {
    gl_trace!(glDeleteVertexArraysOES);
    let Some(c) = context::current() else { return };
    /* a negative count is the error whatever the pointer (dEQP-GLES3
     * negative_api.vertex_array.delete_vertex_arrays passes null) */
    if n < 0 {
        c.set_error(GL_INVALID_VALUE, "glDeleteVertexArraysOES");
        return;
    }
    if arrays.is_null() {
        return;
    }
    for i in 0..n as usize {
        // SAFETY: the application passes `n` names (n >= 0 checked above).
        let h = name_at(arrays, i);
        if !generated(c, h) {
            continue;
        }
        let held = buffers_of(c, h as usize);
        if h == c.bound_vertex_array {
            /* deleting the bound VAO reverts the binding to the default (0) */
            vao_load_live(c, 0);
            c.bound_vertex_array = 0;
        }
        if let Some(o) = record(c, h as usize) {
            *o = zeroed_vao();
        }
        high_water::gave(Table::VertexArrays, c.index);
        if let Some(i) = (h as usize).checked_sub(MAX_VAOS) {
            heap(c.index).used[i / 64] &= !(1 << (i % 64));
        }
        /* a deleted buffer only this object attached is freed now */
        for slot in held {
            super::tf::release_slot(c, slot);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn glIsVertexArrayOES(array: GLuint) -> GLboolean {
    gl_trace!(glIsVertexArrayOES);
    let Some(c) = context::current() else { return GL_FALSE_B };
    if array == 0 {
        return GL_FALSE_B;
    }
    if record(c, array as usize).is_some_and(|v| v.used && v.element_buffer != VAO_NOT_YET_BOUND) {
        GL_TRUE_B
    } else {
        GL_FALSE_B
    }
}

/* GL_OES_vertex_array_object became core in OpenGL ES 3.0 under names without
 * the suffix. They are the same objects and the same calls; an application
 * built against gl3.h (and dEQP, which resolves every ES 3.0 entry point and
 * calls it unconditionally) sees only these. */

/// # Safety
/// As [`glGenVertexArraysOES`].
#[no_mangle]
pub unsafe extern "C" fn glGenVertexArrays(n: GLsizei, arrays: *mut GLuint) {
    // SAFETY: the caller's contract, forwarded.
    unsafe { glGenVertexArraysOES(n, arrays) };
}

/// # Safety
/// As [`glBindVertexArrayOES`].
#[no_mangle]
pub unsafe extern "C" fn glBindVertexArray(array: GLuint) {
    // SAFETY: as above.
    unsafe { glBindVertexArrayOES(array) };
}

/// # Safety
/// As [`glDeleteVertexArraysOES`].
#[no_mangle]
pub unsafe extern "C" fn glDeleteVertexArrays(n: GLsizei, arrays: *const GLuint) {
    // SAFETY: as above.
    unsafe { glDeleteVertexArraysOES(n, arrays) };
}

/// # Safety
/// As [`glIsVertexArrayOES`].
#[no_mangle]
pub unsafe extern "C" fn glIsVertexArray(array: GLuint) -> GLboolean {
    // SAFETY: as above.
    unsafe { glIsVertexArrayOES(array) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gl::buffer::{glBindBuffer, glDeleteBuffers, glGenBuffers};
    use crate::gl::vertex::*;
    use crate::testutil::TestGl;

    fn gen_vao() -> GLuint {
        let mut v = 0;
        // SAFETY: room for one name.
        unsafe { glGenVertexArraysOES(1, &mut v) };
        assert_ne!(v, 0);
        v
    }

    fn gen_buffer() -> GLuint {
        let mut h = 0;
        // SAFETY: room for one name.
        unsafe { glGenBuffers(1, &mut h) };
        assert_ne!(h, 0);
        h
    }

    fn binding() -> GLint {
        let mut v = -1;
        // SAFETY: room for one value.
        unsafe { crate::gl::state::glGetIntegerv(GL_VERTEX_ARRAY_BINDING, &mut v) };
        v
    }

    fn element_binding() -> GLint {
        let mut v = -1;
        // SAFETY: room for one value.
        unsafe { crate::gl::state::glGetIntegerv(GL_ELEMENT_ARRAY_BUFFER_BINDING, &mut v) };
        v
    }

    #[test]
    fn zeroed_vao_is_the_default_array_state() {
        let v = zeroed_vao();
        assert!(!v.used);
        assert_eq!(v.element_buffer, 0);
        assert!(v.attribs.iter().all(|a| !a.enabled && a.buffer == 0 && a.offset == 0 && a.divisor == 0 && !a.integer));
    }

    #[test]
    fn gen_returns_distinct_nonzero_names() {
        let gl = TestGl::new(8, 8);
        let mut names = [0; 4];
        // SAFETY: room for four names.
        unsafe { glGenVertexArraysOES(4, names.as_mut_ptr()) };
        for (i, n) in names.iter().enumerate() {
            assert!(*n != 0 && (*n as usize) < MAX_VERTEX_ARRAYS);
            assert!(!names[..i].contains(n));
        }
        assert!(!names.contains(&gen_vao()));
        assert_eq!(binding(), 0, "generating does not bind");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn gen_negative_count_is_invalid_value() {
        let gl = TestGl::new(8, 8);
        let mut v = 55;
        // SAFETY: nothing is written for n < 0; null is tolerated.
        unsafe {
            glGenVertexArraysOES(-1, &mut v);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            glGenVertexArraysOES(2, core::ptr::null_mut());
        }
        assert_eq!(v, 55);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// Past the last name glGenVertexArrays writes 0 for each name it could
    /// not make and raises GL_OUT_OF_MEMORY, as a full buffer or texture
    /// pool does; the names it made are valid.
    #[test]
    fn gen_beyond_the_pool_returns_zero_names_and_out_of_memory() {
        let gl = TestGl::new(8, 8);
        let mut names = [77; MAX_VERTEX_ARRAYS + 1];
        // SAFETY: room for every name asked for.
        unsafe { glGenVertexArraysOES(names.len() as GLsizei, names.as_mut_ptr()) };
        /* name 0 is the default vertex array: MAX_VERTEX_ARRAYS - 1 names exist */
        let made = MAX_VERTEX_ARRAYS - 1;
        assert!(names[..made].iter().enumerate().all(|(i, &n)| n == i as GLuint + 1), "lowest names first");
        assert_eq!(names[made..], [0, 0]);
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let mut more = [77; 2];
        // SAFETY: room for two names; the ES 3.0 entry point is the same call.
        unsafe { glGenVertexArrays(2, more.as_mut_ptr()) };
        assert_eq!(more, [0, 0]);
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY, "glGenVertexArrays too");
        // SAFETY: valid names, one in GlContext::vaos and one on the heap.
        unsafe { glDeleteVertexArraysOES(2, [names[3], names[2000]].as_ptr()) };
        assert_eq!(gen_vao(), names[3], "a deleted name is available again");
        assert_eq!(gen_vao(), names[2000]);
        assert_eq!(gl.error(), GL_NO_ERROR);
        // SAFETY: plain GL calls on the last name.
        unsafe {
            glBindVertexArrayOES(names[made - 1]);
            assert_eq!(binding(), names[made - 1] as GLint);
            assert_eq!(glIsVertexArrayOES(names[made - 1]), GL_TRUE_B);
            glDeleteVertexArraysOES(made as GLsizei, names.as_ptr());
        }
        assert_eq!(binding(), 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// A map client's load: 1200 vertex arrays alive in one context, each
    /// with its own attribute layout and element buffer binding. Each array
    /// keeps its state across the binds of all the others, and the default
    /// vertex array keeps its own.
    #[test]
    fn twelve_hundred_vertex_arrays_keep_their_own_state() {
        const N: usize = 1200;
        /* arrays share buffers, as a map's segments share a tile's
         * buffers, and differ in the offsets, layout and divisor */
        const IBOS: usize = 400;
        const VBOS: usize = 100;
        let gl = TestGl::new(8, 8);
        let ibos: [GLuint; IBOS] = core::array::from_fn(|_| gen_buffer());
        let vbos: [GLuint; VBOS] = core::array::from_fn(|_| gen_buffer());
        let default_ibo = gen_buffer();
        let mut names = [0; N];
        // SAFETY: plain GL calls; the pointers are buffer offsets.
        unsafe {
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, default_ibo);
            glVertexAttribPointer(0, 4, GL_UNSIGNED_BYTE, 1, 0, 3 as *const c_void);
            glEnableVertexAttribArray(0);
            glGenVertexArrays(N as GLsizei, names.as_mut_ptr());
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(names.iter().enumerate().all(|(i, &n)| n == i as GLuint + 1));
        let attr = |i: usize| (i % MAX_VERTEX_ATTRIBS) as GLuint;
        for (i, &v) in names.iter().enumerate() {
            // SAFETY: plain GL calls; the pointers are buffer offsets.
            unsafe {
                assert_eq!(glIsVertexArray(v), GL_FALSE_B, "not an object until bound");
                glBindVertexArray(v);
                assert_eq!(glIsVertexArray(v), GL_TRUE_B);
                glBindBuffer(GL_ARRAY_BUFFER, vbos[i % VBOS]);
                glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibos[i % IBOS]);
                glVertexAttribPointer(
                    attr(i),
                    1 + (i % 4) as GLint,
                    GL_FLOAT,
                    0,
                    4 * (i % 7) as GLsizei,
                    (16 * i) as *const c_void,
                );
                glVertexAttribDivisor(attr(i), i as GLuint);
                glEnableVertexAttribArray(attr(i));
            }
        }
        // SAFETY: plain GL call.
        unsafe { glBindVertexArray(0) };
        let c = gl.ctx();
        assert!(c.attribs[0].enabled && (c.attribs[0].type_, c.attribs[0].offset) == (GL_UNSIGNED_BYTE, 3));
        assert!(c.attribs[1..].iter().all(|a| !a.enabled && a.divisor == 0), "the default vertex array is untouched");
        assert_eq!(element_binding() as GLuint, default_ibo);
        for (i, &v) in names.iter().enumerate().rev() {
            // SAFETY: plain GL call.
            unsafe { glBindVertexArray(v) };
            let c = gl.ctx();
            let a = c.attribs[attr(i) as usize];
            assert!(a.enabled, "array {v}");
            assert_eq!(
                (a.buffer, a.size, a.type_, a.stride, a.offset, a.divisor),
                (vbos[i % VBOS], 1 + (i % 4) as GLint, GL_FLOAT, 4 * (i % 7) as GLsizei, 16 * i, i as GLuint),
                "array {v}"
            );
            assert_eq!(c.attribs.iter().filter(|a| a.enabled).count(), 1, "array {v}");
            assert_eq!(element_binding() as GLuint, ibos[i % IBOS], "array {v}");
            assert_eq!(binding(), v as GLint);
        }
        // SAFETY: plain GL calls.
        unsafe {
            glBindVertexArray(0);
            glDeleteVertexArrays(N as GLsizei, names.as_ptr());
            assert!(names.iter().all(|&v| glIsVertexArray(v) == GL_FALSE_B));
        }
        assert_eq!(element_binding() as GLuint, default_ibo);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// A name past `GlContext::vaos` that is deleted is the next one made,
    /// and comes back as a new object: no state of the old one, not an
    /// object until it is bound.
    #[test]
    fn a_deleted_heap_name_is_reused_as_a_new_object() {
        let gl = TestGl::new(8, 8);
        let ibo = gen_buffer();
        let mut names = [0; 3 * MAX_VAOS];
        // SAFETY: room for every name.
        unsafe { glGenVertexArraysOES(names.len() as GLsizei, names.as_mut_ptr()) };
        let v = names[2 * MAX_VAOS];
        assert!(v as usize >= MAX_VAOS);
        // SAFETY: plain GL calls.
        unsafe {
            glBindVertexArrayOES(v);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
            glEnableVertexAttribArray(7);
            glDeleteVertexArraysOES(1, &v);
            assert_eq!(binding(), 0, "deleting the bound array binds the default");
            assert_eq!(glIsVertexArrayOES(v), GL_FALSE_B);
            glBindVertexArrayOES(v);
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "the name is gone");
        }
        assert_eq!(gen_vao(), v);
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glIsVertexArrayOES(v), GL_FALSE_B, "false until bound again");
            glBindVertexArrayOES(v);
        }
        assert!(!gl.ctx().attribs[7].enabled);
        assert_eq!(element_binding(), 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// The heap records count as holders of a deleted buffer, as the ones
    /// in `GlContext::vaos` do (ES 3.0 D.1.2), and deleting the last one
    /// frees it.
    #[test]
    fn a_heap_vertex_array_keeps_a_deleted_buffer_until_it_is_deleted() {
        use crate::gl::buffer::glBufferData;
        let gl = TestGl::new(8, 8);
        let vbo = gen_buffer();
        let mut names = [0; 2 * MAX_VAOS];
        // SAFETY: room for every name.
        unsafe { glGenVertexArraysOES(names.len() as GLsizei, names.as_mut_ptr()) };
        let v = names[names.len() - 1];
        assert!(v as usize >= MAX_VAOS);
        // SAFETY: plain GL calls; the data are 16 zero bytes.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBufferData(GL_ARRAY_BUFFER, 16, [0u8; 16].as_ptr().cast(), GL_STATIC_DRAW);
            let allocs = gl.live_allocs();
            glBindVertexArrayOES(v);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
            glBindVertexArrayOES(0);
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            glDeleteBuffers(1, &vbo);
            assert_eq!(gl.live_allocs(), allocs, "kept for the array");
            assert_ne!(gen_buffer(), vbo, "the slot is still held");
            glBindVertexArrayOES(v);
            assert_eq!(gl.ctx().attribs[0].buffer, vbo);
            glBindVertexArrayOES(0);
            glDeleteVertexArraysOES(1, &v);
            assert_eq!(gl.live_allocs(), allocs - 1, "the last holder let go");
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// A context slot starts without heap records, whatever the context
    /// that had it before made.
    #[test]
    fn a_new_context_has_no_heap_vertex_arrays() {
        {
            let _gl = TestGl::new(8, 8);
            let mut names = [0; 2 * MAX_VAOS];
            // SAFETY: room for every name.
            unsafe { glGenVertexArraysOES(names.len() as GLsizei, names.as_mut_ptr()) };
        }
        let gl = TestGl::new(8, 8);
        let h = heap(gl.ctx().index);
        assert!(h.chunks.iter().all(|p| p.is_null()) && h.used.iter().all(|&w| w == 0));
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glIsVertexArrayOES(MAX_VAOS as GLuint), GL_FALSE_B);
            glBindVertexArrayOES(MAX_VAOS as GLuint);
        }
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }

    #[test]
    fn is_vertex_array_is_false_until_first_bound() {
        let gl = TestGl::new(8, 8);
        let v = gen_vao();
        // SAFETY: plain GL calls.
        unsafe {
            assert_eq!(glIsVertexArrayOES(v), GL_FALSE_B);
            glBindVertexArrayOES(v);
            assert_eq!(glIsVertexArrayOES(v), GL_TRUE_B);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn is_vertex_array_for_bound_zero_unknown_and_deleted_names() {
        let gl = TestGl::new(8, 8);
        let v = gen_vao();
        // SAFETY: plain GL calls.
        unsafe {
            glBindVertexArrayOES(v);
            assert_eq!(glIsVertexArrayOES(v), GL_TRUE_B);
            assert_eq!(glIsVertexArrayOES(0), GL_FALSE_B, "the default VAO is not an object name");
            assert_eq!(glIsVertexArrayOES(v + 1), GL_FALSE_B);
            assert_eq!(glIsVertexArrayOES(MAX_VAOS as GLuint), GL_FALSE_B);
            assert_eq!(glIsVertexArrayOES(MAX_VERTEX_ARRAYS as GLuint), GL_FALSE_B);
            assert_eq!(glIsVertexArrayOES(GLuint::MAX), GL_FALSE_B);
            glDeleteVertexArraysOES(1, &v);
            assert_eq!(glIsVertexArrayOES(v), GL_FALSE_B);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn bind_updates_the_binding_query() {
        let gl = TestGl::new(8, 8);
        let v = gen_vao();
        assert_eq!(binding(), 0);
        // SAFETY: plain GL calls.
        unsafe { glBindVertexArrayOES(v) };
        assert_eq!(binding(), v as GLint);
        // SAFETY: plain GL calls.
        unsafe { glBindVertexArrayOES(0) };
        assert_eq!(binding(), 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn bind_of_a_name_that_was_not_generated_is_invalid_operation() {
        let gl = TestGl::new(8, 8);
        let v = gen_vao();
        // SAFETY: plain GL calls.
        unsafe {
            glBindVertexArrayOES(v);
            glBindVertexArrayOES(v + 1);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glBindVertexArrayOES(MAX_VAOS as GLuint);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glBindVertexArrayOES(MAX_VERTEX_ARRAYS as GLuint);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
            glBindVertexArrayOES(GLuint::MAX);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
        assert_eq!(binding(), v as GLint, "the binding is unchanged");
    }

    #[test]
    fn a_new_vao_starts_with_default_array_state() {
        let gl = TestGl::new(8, 8);
        let (vbo, ibo) = (gen_buffer(), gen_buffer());
        // SAFETY: plain GL calls.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
            glVertexAttribPointer(0, 2, GL_SHORT, 1, 8, 4 as *const c_void);
            glEnableVertexAttribArray(0);
            glVertexAttribDivisor(0, 2);
            glBindVertexArrayOES(gen_vao());
        }
        let c = gl.ctx();
        let a = c.attribs[0];
        assert!(!a.enabled && !a.integer);
        assert_eq!((a.buffer, a.size, a.type_, a.normalized, a.stride, a.offset, a.divisor), (0, 0, 0, 0, 0, 0, 0));
        assert_eq!(element_binding(), 0);
        assert_eq!(c.bound_array_buffer, vbo, "ARRAY_BUFFER is not VAO state");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// ES 3.0 D.1.2 (dEQP lifetime.attach.deleted_input.buffer_vertex_array):
    /// a buffer deleted while a vertex array object that is not bound
    /// attaches it keeps its storage for that object, and the name of a
    /// buffer generated afterwards is another one. The last holder letting
    /// go frees it.
    #[test]
    fn a_deleted_buffer_lives_on_for_the_vertex_array_that_attaches_it() {
        use crate::gl::buffer::{glBufferData, glIsBuffer};
        let gl = TestGl::new(8, 8);
        let (vbo, ibo) = (gen_buffer(), gen_buffer());
        let v = gen_vao();
        let allocs;
        // SAFETY: plain GL calls; the data are 16 zero bytes.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBufferData(GL_ARRAY_BUFFER, 16, [0u8; 16].as_ptr().cast(), GL_STATIC_DRAW);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
            glBufferData(GL_ELEMENT_ARRAY_BUFFER, 16, [0u8; 16].as_ptr().cast(), GL_STATIC_DRAW);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            allocs = gl.live_allocs();

            glBindVertexArrayOES(v);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            glBindVertexArrayOES(0);

            glDeleteBuffers(2, [vbo, ibo].as_ptr());
            assert_eq!(gl.error(), GL_NO_ERROR);
            assert_eq!(glIsBuffer(vbo), GL_FALSE_B, "the name is gone");
            assert_eq!(gl.live_allocs(), allocs, "the storage is kept for the object");
        }
        let (fresh_a, fresh_b) = (gen_buffer(), gen_buffer());
        assert!(![vbo, ibo].contains(&fresh_a) && ![vbo, ibo].contains(&fresh_b), "no name of a buffer still attached");
        // SAFETY: plain GL calls.
        unsafe {
            glBindVertexArrayOES(v);
            assert_eq!(gl.ctx().attribs[0].buffer, vbo, "the attachment answers the old name");
            assert_eq!(element_binding() as GLuint, ibo);
            assert_eq!(gl.live_allocs(), allocs, "binding it again frees nothing");
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
            assert_eq!(gl.live_allocs(), allocs - 1, "the element buffer's last holder let go");
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
            assert_eq!(gl.live_allocs(), allocs - 2, "so did the attribute's");
            glBindVertexArrayOES(0);
            glDeleteVertexArraysOES(1, &v);
            assert_eq!(gl.error(), GL_NO_ERROR);
        }
    }

    /// Deleting the vertex array object that is the last holder frees the
    /// deleted buffers it attached.
    #[test]
    fn deleting_the_last_vertex_array_that_attaches_a_deleted_buffer_frees_it() {
        use crate::gl::buffer::glBufferData;
        let gl = TestGl::new(8, 8);
        let vbo = gen_buffer();
        let v = gen_vao();
        let allocs;
        // SAFETY: plain GL calls.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBufferData(GL_ARRAY_BUFFER, 16, [0u8; 16].as_ptr().cast(), GL_STATIC_DRAW);
            allocs = gl.live_allocs();
            glBindVertexArrayOES(v);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
            glBindVertexArrayOES(0);
            glDeleteBuffers(1, &vbo);
            assert_eq!(gl.live_allocs(), allocs);
            glDeleteVertexArraysOES(1, &v);
            assert_eq!(gl.live_allocs(), allocs - 1);
            assert_eq!(gl.error(), GL_NO_ERROR);
        }
    }

    /// The bound vertex array object's attachment is reset with the buffer
    /// (ES 2.0.25 2.9), as before: nothing is kept for it.
    #[test]
    fn deleting_a_buffer_resets_the_bound_vertex_array_attachment() {
        use crate::gl::buffer::glBufferData;
        let gl = TestGl::new(8, 8);
        let vbo = gen_buffer();
        let v = gen_vao();
        // SAFETY: plain GL calls.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBufferData(GL_ARRAY_BUFFER, 16, [0u8; 16].as_ptr().cast(), GL_STATIC_DRAW);
            let allocs = gl.live_allocs();
            glBindVertexArrayOES(v);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
            glDeleteBuffers(1, &vbo);
            assert_eq!(gl.ctx().attribs[0].buffer, 0);
            assert_eq!(gl.live_allocs(), allocs - 1);
            assert_eq!(gl.error(), GL_NO_ERROR);
        }
    }

    #[test]
    fn vao_snapshots_and_restores_arrays_and_the_element_buffer() {
        let gl = TestGl::new(8, 8);
        let (vbo_a, ibo_a, vbo_b, ibo_b) = (gen_buffer(), gen_buffer(), gen_buffer(), gen_buffer());
        let (va, vb) = (gen_vao(), gen_vao());
        // SAFETY: plain GL calls; the pointers are buffer offsets.
        unsafe {
            glBindVertexArrayOES(va);
            glBindBuffer(GL_ARRAY_BUFFER, vbo_a);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo_a);
            glVertexAttribPointer(1, 3, GL_FLOAT, 0, 12, core::ptr::null());
            glEnableVertexAttribArray(1);

            glBindVertexArrayOES(vb);
            glBindBuffer(GL_ARRAY_BUFFER, vbo_b);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo_b);
            glVertexAttribIPointer(2, 1, GL_UNSIGNED_BYTE, 4, 7 as *const c_void);
            glVertexAttribDivisor(2, 5);
            glEnableVertexAttribArray(2);

            glBindVertexArrayOES(va);
        }
        let c = gl.ctx();
        assert_eq!(c.bound_element_buffer, ibo_a);
        let a1 = c.attribs[1];
        assert!(a1.enabled);
        assert_eq!((a1.buffer, a1.size, a1.type_, a1.stride, a1.offset), (vbo_a, 3, GL_FLOAT, 12, 0));
        assert!(!c.attribs[2].enabled, "vb's attribute 2 does not leak into va");
        assert_eq!(c.attribs[2].divisor, 0);

        // SAFETY: plain GL calls.
        unsafe { glBindVertexArrayOES(vb) };
        let c = gl.ctx();
        assert_eq!(c.bound_element_buffer, ibo_b);
        let a2 = c.attribs[2];
        assert!(a2.enabled && a2.integer);
        assert_eq!(
            (a2.buffer, a2.size, a2.type_, a2.stride, a2.offset, a2.divisor),
            (vbo_b, 1, GL_UNSIGNED_BYTE, 4, 7, 5)
        );
        assert!(!c.attribs[1].enabled);
        assert_eq!(c.bound_array_buffer, vbo_b, "ARRAY_BUFFER follows the last glBindBuffer, not the VAO");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn the_default_vao_keeps_its_state_across_other_bindings() {
        let gl = TestGl::new(8, 8);
        let ibo = gen_buffer();
        let v = gen_vao();
        // SAFETY: plain GL calls.
        unsafe {
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
            glVertexAttribPointer(0, 4, GL_UNSIGNED_BYTE, 1, 0, 3 as *const c_void);
            glEnableVertexAttribArray(0);

            glBindVertexArrayOES(v);
            glDisableVertexAttribArray(0);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
            glBindVertexArrayOES(0);
        }
        let c = gl.ctx();
        assert!(c.attribs[0].enabled);
        assert_eq!((c.attribs[0].type_, c.attribs[0].offset), (GL_UNSIGNED_BYTE, 3));
        assert_eq!(c.bound_element_buffer, ibo);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn rebinding_the_bound_vao_keeps_the_live_state() {
        let gl = TestGl::new(8, 8);
        let v = gen_vao();
        // SAFETY: plain GL calls.
        unsafe {
            glBindVertexArrayOES(v);
            glEnableVertexAttribArray(3);
            glBindVertexArrayOES(v);
        }
        assert!(gl.ctx().attribs[3].enabled);
        assert_eq!(binding(), v as GLint);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn current_attribute_values_are_not_vao_state() {
        let gl = TestGl::new(8, 8);
        // SAFETY: plain GL calls.
        unsafe {
            glVertexAttrib4f(0, 1.0, 2.0, 3.0, 4.0);
            glBindVertexArrayOES(gen_vao());
        }
        assert_eq!(gl.ctx().current_attrib[0], [1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn deleting_the_bound_vao_reverts_to_the_default_vao() {
        let gl = TestGl::new(8, 8);
        let (ibo0, ibo1) = (gen_buffer(), gen_buffer());
        let v = gen_vao();
        // SAFETY: plain GL calls.
        unsafe {
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo0);
            glEnableVertexAttribArray(0);

            glBindVertexArrayOES(v);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo1);
            glEnableVertexAttribArray(5);
            glDeleteVertexArraysOES(1, &v);
        }
        assert_eq!(binding(), 0);
        let c = gl.ctx();
        assert!(c.attribs[0].enabled && !c.attribs[5].enabled, "the default VAO's arrays are live again");
        assert_eq!(c.bound_element_buffer, ibo0);
        assert!(!c.vaos[v as usize].used);
        assert_eq!(gl.error(), GL_NO_ERROR);
        // SAFETY: plain GL calls.
        unsafe { glBindVertexArrayOES(v) };
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "the name is gone");
    }

    #[test]
    fn deleting_an_unbound_vao_keeps_the_current_one() {
        let gl = TestGl::new(8, 8);
        let (keep, victim) = (gen_vao(), gen_vao());
        // SAFETY: plain GL calls.
        unsafe {
            glBindVertexArrayOES(keep);
            glEnableVertexAttribArray(1);
            glDeleteVertexArraysOES(1, &victim);
        }
        assert_eq!(binding(), keep as GLint);
        assert!(gl.ctx().attribs[1].enabled);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn a_reused_name_does_not_inherit_the_deleted_vaos_state() {
        let gl = TestGl::new(8, 8);
        let v = gen_vao();
        // SAFETY: plain GL calls.
        unsafe {
            glBindVertexArrayOES(v);
            glEnableVertexAttribArray(2);
            glBindVertexArrayOES(0); /* saves the state into the slot */
            glDeleteVertexArraysOES(1, &v);
        }
        let again = gen_vao();
        assert_eq!(again, v);
        // SAFETY: plain GL calls.
        unsafe { glBindVertexArrayOES(again) };
        assert!(!gl.ctx().attribs[2].enabled);
    }

    #[test]
    fn delete_ignores_zero_and_unknown_names_and_rejects_a_negative_count() {
        let gl = TestGl::new(8, 8);
        let v = gen_vao();
        let names = [0, v + 1, MAX_VAOS as GLuint, MAX_VERTEX_ARRAYS as GLuint, GLuint::MAX];
        // SAFETY: `names` holds the four names passed; null is tolerated.
        unsafe {
            glBindVertexArrayOES(v);
            glDeleteVertexArraysOES(names.len() as GLsizei, names.as_ptr());
            glDeleteVertexArraysOES(1, core::ptr::null());
            assert_eq!(gl.error(), GL_NO_ERROR);
            glDeleteVertexArraysOES(-1, &v);
            assert_eq!(gl.error(), GL_INVALID_VALUE);
            assert_eq!(glIsVertexArrayOES(v), GL_TRUE_B);
        }
    }

    /// A negative count is GL_INVALID_VALUE whatever the pointer (dEQP-GLES3
    /// negative_api.vertex_array.delete_vertex_arrays passes null); the null
    /// early-out came first until 2026-09-24.
    #[test]
    fn delete_vertex_arrays_with_a_negative_count_and_null_is_invalid_value() {
        let gl = TestGl::new(4, 4);
        // SAFETY: the pointer is never read.
        unsafe { glDeleteVertexArrays(-1, core::ptr::null()) };
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }

    #[test]
    fn a_generated_but_unbound_vao_binds_with_no_element_buffer() {
        let gl = TestGl::new(8, 8);
        let v = gen_vao();
        // SAFETY: plain GL call.
        unsafe { glBindVertexArrayOES(v) };
        assert_eq!(element_binding(), 0, "the not-yet-bound marker never reaches the binding");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn gen_and_delete_take_misaligned_name_arrays() {
        let gl = TestGl::new(8, 8);
        /* names at an odd byte offset: a *const GLuint the ABI does not align */
        let mut buf = [0u8; 1 + 2 * 4];
        let p = buf[1..].as_mut_ptr() as *mut GLuint;
        // SAFETY: `p` has room for two names (unaligned).
        unsafe { glGenVertexArraysOES(2, p) };
        let a = u32::from_ne_bytes(buf[1..5].try_into().unwrap());
        let b = u32::from_ne_bytes(buf[5..9].try_into().unwrap());
        assert!(a != 0 && b != 0 && a != b);
        // SAFETY: as above.
        unsafe {
            glBindVertexArrayOES(a);
            glDeleteVertexArraysOES(2, p);
            assert_eq!(glIsVertexArrayOES(a), GL_FALSE_B);
        }
        assert_eq!(binding(), 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    #[test]
    fn deleting_the_element_buffer_unbinds_it_from_the_bound_vao() {
        let gl = TestGl::new(8, 8);
        let ibo = gen_buffer();
        let v = gen_vao();
        // SAFETY: plain GL calls.
        unsafe {
            glBindVertexArrayOES(v);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
            glDeleteBuffers(1, &ibo);
            assert_eq!(element_binding(), 0);
            glBindVertexArrayOES(0);
            glBindVertexArrayOES(v);
        }
        assert_eq!(element_binding(), 0, "the VAO does not resurrect the deleted buffer");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
}
