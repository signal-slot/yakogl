// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A glDrawElements or glDrawArrays that is the one before it over again, in
//! all but where its indices and arrays lie, how many vertices it has, what
//! it samples and what its uniforms hold: the usual draw of a scene of many
//! objects. The draw's state is compared with the last draw's, and one that
//! is the same goes to the back end as "the last draw again"
//! ([`super::super::hooks::repeat_draw`]) without being built. Building each
//! anew walks through more code than the Cortex-A53's instruction cache
//! holds, so nearly every line of it misses (issue #33058). Mesa has a dirty
//! bit for each state instead, which every setter sets; here no setter knows
//! about this, so none can forget it.
//!
//! What makes two draws the same:
//!
//! - the context's state, which [`State`] takes apart with a pattern that
//!   names every field of [`GlContext`]: a new field does not compile until
//!   it is said whether a draw reads it;
//! - the framebuffer, by [`context::target_stamp`], which also covers its
//!   completeness and the window's draw buffer and depth storage;
//! - the index type or that there are no indices, and the primitive, of
//!   which triangles, strips and fans count as one (no state asks which of
//!   them it is; FemtoVG fills a shape with triangles and draws its edge as
//!   a strip);
//! - the occlusion query that counts, and how the arrays are fetched;
//! - the program, whose link and deletion end the sameness
//!   ([`forget`], from `invalidate_program_in`).
//!
//! The pattern sees only what is in [`GlContext`]. State that a draw reads
//! from a table beside it has to be covered by hand, as these are: the
//! window's draw buffer and depth storage move the target stamp; the
//! occlusion query, transform feedback and pending and parked clears are
//! asked by [`draw`]; textures and sampler objects, which another context of
//! the share group may change too, are read again at every draw
//! ([`textures`]); uniform block bindings are read only by programs with
//! them, whose draws are not kept.
//!
//! What may be another value in the same draw, each condition under which
//! the long way (`draw_elements`, `build_common`, the back end's `record_in`
//! and `add_draw`) draws it otherwise or not at all, and who asks it here.
//! What is asked of a place is one function for both ways.
//!
//! | value | condition | asked by |
//! |---|---|---|
//! | array: pointer, format, stride | fetched in place: format, width, alignment | [`attrib_in_place`] |
//! | | read the same way as the last draw's | [`arrays`], of what that gives |
//! | | enabled, in a buffer, the divisor | [`arrays`] |
//! | array: offset, buffer, its store; first, count | the vertices lie in the store | [`InPlace::at`] |
//! | | the store is there, and not mapped | [`arrays`], `draw_reads_a_mapped_buffer` |
//! | | at most 4 GiB | the back end, of every array that moved |
//! | indices: offset, buffer, its store | read in place: type, alignment | [`index_in_place`] |
//! | | they lie in the store | [`indices_lie_in`] |
//! | | the store is there, and not mapped | as an array's |
//! | count | more than none | [`draw`] |
//! | primitive: triangles, strip or fan | both faces culled, the same for the three | [`alike`] |
//! | indices: values | the smallest and the largest are known | [`in_place_index_bounds`] |
//! | | the vertices between them, or `count`, have room | the back end, which answers no |
//! | textures: units, storage, levels, filters, sampler object | what each sampler reads, black if incomplete; a parked frame that drew it is submitted | [`bind_sampler`] |
//! | | a depth texture, whose depth may lie elsewhere | none is taken ([`holds_depth`]) |
//! | | read in place: no copy of rows or slices | the back end (`read_in_place`) |
//! | | the shader compiled for the filters (\*) | [`keep`]: no draw of such a program is kept |
//! | | its size, when the shader asks for it | the back end keeps no job of such a program |
//! | uniforms: values | none on this back end: no variant, no cull | |
//! | vertices: values | none: the CPU does not read them | |
//!
//! (\*) In an ES 2.0 build a program that looks a texture up at a level that
//! is no constant has another shader for some filters: where the filter
//! changes between magnified and minified depends on them (GL_LINEAR with
//! GL_NEAREST_MIPMAP_*, [`draw_lod_key`]). A repeat names the last
//! draw's shader, so it would draw with the one for the filters before.
//!
//! A draw that this does not take, for whatever reason, an error included,
//! is built as ever.
//!
//! The draw before is the back end's to know: one that recorded anything
//! else since, or whose frame ended, answers no.

