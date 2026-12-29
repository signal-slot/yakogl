// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Mesa's pass order on the shader NIR, from the NIR the translation makes
//! (the `ssa` point of docs/notes/mali-shader-nir.md section 7.2) to the
//! NIR at selection: step S7 (the vertex shader, [`vertex`]) and S7b (the
//! fragment shader, [`fragment`]), the note's section 5. The order below
//! is the vertex shader's; [`fragment`] lists the fragment shader's.
//!
//! The order is Mesa 26.2.1's for an ES 2 program on panfrost (v10), read
//! from the source and checked against the drm-shim build's
//! `NIR_DEBUG=print_vs` stream, which names every pass in the order it
//! runs:
//!
//! 1. the rest of the link's first `gl_nir_opts` (gl_nir_link_varyings.c:
//!    4175, the loop gl_nir_linker.c:46-130), from its first
//!    `nir_opt_find_array_copies` (the `ssa` point is the NIR before it);
//! 2. the link's IO: the varyings' final places (gl_nir_link_varyings.c:
//!    4180-4303: precisions, the unpaired varyings, unused inputs at
//!    :4225, `assign_final_varying_locations` with
//!    `gl_nir_lower_packed_varyings`),
//!    `nir_lower_io_passes` (nir_lower_io.c:1418-1517) and
//!    `nir_opt_varyings_bulk` (nir_opt_varyings.c:6168-6290);
//! 3. the state tracker: `st_link_glsl_to_nir` (st_glsl_to_nir.cpp:
//!    438-580), `st_finalize_nir` (:723-760) and the variant's
//!    `nir_unlower_io_to_vars` with `gl_nir_opts` (st_program.c:862-874);
//! 4. the driver at create time: `pan_preprocess_nir` (pan_compiler.c:
//!    111-130, `bifrost_preprocess_nir` bifrost_nir.c:400-432) and the IO
//!    lowering of `panfrost_create_shader_state` (pan_shader.c:566-591);
//! 5. the driver at compile time: `panfrost_shader_compile`
//!    (pan_shader.c:96-216): `panfrost_nir_lower_res_indices`,
//!    `bifrost_postprocess_nir` (bifrost_nir.c:864-1093), the sysvals,
//!    then `bifrost_compile_shader_nir` (:1268-1309) with `bi_optimize_late`
//!    (:279-397) and, per IDVS variant, `bi_compile_variant_nir`
//!    (bifrost_compile.c:4374-4400).
//!
//! A blend shader ([`blend`]) takes the driver's part only, as
//! `GENX(pan_blend_get_shader_locked)` runs it (pan_blend_cso.c:93-117):
//! `pan_preprocess_nir`, `pan_postprocess_nir` with `is_blend`, and
//! `pan_shader_compile` up to the selection.
//!
//! Each pass is called where Mesa calls it, with Mesa's options and its
//! `NIR_PASS` progress loops. A pass of the order that is not ported is a
//! guard: it checks on the shader that Mesa's pass finds nothing to do, or
//! refuses with the pass's name ([`PassError::Refused`]). No pass is
//! skipped without one of the two.
//!
//! Every pass that reports progress renumbers the defs
//! ([`Shader::index_ssa_defs`]): the reference build prints the shader
//! after each such pass (`NIR_PASS`, nir.h:5264-5296) and `nir_print_shader`
//! renumbers first (nir_print.c:3173-3178), and some passes order by the
//! def numbers (`nir_opt_vectorize_io`'s sort). A trace callback
//! ([`Trace`]) sees the shader at each of those points, with the names of
//! the passes it stands for, so a test can follow Mesa's stream pass by
//! pass.

use super::io_link::{self, VaryingLink};
use super::lower_samplers::Bindings;
use super::{PassError, Shader};

mod blend_shader;
#[cfg(test)]
mod dead_cf_tests;
mod fs;
#[cfg(test)]
mod fs_tests;
mod fuse_io_cvt;
#[cfg(test)]
mod fuse_io_cvt_tests;
mod guards;
mod guards_alu;
mod guards_io;
#[cfg(test)]
mod guards_tests;
mod guards_vars;
mod inline_sysval;
mod link;
#[cfg(test)]
mod link_tests;
mod loops;
mod lower_bool_to_bitsize;
#[cfg(test)]
mod lower_bool_to_bitsize_tests;
mod lower_noperspective;
mod lower_res_indices;
#[cfg(test)]
mod lower_res_indices_tests;
#[cfg(test)]
mod pass_end_tests;
mod postprocess;
mod resize_varying_io;
#[cfg(test)]
mod settled_tests;
mod varying_layout;
mod vs;
#[cfg(test)]
mod vs_tests;

