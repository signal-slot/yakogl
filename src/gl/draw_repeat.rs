// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A glDrawElements that is the one before it over again, in all but where
//! its indices and arrays lie and what its uniforms hold: the usual draw of
//! a scene of many objects. The draw's state is compared with the last
//! draw's, and one that is the same goes to the back end as "the last draw
//! again" ([`super::super::hooks::repeat_draw`]) without being built.
//! Building each anew walks through more code than the Cortex-A53's
//! instruction cache holds, so nearly every line of it misses (issue
//! #33058). Mesa has a dirty bit for each state instead, which every setter
//! sets; here no setter knows about this, so none can forget it.
//!
//! What makes two draws the same:
//!
//! - the context's state, which [`State`] takes apart with a pattern that
//!   names every field of [`GlContext`]: a new field does not compile until
//!   it is said whether a draw reads it;
//! - the framebuffer, by [`context::target_stamp`], which also covers its
//!   completeness;
//! - the primitive and the index type, the occlusion query that counts, and
//!   the formats of the arrays;
//! - the program, whose link and deletion end the sameness
//!   ([`forget`], from `invalidate_program_in`).
//!
//! What comes from a buffer object is read at every draw, with the checks
//! and the stamps of `build_common` and `draw_elements`: where the store is
//! (it may be another one since), its size, its mapping. A draw that this
//! does not take, for whatever reason, an error included, is built as ever.
//!
//! The draw before is the back end's to know: one that recorded anything
//! else since, or whose frame ended, answers no.

use super::*;

/// Fields compared as the bytes that a descriptor would hold: a float by its
/// bits, so that -0.0 is not 0.0 and a NaN is itself.
trait Same: Copy {
    fn same(self, o: Self) -> bool;
}

macro_rules! same_by_value {
    ($($t:ty),*) => { $(impl Same for $t {
        #[inline(always)]
        fn same(self, o: Self) -> bool {
            self == o
        }
    })* };
}
same_by_value!(bool, u8, i32, u32);

impl Same for f32 {
    #[inline(always)]
    fn same(self, o: Self) -> bool {
        self.to_bits() == o.to_bits()
    }
}

impl<T: Same, const N: usize> Same for [T; N] {
    #[inline(always)]
    fn same(self, o: Self) -> bool {
        self.iter().zip(o.iter()).fold(true, |s, (a, b)| s & a.same(*b))
    }
}

/// [`State`] of the fields a draw reads, and the reason why each other field
/// of [`GlContext`] is not in it.
macro_rules! draw_state {
    (state { $($f:ident: $t:ty,)* } $($why:literal { $($other:ident,)* })*) => {
        /// The context's state a draw is made of.
        struct State { $($f: $t,)* }

        /// Their names, for the test that changes each between two draws.
        #[doc(hidden)]
        pub const DRAW_STATE: &[&str] = &[$(stringify!($f)),*];

        impl State {
            /// Whether `c`'s state is this.
            #[inline(always)]
            fn is_of(&self, c: &GlContext) -> bool {
                let GlContext { $($f,)* $($($other: _,)*)* } = c;
                $(self.$f.same(*$f))&&*
            }

            /// `c`'s state.
            #[inline(always)]
            fn of(c: &GlContext) -> State {
                let GlContext { $($f,)* $($($other: _,)*)* } = c;
                State { $($f: *$f,)* }
            }
        }
    };
}