use super::*;
use crate::gl::hooks::Other;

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
    "read by every draw of a program with samplers ([`textures`])" {
        bound_texture_2d,
        bound_texture_cube,
        bound_texture_2d_array,
        bound_texture_3d,
    }
    "read through a uniform block or a disabled array: no draw of a program with one is kept" {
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
/// attribute index it reads, its components, and its array's divisor.
#[derive(Clone, Copy)]
struct Input {
    app: u8,
    components: u8,
    divisor: GLuint,
}

/// The last draw.
struct Last {
    state: State,
    target_stamp: u64,
    /// The type of the indices, or [`NO_INDICES`].
    type_: GLenum,
    prim: GlesPrim,
    /// The back end recorded `DrawState::elements_draw`, or `arrays_draw`
    /// for [`NO_INDICES`], with all of this.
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

/// The index type of a glDrawArrays.
pub(super) const NO_INDICES: GLenum = 0;

/// Whether draws of `a` and of `b` differ in nothing else.
fn alike(a: GlesPrim, b: GlesPrim) -> bool {
    let triangles = |p| matches!(p, GLES_PRIM_TRIANGLES | GLES_PRIM_TRI_STRIP | GLES_PRIM_TRI_FAN);
    a == b || triangles(a) && triangles(b)
}

/// Draw `count` indices of `type_` at `at` in the element buffer, or for
/// [`NO_INDICES`] as many vertices from `at` on, if that is the last draw
/// again; `d` is the last draw of the call as it was handed to the back end.
/// False when it is to be built. The caller has checked its arguments, and
/// that is all.
#[inline(never)]
pub(super) fn draw(
    c: Option<&mut GlContext>,
    d: &mut GlesDraw,
    prim: GlesPrim,
    count: GLsizei,
    type_: GLenum,
    at: usize,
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
    if (stamp_was, l.type_) != (stamp, type_)
        || !alike(l.prim, prim)
        || !l.state.is_of(c)
        || count <= 0
        || DRAW_INSTANCES.load(Ordering::Relaxed) > 1
        || DRAW_INSTANCE_ID.load(Ordering::Relaxed) != 0
        || tf::capturing(c)
        || crate::gl::es3::occlusion_query(c) != d.occlusion_query
        || has_pending_clear(c)
        || buffer::draw_reads_a_mapped_buffer(c, type_ != NO_INDICES)
    {
        return false;
    }
    d.prim = prim;
    let vertices = if type_ == NO_INDICES { (at as u32, count as u32) } else { (0, 1) };
    let ready = arrays(c, d, &l.inputs[..usize::from(l.n)], vertices)
        .filter(|_| type_ == NO_INDICES || indices(c, d, count, type_, at).is_some())
        .and_then(|arrays| Some(Other { arrays, textures: textures(c, d)? }));
    d.index_count = count as u32;
    let drawn = ready.is_some_and(|other| repeat(d, other));
    if drawn {
        (l.kept, l.in_vain, l.prim) = (true, 0, prim);
        l.repeated = l.repeated.wrapping_add(1);
        let black = |binds: &[GlesTextureBind], n: u8| binds.iter().take(usize::from(n)).any(|t| t.incomplete != 0);
        if black(&d.textures, d.num_textures) || black(&d.vs_textures, d.num_vs_textures) {
            context::count_saturating(&INCOMPLETE_TEXTURE_DRAWS);
        }
    }
    drawn
}

/// `d`, the last draw, with the arrays where they are now, `n` vertices from
/// `first` on: whether an array is elsewhere than it was. None for a draw
/// that is refused or needs a copy, which is the long way's to find and to
/// do. An indexed draw's indices are not read: it has one vertex, the first
/// (`build_common`).
#[inline(always)]
fn arrays(c: &GlContext, d: &mut GlesDraw, inputs: &[Input], (first, n): (u32, u32)) -> Option<bool> {
    let kick = backend::kick_id();
    let mut moved = false;
    for (i, pa) in inputs.iter().zip(d.attribs.iter_mut()) {
        let a = c.attribs.get(usize::from(i.app))?;
        if !a.enabled || a.buffer == 0 || a.divisor != i.divisor {
            return None;
        }
        let f = attrib_in_place(a, i.components)?;
        if (f.components, f.format, f.normalized, f.stride) != (pa.components, pa.format, pa.normalized, pa.stride) {
            return None;
        }
        let b = buffer_table::live(c.group, a.buffer).filter(|b| !b.mem.impl_.is_null())?;
        let size = u64::try_from(b.size).ok()?;
        /* the one instance's element of an array with a divisor is the
         * first (`build_common`) */
        let (first, n) = if i.divisor != 0 { (0, 1) } else { (first, n) };
        let offset = f.at(a.offset, first, n, size)?;
        b.last_use = stamp_over(b.last_use, kick);
        moved |= (pa.offset, pa.buffer_gpu, pa.buffer_bytes) != (offset, b.mem.gpu, size);
        (pa.offset, pa.buffer_gpu, pa.buffer_bytes) = (offset, b.mem.gpu, size);
    }
    Some(moved)
}

/// `d` with this draw's indices, None as [`arrays`].
#[inline(always)]
fn indices(c: &GlContext, d: &mut GlesDraw, count: GLsizei, type_: GLenum, off: usize) -> Option<()> {
    let kick = backend::kick_id();
    let h = c.bound_element_buffer;
    let b = if h == 0 { None } else { buffer_table::live(c.group, h) }?;
    let (size, gpu) = index_in_place(type_, b.mem.gpu, off)?;
    if size != d.index_size || !indices_lie_in(b, off, (count as usize).checked_mul(usize::from(size))?) {
        return None;
    }
    [d.index_min, d.index_max] = in_place_index_bounds(c.group, h, b, off, size, count, osal::ops()?)?;
    b.last_use = stamp_over(b.last_use, kick);
    d.index_buf_gpu = gpu;
    Some(())
}

/// `d`, the last draw, with what its program's samplers read now: whether the
/// vertex and the fragment stage sample anything else than they did. None as
/// [`arrays`].
#[inline(always)]
fn textures(c: &GlContext, d: &mut GlesDraw) -> Option<[bool; 2]> {
    let p = c.program_ref(c.cur_program)?;
    if !p.has_samplers {
        return Some([false; 2]);
    }
    let vertex = stage_textures(c, d, &p.rvs, &p.vs_sampler_unit, true)?;
    Some([vertex, stage_textures(c, d, &p.rfs, &p.fs_sampler_unit, false)?])
}

/// [`textures`] of one stage, in the order of `build_common`.
fn stage_textures(
    c: &GlContext,
    d: &mut GlesDraw,
    sh: &ShcShader,
    units: &[u8; CAP_SAMPLERS],
    vertex: bool,
) -> Option<bool> {
    let binds =
        |d: &GlesDraw, k: usize| if vertex { d.vs_textures.get(k).copied() } else { d.textures.get(k).copied() };
    let n = if vertex { core::mem::take(&mut d.num_vs_textures) } else { core::mem::take(&mut d.num_textures) };
    let (mut changed, mut k) = (false, 0);
    for (binding, gl_type) in sh.sampler_bindings() {
        let unit = usize::from(*units.get(usize::from(binding))?);
        let was = binds(d, k);
        /* one with no texels has no binding, in the last draw as in this */
        let Some(b) = bind_sampler(c, d, sh, vertex, (binding, gl_type), unit, |_| 0) else { continue };
        if holds_depth(c, b.ti) {
            return None;
        }
        changed |= was != binds(d, k);
        k += 1;
    }
    Some(changed || k != usize::from(n))
}

/// Texture slot `ti` is a depth texture: what a draw samples of it is asked
/// of the frames that drew into it (`resolve_sampled_depth`), at every draw.
fn holds_depth(c: &GlContext, ti: usize) -> bool {
    let t = context::objects(c.group).textures.get(ti);
    t.is_none_or(|t| matches!(t.format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL))
}

/// `d`, a draw of `prim` and `type_` (as [`draw`]'s) that it did not take, is
/// recorded: the next one may repeat it, if it reads its indices, arrays and
/// textures where they lie and nothing that the next one would have to be
/// asked about. `lod_sense` is the program's ([`ProgGpu::lod_sense`]): with
/// any, which shader a draw has depends on what its samplers read
/// ([`draw_lod_key`]).
pub(super) fn keep(c: &GlContext, d: &GlesDraw, prim: GlesPrim, type_: GLenum, lod_sense: [u64; 2]) {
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
    let copied = !d.index_cpu.is_null() || !d.index_bounds_valid;
    if type_ != NO_INDICES && copied
        || depth_texture
        || !d.depth_texels.is_null()
        || (d.instance_count, d.instance_id) != (1, 0)
        || tf::capturing(c)
        || (d.num_vs_ubos, d.num_fs_ubos) != (0, 0)
        || lod_sense != [0; 2]
        || n > INPUTS
    {
        return;
    }
    let Some(p) = c.program_ref(c.cur_program) else { return };
    let reads_depth = |binds: &[GlesTextureBind], n: u8| binds.iter().take(usize::from(n)).any(|t| t.depth_id != 0);
    if reads_depth(&d.vs_textures, d.num_vs_textures) || reads_depth(&d.textures, d.num_textures) {
        return;
    }
    /* also those this draw had no use for */
    if crate::gl::program::program_blocks(c.group, c.cur_program).count != 0 {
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
        *i = Input { app, components: sa.components, divisor: a.divisor };
        k += 1;
    }
    if k == n {
        (l.state, l.type_, l.prim, l.n, l.kept) = (State::of(c), type_, prim, n as u8, true);
    }
}