pub use blend_shader::{blend, blend_on};
pub use fs::{fragment, fragment_and_layout, FragmentOptions, LinkedFragment};
#[cfg(any(feature = "host-test", mali_snir))]
pub use fs::{fragment_of, link_pair, LinkedPair};
#[cfg(test)]
pub use link::link_opts;
pub use link::{fragment_at_link, link_opts_ahead, vertex_at_link};
pub use vs::{vertex, vertex_and_samplers};
#[cfg(any(feature = "host-test", mali_snir))]
pub use vs::{vertex_common, vertex_of};

type R<T> = Result<T, PassError>;

/// The variant of a vertex shader: with IDVS, its position and varying
/// programs (`BI_IDVS_POSITION`, `BI_IDVS_VARYING`, bifrost_compile.c),
/// each compiled from its own copy of the shader; without
/// (`bi_should_idvs`, bifrost_nir.c:1170-1187: gl_PointSize written below
/// arch 9), its one program (`BI_IDVS_NONE`). A shader refuses the
/// variants of the other kind with [`NO_IDVS`] or [`IDVS`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    Position,
    Varying,
    None,
}

/// The refusal (pass `bi_should_idvs`) of an IDVS variant of a vertex
/// shader without IDVS: its one program is [`Variant::None`].
pub const NO_IDVS: &str = "an IDVS variant of a vertex shader without IDVS (gl_PointSize below arch 9: Variant::None)";

/// The refusal (pass `bi_should_idvs`) of [`Variant::None`] of a vertex
/// shader with IDVS.
pub const IDVS: &str = "the program without IDVS of a vertex shader with IDVS";

/// What the caller knows of the program and the GPU.
#[derive(Clone, Copy, Debug)]
pub struct Options<'o> {
    /// `pan_arch(gpu_id)`: 10 for the Mali-G610, 7 for the Mali-G31
    /// (Bifrost: the forks of docs/notes/mali-shader-nir.md, 5.6).
    pub arch: u32,
    /// What the link does to the vertex shader's varyings.
    pub link: VaryingLink<'o>,
}