draw_state! {
    state {
        /* whose objects and which slot: two contexts draw through one
         * record */
        index: u8,
        group: u8,
        cur_program: GLuint,
        bound_framebuffer: GLuint,
        default_samples: u8,
        viewport: [GLint; 4],
        depth_range: [GLclampf; 2],
        depth_test: bool,
        depth_func: GLenum,
        depth_mask: bool,
        blend: bool,
        blend_src: GLenum,
        blend_dst: GLenum,
        blend_eq: GLenum,
        blend_src_a: GLenum,
        blend_dst_a: GLenum,
        blend_eq_a: GLenum,
        blend_color: [GLclampf; 4],
        cull_face: bool,
        cull_mode: GLenum,
        front_face: GLenum,
        scissor_test: bool,
        scissor: [GLint; 4],
        stencil_test: bool,
        stencil_func: GLenum,
        stencil_ref: GLint,
        stencil_mask: GLuint,
        stencil_sfail: GLenum,
        stencil_dpfail: GLenum,
        stencil_dppass: GLenum,
        stencil_writemask: GLuint,
        stencil_back_func: GLenum,
        stencil_back_ref: GLint,
        stencil_back_mask: GLuint,
        stencil_back_sfail: GLenum,
        stencil_back_dpfail: GLenum,
        stencil_back_dppass: GLenum,
        stencil_back_writemask: GLuint,
        color_writemask: [GLclampf; 4],
        line_width: GLfloat,
        polygon_offset_fill: bool,
        polygon_offset_factor: GLfloat,
        polygon_offset_units: GLfloat,
        sample_alpha_to_coverage: bool,
        sample_coverage: bool,
        sample_coverage_value: GLclampf,
        sample_coverage_invert: bool,
        primitive_restart: bool,
        rasterizer_discard: bool,
    }
    "read by every draw: the element buffer, and the arrays by their inputs ([`Input`])" {
        bound_element_buffer,
        attribs,
    }
    "the framebuffer and the window, whose changes move `target_stamp`" {
        framebuffers,
        target_w,
        target_h,
        default_format,
        default_pitch,
        default_surface,
        default_surface_valid,
        default_surface_owned,
        default_y_up,
    }
    "read through a sampler, a uniform block or a disabled array: no draw of a program with one is kept" {
        bound_texture_2d,
        bound_texture_cube,
        bound_texture_2d_array,
        bound_texture_3d,
        bound_uniform_buffer,
        current_attrib,
        current_attrib_type,
    }
    "no draw reads it: bindings of other calls, transfers, clears, what is not in effect" {
        bound_array_buffer,
        bound_pixel_pack_buffer,
        bound_pixel_unpack_buffer,
        bound_copy_read_buffer,
        bound_copy_write_buffer,
        bound_transform_feedback_buffer,
        bound_read_framebuffer,
        read_fb_split,
        default_read_none,
        bound_renderbuffer,
        bound_vertex_array,
        vaos,
        active_texture,
        clear_color,
        clear_depth,
        clear_stencil,
        unpack_alignment,
        pack_alignment,
        unpack_row_length,
        unpack_image_height,
        unpack_skip_rows,
        unpack_skip_pixels,
        unpack_skip_images,
        pack_row_length,
        pack_skip_rows,
        pack_skip_pixels,
        dither,
        generate_mipmap_hint,
        error,
    }
}

/// After this many draws in a row that were kept and not repeated, the scene
/// is taken to change its state at every draw, which then pays for the
/// keeping at one draw in this many: a run of equal draws is found that much
/// later, once.
const IN_VAIN: u8 = 8;

/// The arrays of a draw that is kept, at most.
const INPUTS: usize = 8;

/// An input of the kept draw, `GlesDraw::attribs`' of the same place: the
/// attribute index it reads and the format of its array, which is fetched
/// as it lies in its buffer.
#[derive(Clone, Copy)]
struct Input {
    app: u8,
    /// The bytes of an element the fetch reads.
    elem: u8,
    normalized: GLboolean,
    integer: bool,
    size: GLint,
    type_: GLenum,
    stride: GLsizei,
    divisor: GLuint,
}

/// The last draw.
struct Last {
    state: State,
    target_stamp: u64,
    type_: GLenum,
    prim: GlesPrim,
    /// The back end recorded `DrawState::elements_draw` with all of this.
    kept: bool,
    /// The draws since the last one that was repeated which were kept for
    /// nothing, up to [`IN_VAIN`]; and those let go since ([`keep`]).
    in_vain: u8,
    let_go: u8,
    n: u8,
    inputs: [Input; INPUTS],
    /// The tests' switch ([`draw_repeats`]).
    off: bool,
    repeated: u32,
}

/// Valid when all-zero: nothing is kept.
static LAST: Global<Last> = Global::zeroed();

/// The draw recorded last is no longer one to repeat: its program is linked
/// again or gone, or a draw is being built that may write what the program's
/// draws share (its uniform storage holds gl_DepthRange).
pub(super) fn forget() {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { LAST.get() }.kept = false;
}

/// For tests: whether draws are repeated from here on (they are at the
/// start), and how many were since the last call.
#[doc(hidden)]
pub fn draw_repeats(on: bool) -> u32 {
    // SAFETY: as in `forget`.
    let l = unsafe { LAST.get() };
    (l.off, l.in_vain, l.let_go) = (!on, 0, 0);
    core::mem::take(&mut l.repeated)
}

/// Draw `count` indices of `type_` at `indices` if that is the last draw
/// again; `d` is the last draw as it was handed to the back end. False when
/// it is to be built. The caller has checked its arguments, and that is all.
#[inline(always)]
pub(super) fn draw(
    c: Option<&mut GlContext>,
    d: &mut GlesDraw,
    prim: GlesPrim,
    count: GLsizei,
    type_: GLenum,
    indices: *const c_void,
) -> bool {
    // SAFETY: as in `forget`.
    let l = unsafe { LAST.get() };
    /* the target as the draw finds it: one that moves it is not repeated */
    let stamp = context::target_stamp();
    let stamp_was = core::mem::replace(&mut l.target_stamp, stamp);
    if !core::mem::replace(&mut l.kept, false) {
        return false;
    }
    l.in_vain += 1;
    let (Some(c), Some(repeat)) = (c, crate::gl::hooks::repeat_draw()) else { return false };
    if (stamp_was, l.type_, l.prim) != (stamp, type_, prim)
        || !l.state.is_of(c)
        || count <= 0
        || DRAW_INSTANCES.load(Ordering::Relaxed) > 1
        || DRAW_INSTANCE_ID.load(Ordering::Relaxed) != 0
        || tf::capturing(c)
        || crate::gl::es3::occlusion_query(c) != d.occlusion_query
        || has_pending_clear(c)
        || buffer::draw_reads_a_mapped_buffer(c, true)
    {
        return false;
    }
    let drawn = again(c, d, &l.inputs[..usize::from(l.n)], count, indices).is_some_and(|moved| repeat(d, moved));
    if drawn {
        (l.kept, l.in_vain) = (true, 0);
        l.repeated = l.repeated.wrapping_add(1);
    }
    drawn
}