/// Called after every pass that changed the shader, with the names of the
/// Mesa passes it stands for (more than one when this port makes their
/// joint result in one step; the last is the one Mesa's stream prints the
/// shader after).
pub type Trace<'t> = Option<&'t mut dyn FnMut(&[&'static str], &mut Shader)>;

struct Run<'t, 'u> {
    trace: &'t mut Trace<'u>,
    /// `pan_arch(gpu_id)`: what the passes that fork on it take (10 for
    /// the Mali-G610, 7 for the Mali-G31).
    arch: u32,
    /// `nir_shader::num_inputs`, `num_outputs`.
    counts: io_link::IoCounts,
    /// The sampler uniforms' indices the link gave
    /// ([`lower_samplers::opaque_indices`]).
    samplers: Bindings,
    /// A pass above this run's passes holds instructions, defs or sources
    /// of the shader by their ids (`nir_opt_varyings` around its clean-up
    /// loop, link.rs `link_stages`): no pass's end may number them again
    /// ([`Shader::sweep`]).
    ids_held: bool,
    /// The shader may hold entries no [`Shader::sweep`] has seen: at the
    /// start, and after a pass whose end did not sweep (`ids_held`).
    unswept: bool,
}

impl<'t, 'u> Run<'t, 'u> {
    fn new(trace: &'t mut Trace<'u>, arch: u32) -> Self {
        Run {
            trace,
            arch,
            counts: io_link::IoCounts::default(),
            samplers: Bindings::NONE,
            ids_held: false,
            unswept: true,
        }
    }

    /// `NIR_PASS` of one ported pass.
    fn pass(&mut self, sh: &mut Shader, name: &'static str, f: impl FnOnce(&mut Shader) -> R<bool>) -> R<bool> {
        self.passes(sh, &[name], f)
    }

    /// Several Mesa passes made in one step (each a `NIR_PASS`).
    fn passes(&mut self, sh: &mut Shader, names: &[&'static str], f: impl FnOnce(&mut Shader) -> R<bool>) -> R<bool> {
        let progress = self.kept(sh, f)?;
        if progress {
            sh.index_ssa_defs();
            sh.validate(names.last().copied().unwrap_or_default());
            if let Some(t) = self.trace.as_mut() {
                t(names, sh);
            }
        }
        Ok(progress)
    }

    /// A pass Mesa calls without `NIR_PASS`: no print, so no renumbering;
    /// its change shows in the next print.
    fn silent(&mut self, sh: &mut Shader, f: impl FnOnce(&mut Shader) -> R<bool>) -> R<bool> {
        let progress = self.kept(sh, f)?;
        if progress {
            sh.validate("a pass that prints nothing");
        }
        Ok(progress)
    }

    /// A pass of the order that is not ported: `check` proves it does
    /// nothing on `sh` or refuses with its name.
    fn guard(&mut self, sh: &mut Shader, name: &'static str, check: fn(&Shader, &'static str) -> R<()>) -> R<bool> {
        let top = sh.arena.used();
        check(sh, name)?;
        // SAFETY: the check cannot change the shader and returns nothing:
        // what it allocated is not read again.
        unsafe { sh.arena.reset_to(top) };
        Ok(false)
    }

    /// Pass `f` on `sh`, and then only the shader kept of what the pass
    /// allocated: its working tables, and the buffers a table of the shader
    /// left when it grew, are given back, and the tables that moved are
    /// packed at their length and a quarter ([`Shader::compact`]; the note's
    /// "The scratch arena"). A pass that changed nothing left nothing to
    /// sweep or to pack but its own tables.
    ///
    /// A pass's result is its progress alone: the closures of this module
    /// capture values or data allocated before the pass, never keep any the
    /// pass allocates, and a pass changes no other shader than `sh`.
    fn kept(&mut self, sh: &mut Shader, f: impl FnOnce(&mut Shader) -> R<bool>) -> R<bool> {
        let mark = sh.compact_mark();
        let instrs = sh.num_instrs();
        let progress = f(sh)?;
        let changed = progress || sh.num_instrs() != instrs;
        self.unswept |= changed;
        /* the entries the pass left dead go first, so the tables are packed
         * at what is alive (nothing outside the pass holds an id) */
        if self.unswept && !self.ids_held {
            self.unswept = false;
            sh.sweep();
        }
        // SAFETY: above `mark` only `sh` is alive (the paragraph above); the
        // trace sees the shader after this.
        unsafe {
            if changed {
                sh.compact(mark)
            } else {
                sh.compact_unchanged(mark)
            }
        }?;
        Ok(progress)
    }
}

/// The passes of one loop that have nothing left to do: each ran, reported
/// no progress, and no pass of the loop has made any since. A pass reads the
/// shader and its options alone, so it would find nothing again and is left
/// out (Mesa's `NIR_LOOP_PASS`, nir.h:5298-5341).
///
/// A pass that made progress is not settled by that run and runs again:
/// `NIR_LOOP_PASS_NOT_IDEMPOTENT`'s rule, here for every pass, since only a
/// run without progress proves there is nothing left. A build with debug
/// assertions makes the run left out all the same, and it must report no
/// progress.
///
/// It is good for one loop: a pass made past it is not seen.
#[derive(Default)]
struct Settled {
    /// The names of the passes and which options of the loop's they had.
    passes: [(&'static str, u8); Settled::MOST],
    count: usize,
}

impl Settled {
    /// The most passes one loop has (`bi_optimize_loop`); one more is never
    /// left out.
    const MOST: usize = 32;

    /// [`Run::pass`] in the loop.
    fn pass(
        &mut self,
        run: &mut Run,
        sh: &mut Shader,
        name: &'static str,
        f: impl FnOnce(&mut Shader) -> R<bool>,
    ) -> R<bool> {
        self.pass_with(run, sh, name, 0, f)
    }

    /// [`Settled::pass`] of a pass the loop runs with more than one set of
    /// options: `options` tells them apart. (Mesa takes them as one pass.)
    fn pass_with(
        &mut self,
        run: &mut Run,
        sh: &mut Shader,
        name: &'static str,
        options: u8,
        f: impl FnOnce(&mut Shader) -> R<bool>,
    ) -> R<bool> {
        let key = (name, options);
        if self.passes[..self.count].contains(&key) {
            if cfg!(debug_assertions) {
                assert!(!run.pass(sh, name, f)?, "{name} made progress on a shader it had found nothing in");
            }
            return Ok(false);
        }
        let progress = run.pass(sh, name, f)?;
        if progress {
            self.count = 0;
        } else if let Some(free) = self.passes.get_mut(self.count) {
            *free = key;
            self.count += 1;
        }
        Ok(progress)
    }
}

fn refuse<T>(pass: &'static str, shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass, shape })
}