/// `d`, the last draw, with this one's indices and the arrays where they are
/// now: whether an array is elsewhere than it was. None for a draw that is
/// refused or needs a copy, which is the long way's to find and to do.
#[inline(always)]
fn again(c: &GlContext, d: &mut GlesDraw, inputs: &[Input], count: GLsizei, indices: *const c_void) -> Option<bool> {
    let kick = backend::kick_id();
    let mut moved = false;
    for (i, pa) in inputs.iter().zip(d.attribs.iter_mut()) {
        let a = c.attribs.get(usize::from(i.app))?;
        let format = (a.enabled, a.size, a.type_, a.normalized, a.stride, a.divisor, a.integer)
            == (true, i.size, i.type_, i.normalized, i.stride, i.divisor, i.integer);
        if !format || a.buffer == 0 {
            return None;
        }
        let b = buffer_table::live(c.group, a.buffer)?;
        /* one element: an indexed draw's indices are not read
         * (`build_common`) */
        let (offset, size) = (u32::try_from(a.offset).ok()?, u64::try_from(b.size).ok()?);
        if b.mem.impl_.is_null() || u64::from(offset) + u64::from(i.elem) > size {
            return None;
        }
        b.last_use = stamp_over(b.last_use, kick);
        moved |= (pa.offset, pa.buffer_gpu, pa.buffer_bytes) != (offset, b.mem.gpu, size);
        (pa.offset, pa.buffer_gpu, pa.buffer_bytes) = (offset, b.mem.gpu, size);
    }
    let h = c.bound_element_buffer;
    let b = if h == 0 { None } else { buffer_table::live(c.group, h) }?;
    let isz = u64::from(d.index_size);
    let off = indices as usize;
    let end = (off as u64).checked_add(count as u64 * isz)?;
    let gpu = b.mem.gpu.wrapping_add(off as u64);
    if b.mem.impl_.is_null()
        || end > u64::try_from(b.size).ok()?
        || !gpu.is_multiple_of(INDEX_ADDR_ALIGN.max(if isz == 4 { 4 } else { 1 }))
    {
        return None;
    }
    [d.index_min, d.index_max] = in_place_index_bounds(c.group, h, b, off, d.index_size, count, osal::ops()?)?;
    b.last_use = stamp_over(b.last_use, kick);
    (d.index_count, d.index_buf_gpu) = (count as u32, gpu);
    Some(moved)
}

/// `d`, a draw of `prim` and `type_` that [`draw`] did not take, is recorded:
/// the next one may repeat it, if it reads its indices and arrays where they
/// lie and nothing that the next one would have to be asked about.
pub(super) fn keep(c: &GlContext, d: &GlesDraw, prim: GlesPrim, type_: GLenum) {
    // SAFETY: as in `forget`.
    let l = unsafe { LAST.get() };
    if l.in_vain >= IN_VAIN {
        l.let_go += 1;
        if l.let_go < IN_VAIN {
            return;
        }
        (l.in_vain, l.let_go) = (IN_VAIN - 1, 0);
    }
    if l.off || crate::gl::hooks::repeat_draw().is_none() {
        return;
    }
    let n = usize::from(d.num_attribs);
    /* a depth texture's texels reach the plane with a draw
     * (`prepare_ds_images`): asked of every draw */
    let depth_texture = d.depth_id & context::ds_object_id(0, true) != 0;
    if !d.index_cpu.is_null()
        || !d.index_bounds_valid
        || depth_texture
        || !d.depth_texels.is_null()
        || (d.instance_count, d.instance_id) != (1, 0)
        || tf::capturing(c)
        || (d.num_textures, d.num_vs_textures, d.num_vs_ubos, d.num_fs_ubos) != (0, 0, 0, 0)
        || n > INPUTS
    {
        return;
    }
    let Some(p) = c.program_ref(c.cur_program) else { return };
    /* also those this draw had no use for */
    if p.has_samplers || crate::gl::program::program_blocks(c.group, c.cur_program).count != 0 {
        return;
    }
    let mut k = 0;
    for sa in p.vertex_inputs() {
        /* the inputs `build_common` passes over have no place in `d` */
        let Some(&app) = p.attrib_app_index.get(usize::from(sa.location)) else { continue };
        let Some(a) = c.attribs.get(usize::from(app)) else { continue };
        let (Some(i), Some(pa)) = (l.inputs[..n].get_mut(k), d.attribs.get(k)) else { return };
        if pa.vi_reg != sa.vi_reg || !pa.cpu.is_null() || pa.buffer_gpu == 0 || !a.enabled {
            return;
        }
        *i = Input {
            app,
            elem: pa.components * attrib_type_size(a.type_) as u8,
            normalized: a.normalized,
            integer: a.integer,
            size: a.size,
            type_: a.type_,
            stride: a.stride,
            divisor: a.divisor,
        };
        k += 1;
    }
    if k == n {
        (l.state, l.type_, l.prim, l.n, l.kept) = (State::of(c), type_, prim, n as u8, true);
    }
}
