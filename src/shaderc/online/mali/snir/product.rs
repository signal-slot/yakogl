// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shader NIR path in the product (docs/notes/mali-shader-nir.md
//! sections 7.3, 7.4; step S13): a whole program through the translation,
//! Mesa's passes and the selection, into the two stage records the old
//! path makes (`StageCode`), or a refusal by name.
//!
//! The unit is the program, not the stage. A stage gives no words without
//! the other: the link's `nir_link_varying_precision` and
//! `nir_opt_varyings` read both shaders (pipeline/vs.rs `vertex`,
//! fs.rs `fragment`), the varyings' places come from both modules
//! (`link_varyings::Placement`), and the fragment shader loads from the
//! vertex shader's varying layout. So the product asks for a program at
//! glLinkProgram, where both sources and the attribute map are known
//! (online/backend.rs `vs_for_fragment` and `link_by_sources`); the
//! compile of one stage only says whether the stage may be the path's
//! ([`owns_alone`]).
//!
//! The steps are the ones the measures run (`pipeline_tests.rs`
//! `translated_at_ssa`, `deqp_measure_tests.rs` `new_path`,
//! `select_tests.rs` `variant_of` and `fs_program_of`): both
//! stages through the front end with the origin table, the classifier, the
//! translation to the `ssa` point, then the pipeline and the selection of
//! one program. The program is translated and linked once
//! ([`super::linked`]); each of its three programs (the vertex shader's
//! position and varying variants, the fragment shader) is a run on a copy
//! of its linked shader, which only the words and the records leave.
//!
//! A look-up reads descriptor `texture_index` of its stage's texture and
//! sampler tables, Mesa's index of the sampler uniform in the stage
//! (`gl_nir_link_uniforms`, [`super::lower_samplers::opaque_indices`]). The record
//! maps each index to the sampler binding the GL core binds a unit to, in
//! the form the old path publishes ([`Samplers`]).
//!
//! What the record needs and this path does not give yet is refused here by
//! name, never guessed: a look-up whose level a sampler-state variant
//! remaps, a descriptor index no look-up reads below one that is read
//! (arch 10's; the arch-7 compile binds there what Mesa binds), a flat
//! varying, a varying layout of a size that is not whole words. A
//! program that loads uniforms from memory keeps its block's layout in the
//! record ([`loaded_block`]). A vertex shader's cube look-up in a build
//! that reports ES 2.0 is the six-layer read the old path makes
//! (docs/notes/mali-cube-noseam.md), its index in `cube_layers`.

use super::super::nir_fs::MAX_LOOK_UPS;
use super::super::{
    cut_table, fau, finish_passes_nir, keep_table, no_psiz_copy, prog, select as old_select, MaliError, MaliShader,
    Marks, Secondary, Section, StageCode, VaryingSlot,
};
use super::io_link::VARYING_SLOT_VAR0;
use super::io_vs::{self, VaryingSection};
use super::link_varyings::{Place, Placement};
use super::linked::{self, Linked};
use super::lower_samplers::{self, Bindings};
use super::opt_varyings;
use super::pipeline::{self, Variant};
use super::select::{self, FsRecord, VsRecord};
use super::{mode, PassError, Shader, VarId};
use crate::shaderc::online::arena::{AVec, Arena};
use crate::shaderc::online::lower::Lowered;
use crate::shaderc::online::{codegen, ir, reflect};
use crate::shaderc::{ShcAttribMap, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX, SHC_UNIFORM_NO_BLOCK};

type R<T> = Result<T, PassError>;

/// The pass name of this file's own refusals.
const PASS: &str = "the product's shader NIR program";

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

fn oom<E>(_: E) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

pub use crate::shaderc::online::mali_codegen::Sources;

/// A program the path compiled: both stages' code and facts, in the
/// caller's scratch, as `compile_stage` gives them to `record`.
pub struct Program<'s> {
    pub vs: StageCode<'s>,
    pub fs: StageCode<'s>,
    /// The most the three runs held of the scratch at once, in bytes.
    pub scratch_peak: usize,
    /// The fragment shader's uniforms the link moved into the vertex
    /// shader, which the vertex record names ([`with_moved_rows`]).
    pub vs_moved: select::Moved,
}

/// Whether the shader NIR path may take stage `glsl` in some program:
/// the front end lowers it and the classifier (`scope::owns`) keeps it.
/// The stage's compile asks it when the old path refuses the stage, to
/// leave the verdict to the link (backend.rs `compile_and_publish_keyed`
/// through `mali::compile_linked_blocks`). False on any refusal.
#[inline(never)]
pub fn owns_alone(stage: u32, glsl: &[u8], scratch: &Arena<'_>) -> bool {
    let Ok(l) = codegen::lower_source_nir(stage, glsl, &[], scratch) else { return false };
    let fp16 = Fp16::of(&l.reflection);
    es3_look_ups(&l.module).is_none() && super::scope::owns(&l.module, &|n: &str| fp16.has(n), scratch).is_ok()
}

/// The first look-up of `m` in a form only GLSL ES 3.00 has, by its name.
/// Arch 9 and up lower those on the old path, whose words the board has
/// run, and pan_lower_tex.rs has no gradient, offset or size query for
/// them: a stage with one stays the old path's. Arch 7 has this path alone.
pub(super) fn es3_look_ups(m: &ir::Module<'_>) -> Option<&'static str> {
    m.instrs.iter().find_map(super::scope::look_up_shape)
}

/// The program `src` through the path, both stages, or the first refusal.
pub fn compile_program<'s>(src: Sources<'_>, scratch: &Arena<'s>) -> R<Program<'s>> {
    /* the rest of the scratch is the runs': the caller's record (the old
     * front end, the reflection, the attribute rows: `mali::record`) is
     * made after them, in what `buf` gives back below, so nothing is kept
     * back from them. A program whose runs need more than the 4 MiB
     * product scratch (uniform_api.random.13's pair: 3.7 MB at its deepest
     * run) was refused here as OutOfScratch while 1 MiB stood unused for
     * the record, and its stage that waited for the program took the old
     * path's refusal at the link (backend.rs `awaiting_refusal`;
     * tests/mali_snir_routegap.rs). The code is as long as the programs
     * are: each run packs into the arena (mod.rs `pack_into`), and
     * its words move down to the front of `buf` ([`Codes::keep`]) */
    let room = scratch.rest().map_err(oom)?;
    if room.is_empty() {
        return Err(PassError::Mali(MaliError::OutOfScratch));
    }
    let mut codes = Codes::new(room);
    let mut peak = 0;
    let runs = compile_in(codes.room(), src, &mut peak)?;
    let peak = peak + codes.held();
    for r in [&runs.pos, &runs.var, &runs.frag] {
        codes.keep(r.at, r.words + r.no_psiz)?;
    }
    let Runs { pos, var, frag, generic, vs_layout, fs_layout } = runs;
    let vs_words = pos.words + pos.no_psiz + var.words;
    let code = codes.finish(scratch)?;
    let (vs_code, fs_code) = code.split_at(vs_words);
    debug_assert_eq!(fs_code.len(), frag.words);
    let vs = vertex_code(vs_code, &pos, &var, &generic, vs_layout)?;
    let fs = fragment_code(fs_code, &frag, &generic, fs_layout)?;
    Ok(Program { vs, fs, scratch_peak: peak, vs_moved: pos.moved.union(&var.moved) })
}

/// The three runs of a program ([`compile_in`]).
struct Runs {
    pos: Run,
    var: Run,
    frag: Run,
    /// The generic slots of the vertex varying layout.
    generic: Generic,
    vs_layout: fau::Layout,
    fs_layout: fau::Layout,
}

/// Program `src` linked once in an arena over `buf` ([`super::linked`]),
/// and its three programs made of it: the position and the varying variant
/// and the fragment shader. The words of each stay where [`Run::at`] says,
/// at the end of `buf`, a later run's below an earlier one's; `peak` is the most the arena held.
fn compile_in(buf: &mut [u8], src: Sources<'_>, peak: &mut usize) -> R<Runs> {
    let a = Arena::new(buf);
    let r = compile_linked(&a, src);
    *peak = a.peak();
    r
}

fn compile_linked<'a>(a: &'a Arena<'a>, src: Sources<'_>) -> R<Runs> {
    let mut generic = Generic::NONE;
    let mut remapped = false;
    let mut p = linked::link(a, src, ARCH, 0, None, &mut |f| {
        generic = generic_slots(&f.pair.layout[..], |location| {
            slot_varying(location, &f.pair.origins, f.placement, f.places, f.vm, f.fm)
        })?;
        remapped = look_ups_with_variants(f.mag_sensitivity);
        Ok(())
    })?;
    let mut vs_layout = fau::Layout::EMPTY;
    let mut fs_layout = fau::Layout::EMPTY;
    let mut marks = Marks::default();
    let fsh = p.take_fragment()?;
    let frag = run(&p, fsh, Which::Fragment, &mut fs_layout, &mut marks)?;
    // SAFETY: of the fragment shader's run its parked words alone are read.
    unsafe { p.fragment_done() }?;
    // SAFETY: as above.
    unsafe { p.lower_vertex() }?;
    let vsh = p.vertex()?;
    let pos = run(&p, vsh, Which::Vertex(Variant::Position), &mut vs_layout, &mut marks)?;
    let vsh = p.take_vertex()?;
    let var = run(&p, vsh, Which::Vertex(Variant::Varying), &mut vs_layout, &mut marks)?;
    /* the route's own refusal after the runs, so a program the path does
     * not lower is refused at its own step first */
    if remapped {
        return refuse("a look-up whose level a sampler-state variant remaps (the ES 2.0 magnification switch)");
    }
    Ok(Runs { pos, var, frag, generic, vs_layout, fs_layout })
}

/// The scratch [`compile_program`] works in: the room the compile's arena
/// takes whole, and after it the runs' words, moved one after another to
/// its front (aligned for `u64`).
struct Codes<'s> {
    buf: &'s mut [u8],
    /// Where the words start in `buf`: the first byte aligned for `u64`.
    start: usize,
    /// The words kept.
    words: usize,
}

impl<'s> Codes<'s> {
    fn new(buf: &'s mut [u8]) -> Codes<'s> {
        let start = buf.as_ptr().align_offset(core::mem::align_of::<u64>()).min(buf.len());
        Codes { buf, start, words: 0 }
    }

    /// The bytes of `buf` the kept words take, the alignment's included.
    fn held(&self) -> usize {
        self.start + self.words * 8
    }

    /// The room above the kept words, for the compile's arena.
    fn room(&mut self) -> &mut [u8] {
        let held = self.held();
        &mut self.buf[held..]
    }

    /// Keep the `n` words at address `at`, which a run left in the
    /// arena over [`Codes::room`] (that arena is gone): they move down
    /// to follow the words kept before. No words, nothing to move.
    fn keep(&mut self, at: usize, n: usize) -> R<()> {
        if n == 0 {
            return Ok(());
        }
        let held = self.held();
        let from = at.wrapping_sub(self.buf.as_ptr() as usize);
        let bytes = n * 8;
        /* the words lie in the room, above where they go: at its end, and
         * what the runs held besides them is more than they are long */
        if from < held || from.checked_add(bytes).is_none_or(|e| e > self.buf.len()) {
            return Err(PassError::Mali(MaliError::Defect(super::super::Defect::CodeBuffer)));
        }
        self.buf.copy_within(from..from + bytes, held);
        self.words += n;
        Ok(())
    }

    /// The kept words; the room above them goes back to `scratch`, whose
    /// latest allocation `buf` is, for the caller's record.
    fn finish(self, scratch: &Arena<'s>) -> R<&'s [u64]> {
        let held = self.held();
        let (head, room) = self.buf.split_at_mut(held);
        // SAFETY: nothing refers to `room` any more: each run's arena over
        // it is gone, and only words (moved below it) and Copy records
        // left them. It ends where `buf`, the scratch's latest allocation,
        // does, so the bump pointer moves back to its start.
        unsafe { scratch.give_back(room) };
        // SAFETY: `head[start..]` starts aligned for `u64` and holds
        // `words` whole words (8 bytes each), and every bit pattern is a
        // `u64`.
        let (pre, words, post) = unsafe { head[self.start..].align_to::<u64>() };
        if !pre.is_empty() || !post.is_empty() || words.len() != self.words {
            return Err(PassError::Mali(MaliError::Defect(super::super::Defect::CodeBuffer)));
        }
        Ok(words)
    }
}

/// Which program a run makes.
#[derive(Clone, Copy)]
enum Which {
    Vertex(Variant),
    Fragment,
}

/// What a run gives back besides the words it wrote.
struct Run {
    /// The address of the words in the run's arena.
    at: usize,
    /// The words written (padding included).
    words: usize,
    /// The words of the copy without the point size store (position
    /// variant only; 0 when it has none).
    no_psiz: usize,
    preload: u64,
    work_reg_count: u8,
    /// `nir->scratch_size` after the pipeline (Mesa's `info->tls_size`,
    /// bifrost_nir.c:1289).
    tls_size: u32,
    /// A vertex variant's record ([`VsRecord::NONE`] for the fragment
    /// shader's run).
    vs: VsRecord,
    /// The fragment shader's record ([`FsRecord::NONE`] for a vertex
    /// variant's run).
    fs: FsRecord,
    /// The stage's sampler bindings by descriptor index.
    samplers: Samplers,
    /// A vertex variant's uniforms the link moved from the fragment shader.
    moved: select::Moved,
    /// The uniform block the run's program loads from memory (an
    /// `LD_PKA`), in the run's layout; None when every uniform read is a
    /// pushed FAU word.
    ubo: Option<old_select::UboLayout>,
}

/// The sampler bindings of a stage by descriptor index, the form the old
/// path publishes and the draw reads (`MaliShader::samplers`,
/// `cube_samplers`; src/mali/backend.rs `stage_textures`): index i of the
/// stage's texture and sampler tables holds the texture of sampler binding
/// `binding[i]`, which the GL core binds to the unit of that sampler
/// uniform (the front end's reflection numbers the samplers in declaration
/// order, an array's element k at its binding + k: reflect.rs
/// `sampler_row`).
///
/// Mesa's index i is the `texture_index` gl_nir_lower_samplers gave the
/// look-up: the sampler uniform's `opaque[stage].index` plus the element
/// (lower_samplers.rs). The state tracker binds the texture of unit
/// `SamplerUnits[i]` at index i of the stage (st_atom_texture.c:114-155,
/// st_atom_sampler.c:243), and glUniform1i on the uniform sets
/// `SamplerUnits[opaque[stage].index + element]` (uniform_query.cpp:
/// 1557-1588): so index i reads the unit of that uniform's element, which
/// is binding `binding[i]` here.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Samplers {
    binding: [u8; MAX_LOOK_UPS],
    n: usize,
    /// Bit i: the look-ups at index i read a cube map.
    cube: u64,
    /// Bit i: of those, the cube is read as the 2D array of its six faces
    /// (a vertex shader's in a build that reports ES 2.0, select.rs
    /// `VsRecord::cube_layers`).
    layers: u64,
}

impl Samplers {
    const NONE: Samplers = Samplers { binding: [0; MAX_LOOK_UPS], n: 0, cube: 0, layers: 0 };

    /// The bindings of the descriptor indices `textures` (bit i: a look-up
    /// reads index i), of which `cube` are read as cube maps, in stage
    /// `sh` whose sampler uniforms the link indexed as `b`; `m` is the
    /// stage's front-end module, which `sh` was translated from.
    ///
    /// `unread_elements` (the arch-7 compile) takes an element of a sampler
    /// array, or a sampler of a structure, that no look-up reads below an
    /// index that is read: it holds its own binding, as Mesa's does. Mesa's
    /// link marks every element of an active sampler uniform used (gl_nir_link_uniforms.c:
    /// 913-918, `shader_samplers_used`, the program's `SamplersUsed`), so
    /// the state tracker binds the texture of that element's unit there
    /// (st_atom_texture.c:113-121 skips only an index whose bit is clear),
    /// and panfrost writes its descriptor and its sampler (pan_cmdstream.c:
    /// 1955-1979, 2037-2041); the jm_ref scene `sampler_hole` holds Mesa's
    /// frame (tools/mali/panfrost/jm_ref/gl/scenes.txt). Without it (arch
    /// 10) the element is refused.
    fn of(
        sh: &Shader,
        b: &Bindings,
        m: &ir::Module<'_>,
        textures: u64,
        cube: u64,
        unread_elements: bool,
    ) -> R<Samplers> {
        let mut out = Samplers { cube, ..Samplers::NONE };
        /* bit i: a structure's index nothing reads, filled below */
        let mut holes = 0u64;
        out.n = (u64::BITS - textures.leading_zeros()) as usize;
        if out.n > MAX_LOOK_UPS {
            return refuse("a descriptor index past the record's sampler bindings");
        }
        /* the uniform whose indices hold i */
        let holder = |i: usize| {
            (0..b.n).find(|&k| {
                let first = b.index[k] as usize;
                (first..first + sh.var(b.vars[k]).ty.array.max(1) as usize).contains(&i)
            })
        };
        for (i, slot) in out.binding[..out.n].iter_mut().enumerate() {
            if (textures >> i) & 1 == 0 {
                /* an index nothing reads: of a sampler of a structure the
                 * stage does not look up (no variable holds it;
                 * opaque_indices numbers it as Mesa's get_next_index does),
                 * filled below; an element of a sampler array is refused
                 * without `unread_elements` (arch 10) and holds its own
                 * binding with it, which Mesa's link marks used */
                /* an element of a structure's sampler array nothing reads
                 * is such a structure index too: Mesa's variable is the
                 * structure, numbered whole (lower_samplers.rs
                 * `reserves_indices`) */
                if !holder(i).is_some_and(|k| !sh.var(b.vars[k]).name.starts_with(lower_samplers::SPLIT_PREFIX)) {
                    /* arch 7: that member's own binding, which Mesa's link
                     * marks used as well (get_next_index reserves the
                     * structure's indices, :913-918 marks each) */
                    if unread_elements {
                        *slot = b
                            .unread_binding(sh, m.uniforms, i as u32)
                            .map_or(refuse("a structure's sampler the front end's reflection does not name"), Ok)?;
                        continue;
                    }
                    holes |= 1 << i;
                    continue;
                }
                if !unread_elements {
                    return refuse("a descriptor index no look-up reads below one that is read");
                }
                /* arch 7: the element's own binding, as a read one's */
            }
            let k = holder(i).map_or(refuse("a descriptor index of no sampler uniform"), Ok)?;
            let var = sh.var(b.vars[k]);
            let element = i - b.index[k] as usize;
            /* a sampler in a structure: the split variable's element is
             * the one of its rows' (lower_samplers.rs `member_binding`) */
            if let Some(path) = var.name.strip_prefix(lower_samplers::SPLIT_PREFIX) {
                *slot = lower_samplers::member_binding(m.uniforms, path, element)
                    .map_or(refuse("a structure's sampler the front end's reflection does not name"), Ok)?;
                continue;
            }
            /* the translation names the variable after the module's row
             * (from_ir/tex.rs `sampler_var`: an array's row is `a[0]`) */
            let row = m
                .uniforms
                .iter()
                .find(|u| {
                    u.dword_off == SHC_UNIFORM_NO_BLOCK && u.name.strip_suffix("[0]").unwrap_or(u.name) == var.name
                })
                .map_or(refuse("a sampler uniform the front end's reflection does not name"), Ok)?;
            if element >= usize::from(row.array_len.max(1)) {
                return refuse("a sampler array element past the reflection's row");
            }
            *slot =
                u8::try_from(usize::from(row.binding) + element).map_or(refuse("a sampler binding past 255"), Ok)?;
        }
        /* arch 10 only: the draw binds a texture at every index of the
         * list, and the hole names the binding of the next index read, a
         * texture the draw samples anyway (the old path's rule, mali/mod.rs;
         * Mesa binds the index's own, as above) */
        for i in (0..out.n.saturating_sub(1)).rev().filter(|&i| (holes >> i) & 1 != 0) {
            out.binding[i] = out.binding[i + 1];
        }
        Ok(out)
    }

    /// The bindings of both vertex variants (both read the vertex
    /// shader's tables): one list, the longer, which must agree with the
    /// other where both have an index.
    fn union(a: &Samplers, b: &Samplers) -> R<Samplers> {
        let (long, short) = if a.n >= b.n { (a, b) } else { (b, a) };
        if long.binding[..short.n] != short.binding[..short.n] {
            return refuse("the vertex variants' look-ups at one index of two bindings");
        }
        Ok(Samplers { cube: a.cube | b.cube, layers: a.layers | b.layers, ..*long })
    }

    /// Into the stage code: `MaliShader::samplers`, `sampler` (the first),
    /// `cube_samplers`, `cube_layers`.
    fn publish(&self, sc: &mut StageCode<'_>) {
        sc.samplers[..self.n].copy_from_slice(&self.binding[..self.n]);
        sc.nsamplers = self.n;
        sc.info.sampler = self.binding[..self.n].first().copied();
        sc.info.cube_samplers = self.cube;
        sc.info.cube_layers = self.layers;
    }
}

/// The generic slots of the vertex shader's varying layout, as the
/// record's [`VaryingSlot`]s (one per slot of `pan_build_varying_layout_
/// compact`, at its byte offset).
///
/// Each slot names a varying as the old path's record does: the vertex
/// shader's location of it in the vertex record ([`Generic::vs_varying`]),
/// the fragment shader's in the fragment record (`slots`), each the
/// front end's location of the declaration in its own stage.
#[derive(Clone, Copy)]
struct Generic {
    slots: [VaryingSlot; old_select::MAX_VARYINGS],
    /// By slot, the vertex shader's location of the varying.
    vs_varying: [Option<u8>; old_select::MAX_VARYINGS],
    n: usize,
}

impl Generic {
    const NONE: Generic = Generic {
        slots: [VaryingSlot { varying: None, comps: 0, section: Section::Generic, offset: 0, mask: 0 };
            old_select::MAX_VARYINGS],
        vs_varying: [None; old_select::MAX_VARYINGS],
        n: 0,
    };

    /// The slots as the vertex record lists them.
    fn vertex_slots(&self) -> impl Iterator<Item = VaryingSlot> + '_ {
        self.slots[..self.n].iter().zip(&self.vs_varying).map(|(s, v)| VaryingSlot { varying: *v, ..*s })
    }
}

/// The program's varying held by the slot at `location` (a generic
/// location of the vertex shader's layout) as both stages name it: the
/// vertex shader's and the fragment shader's front-end location of its
/// declaration. The slot's first lane `nir_opt_varyings`' compaction
/// filled (`origins`) came from a lane of a varying's final place
/// (`places`, by [`Placement::matches`]); a matrix or array varying's lane
/// is in the declaration of its column or element (link_varyings.rs: the
/// front end declares each).
fn slot_varying(
    location: u8,
    origins: &opt_varyings::Origins,
    placement: &Placement<'_>,
    places: &[Place],
    vm: &ir::Module<'_>,
    fm: &ir::Module<'_>,
) -> R<(u8, u8)> {
    let Some((at, comp)) = (0..4).find_map(|c| origins.of(location, c)) else {
        return refuse("a varying slot the link did not fill");
    };
    let var0 = VARYING_SLOT_VAR0 as i32;
    let lane = (i32::from(at) - var0) * 4 + i32::from(comp);
    for (m, p) in placement.matches().iter().zip(places) {
        let start = (p.fin.location - var0) * 4 + i32::from(p.fin.frac);
        if lane < start || lane >= start + i32::from(p.fin.comps) {
            continue;
        }
        let k = ((lane - start) / i32::from(m.ty.vec.max(1))) as usize;
        let decl = |decls: &[ir::IoDecl<'_>], first: usize| {
            let name = decls[first].name;
            match decls.get(first + k) {
                Some(d) if k > 0 && d.name.strip_prefix(name).is_some_and(|r| r.starts_with('[')) => d.location,
                _ => decls[first].location,
            }
        };
        return Ok((decl(vm.outputs, usize::from(m.output)), decl(fm.inputs, usize::from(m.input))));
    }
    refuse("a varying slot of no varying of the program")
}

/// The mediump and lowp uniforms of a stage (the fp16 storage of
/// `LowerPrecisionFloat16Uniforms`, as the measures take them:
/// from_ir_tests.rs `fp16_names`), of its uniforms as declared.
#[derive(Clone, Copy)]
pub(super) struct Fp16<'a>(&'a [reflect::UniformDecl<'a>]);

impl<'a> Fp16<'a> {
    pub(super) fn of(r: &reflect::Reflection<'a>) -> Fp16<'a> {
        Fp16(r.declared)
    }

    fn has(&self, name: &str) -> bool {
        use crate::shaderc::online::ast::Precision;
        self.0.iter().any(|u| u.name == name && matches!(u.precision, Precision::Medium | Precision::Low))
    }
}

/// The attribute map `map` with an entry at no location for each
/// declaration of `attribs` (the front end's rows, in declaration order)
/// it does not name. The link's map of a program whose bindings only
/// reorder the compile's attributes (src/gl/program.rs `reorder_map`)
/// names the compile's rows, its active attributes, alone: an inactive one
/// (dEQP's `bind_inactive_aliasing`: `a_{i+16}`, bound at `a_i`'s location
/// and read only in an `if (0 != 0)`) has no entry. Mesa's compile drops
/// such a variable (do_dead_code) before its link places any attribute
/// (gl_assign_attribute_or_color_locations), so it is at no location in
/// Mesa either; `with_attrib_map` drops a declaration at no location. None
/// when the entries do not fit the map.
pub fn with_inactive(map: &ShcAttribMap, attribs: &[reflect::AttribRow<'_>]) -> Option<ShcAttribMap> {
    use crate::shaderc::online::powervr::abi::{map_entry, matrix_columns};
    use crate::shaderc::{ShcAttribBinding, SHC_ATTRIB_NO_LOCATION};
    let mut full = *map;
    let mut count = usize::from(full.count).min(full.b.len());
    for (i, r) in attribs.iter().enumerate() {
        if map_entry(&full.b[..count], i, r.name).is_some() {
            continue;
        }
        *full.b.get_mut(count)? = ShcAttribBinding {
            location: SHC_ATTRIB_NO_LOCATION,
            columns: matrix_columns(r.gl_type).unwrap_or(1),
            gl_type: r.gl_type,
            active: 0,
            decl: u8::try_from(i).ok()?,
            ..ShcAttribBinding::ZERO
        };
        count += 1;
    }
    full.count = u8::try_from(count).ok()?;
    Some(full)
}

/// A stage through the front end with the origin table, and for a vertex
/// shader with a map the program's attribute locations by the source's
/// ([`super::from_ir::shader_of_bound`]): the map as mod.rs
/// `compile_vs_mapped_blocks`' step applies it
/// (`powervr::abi::with_attrib_map`), whose rows say where each declared
/// attribute went. The module stays at the source's locations: two
/// attributes the map binds to one location are two variables there.
pub(super) fn front<'a>(
    stage: u32,
    glsl: &[u8],
    map: Option<&ShcAttribMap>,
    a: &'a Arena<'a>,
) -> R<(Lowered<'a>, Option<&'a [Option<u8>]>)> {
    use crate::shaderc::online::powervr::abi::{matrix_columns, with_attrib_map};
    let l = codegen::lower_source_nir(stage, glsl, &[], a)
        .map_err(|_| PassError::Refused { pass: PASS, shape: "the front end refuses a stage" })?;
    let Some(map) = map.filter(|_| stage == SHC_STAGE_VERTEX) else {
        return Ok((l, None));
    };
    /* the rows alone: the module stays at the source's locations, where
     * a dead alias's load still stands in its dead branch */
    let module = a.alloc_copy(core::slice::from_ref(&ir::Module { instrs: &[], ..l.module })).map_err(oom)?;
    let map = with_inactive(map, l.reflection.attribs)
        .ok_or(PassError::Refused { pass: PASS, shape: "the attribute map does not apply" })?;
    let (_, rows) = with_attrib_map(a, &module[0], l.reflection.attribs, &map)
        .map_err(|_| PassError::Refused { pass: PASS, shape: "the attribute map does not apply" })?;
    let bound = a.alloc_filled(256, None::<u8>).map_err(oom)?;
    for r in l.reflection.attribs {
        /* a declaration the link did not place has no row */
        let Some(to) = rows.iter().find(|x| x.name == r.name) else { continue };
        for c in 0..matrix_columns(r.gl_type).unwrap_or(1) {
            if let Some(b) = bound.get_mut(usize::from(r.location) + usize::from(c)) {
                *b = to.location.checked_add(c);
            }
        }
    }
    Ok((l, Some(bound)))
}

/// What the link reads of a stage besides its translation
/// ([`interface`]).
pub(super) struct Interface<'a> {
    /// The front end's module with its interface alone: the inputs, the
    /// outputs and the record of the varyings' use, which place the
    /// program's varyings, and the uniform rows. No instruction.
    pub m: ir::Module<'a>,
    /// The stage's uniforms as declared, for their fp16 storage.
    pub fp16: Fp16<'a>,
    /// [`front`]'s attribute locations.
    pub bound: Option<&'a [Option<u8>]>,
    /// The sampler bindings whose look-ups a sampler-state variant would
    /// remap (`lodkey::mag_switch_sensitivity`), read of the body.
    pub mag_sensitivity: u32,
    /// The first look-up form of GLSL ES 3.00 in the body
    /// ([`es3_look_ups`]).
    pub es3_look_up: Option<&'static str>,
}

/// A stage through the front end ([`front`]) for its [`Interface`], which
/// alone stays in the arena, packed down to where the stage's source
/// started: the link needs both stages' interfaces before it translates
/// either, and a module held from here on would lie under both
/// translations though its own translation rewrites it and the other reads
/// its interface alone. The stage goes through the front end again right
/// before its translation ([`at_ssa_owned`]).
pub(super) fn interface<'a>(stage: u32, glsl: &[u8], map: Option<&ShcAttribMap>, a: &'a Arena<'a>) -> R<Interface<'a>> {
    let mark = a.used();
    let (l, bound) = front(stage, glsl, map, a)?;
    // SAFETY: `l` and `bound` were made from `mark` on, and nothing else
    // made since is read again.
    unsafe { interface_of(l, bound, mark, a) }
}

/// [`interface`] of a stage [`front`] has read already: `l` and `bound`,
/// made from the arena's mark `mark` on.
///
/// # Safety
/// Of what the arena holds at or above `mark`, nothing is read again but
/// through the interface returned: `l`'s other tables, and whatever else
/// was allocated there, are dangling once this returns.
pub(super) unsafe fn interface_of<'a>(
    l: Lowered<'a>,
    bound: Option<&'a [Option<u8>]>,
    mark: usize,
    a: &'a Arena<'a>,
) -> R<Interface<'a>> {
    use crate::shaderc::online::lower::{relocate_with, Carried};
    let m = l.module;
    let mag_sensitivity = crate::shaderc::online::lodkey::mag_switch_sensitivity(&m);
    let es3_look_up = es3_look_ups(&m);
    let module = ir::Module {
        inputs: m.inputs,
        outputs: m.outputs,
        uniforms: m.uniforms,
        varying_use: m.varying_use,
        uniform_dwords: m.uniform_dwords,
        ..ir::Module::empty(m.stage)
    };
    /* of the reflection, the uniforms as declared alone ([`Fp16`]) */
    let reflection = reflect::Reflection {
        uniforms: &[],
        attribs: &[],
        varyings: &[],
        outputs: &[],
        uniform_dwords: 0,
        blocks: &[],
        block_members: &[],
        ..l.reflection
    };
    let mut carried = [Carried::of(bound.unwrap_or(&[]))];
    /* no text: the names in the source's copy are blocks as any other, and
     * the copy goes */
    let l = relocate_with(a, Lowered { module, reflection }, "", mark, &mut carried).map_err(oom)?;
    // SAFETY: the table is where `relocate_with` says it is now, whole and
    // unchanged, in the arena's buffer.
    let bound = bound.map(|b| unsafe { core::slice::from_raw_parts(carried[0].ptr as *const Option<u8>, b.len()) });
    Ok(Interface { m: l.module, fp16: Fp16::of(&l.reflection), bound, mag_sensitivity, es3_look_up })
}

/// What the arena held, in bytes from its start, at the last program's
/// translations, by stage (the vertex shader's, the fragment shader's):
/// what lies under the translation's own tables but for the source's
/// copy, a module the translation does not own too; and what it held when
/// the translation's walk started (`from_ir::WALK_HELD`). For the test
/// that bounds the first (tests/mali_snir_arena_front.rs).
#[cfg(any(test, feature = "host-test"))]
pub static TRANSLATION_HELD: [[core::sync::atomic::AtomicUsize; 2]; 2] =
    [const { [const { core::sync::atomic::AtomicUsize::new(0) }; 2] }; 2];

/// A stage through the front end and translated to the `ssa` point
/// (gl_nir_linker.c:55-66, as pipeline_tests.rs `translated_at_ssa`), the
/// front end's module the translation's own
/// ([`super::from_ir::shader_of_owned`]): of what this allocates, the
/// shader and the source's copy, which holds its names, stay. `place` is
/// the program's varyings and `bound` the stage's attribute locations
/// ([`Interface::bound`]); `mag_switch` is the ES 2.0 magnification switch
/// of the sampler bindings, a sampler-state variant of the arch-7 program
/// (snir/linked.rs `link`).
///
/// The translation keeps the instruction table at the arena's far end,
/// where it grows in place (`Shader::instrs_to_far_end`), and it stays
/// there: for the run's own stage, whose passes grow it further, and for
/// the other stage until its passes ahead of the link are done
/// ([`ahead_of_link`]).
pub(super) fn at_ssa_owned<'a>(
    stage: u32,
    glsl: &[u8],
    place: Placement<'a>,
    fp16: &Fp16<'_>,
    bound: Option<&'a [Option<u8>]>,
    mag_switch: u32,
    a: &'a Arena<'a>,
) -> R<Shader<'a, 'a>> {
    /* the source's copy is the front end's first allocation: with no free
     * block left it starts at the arena's top, and the module's tables
     * right after it */
    a.forget_free();
    let text = a.used();
    let mut sh = match translated_owned(stage, glsl, text, place, fp16, bound, mag_switch, true, a) {
        Err(e) if super::from_ir::reopened(&e) => {
            /* the walk named a variable again that one of its pieces had
             * lowered (from_ir/user_calls.rs `Tx::close_piece`): the
             * stage once more from its source, every variable left to
             * nir_lower_vars_to_ssa below */
            // SAFETY: the translation that failed returned nothing, and
            // `place`, `bound` and `fp16`'s names were made before `text`.
            unsafe { a.reset_to(text) };
            translated_owned(stage, glsl, text, place, fp16, bound, mag_switch, false, a)
        }
        r => r,
    }?;
    #[cfg(any(test, feature = "host-test"))]
    let peaks = &TRANSLATION_PEAK[usize::from(stage == SHC_STAGE_FRAGMENT)];
    #[cfg(any(test, feature = "host-test"))]
    peaks[1].store(a.peak(), core::sync::atomic::Ordering::Relaxed);
    let mark = sh.compact_mark();
    super::lower_vars_to_ssa::lower_vars_to_ssa(&mut sh)?;
    sh.validate("nir_lower_vars_to_ssa");
    super::remove_dead_variables::remove_dead_variables(&mut sh, mode::FUNCTION_TEMP | mode::SHADER_TEMP)?;
    /* the translation's and the two passes' dead entries go before the
     * tables are packed (most of what the translation made: a value it
     * builds per reader and removes again), however few: lower_vars_to_ssa
     * gives the entries of what it removes to what it makes
     * (Shader::instr_discard), so fewer than half may be dead while they
     * still take much of the tables */
    sh.sweep_dead();
    // SAFETY: the two passes return no data of their own.
    unsafe { sh.compact(mark) }?;
    #[cfg(any(test, feature = "host-test"))]
    peaks[2].store(a.peak(), core::sync::atomic::Ordering::Relaxed);
    Ok(sh)
}

/// The most the arena held ([`Arena::peak`], of the whole run so far) when
/// the last program's stages (the vertex shader's, the fragment shader's)
/// were translated, when the translation was packed, and at the `ssa`
/// point ([`at_ssa_owned`]). For the test that bounds the first
/// (tests/mali_snir_arena_ssa.rs).
#[cfg(any(test, feature = "host-test"))]
pub static TRANSLATION_PEAK: [[core::sync::atomic::AtomicUsize; 3]; 2] =
    [const { [const { core::sync::atomic::AtomicUsize::new(0) }; 3] }; 2];

/// [`at_ssa_owned`]'s front end and translation, the shader packed down to
/// the source's copy at `text`; `pieces` as
/// [`super::from_ir::shader_of_owned`]'s.
fn translated_owned<'a>(
    stage: u32,
    glsl: &[u8],
    text: usize,
    place: Placement<'a>,
    fp16: &Fp16<'_>,
    bound: Option<&'a [Option<u8>]>,
    mag_switch: u32,
    pieces: bool,
    a: &'a Arena<'a>,
) -> R<Shader<'a, 'a>> {
    let (l, _) = front(stage, glsl, None, a)?;
    let m = l.module;
    /* the translation's own tables and the module's rewrites are dead once
     * the shader is made: only the shader stays above the mark (the note's
     * "The scratch arena"). The module is the translation's when the
     * source's copy is where it is expected; else it stays under it */
    let copied = a.used().checked_sub(text).is_some_and(|n| n >= glsl.len())
        // SAFETY: `[text, text + glsl.len())` was handed out, as bytes or
        // as tables of plain values, and nothing writes it meanwhile.
        && unsafe { core::slice::from_raw_parts(a.at(text) as *const u8, glsl.len()) } == glsl;
    let own = if copied { text + glsl.len() } else { a.used() };
    #[cfg(any(test, feature = "host-test"))]
    let held = &TRANSLATION_HELD[usize::from(stage == SHC_STAGE_FRAGMENT)];
    #[cfg(any(test, feature = "host-test"))]
    held[0].store(own - glsl.len(), core::sync::atomic::Ordering::Relaxed);
    // SAFETY: `m` and all that lies at or above `own` are read no more but
    // through the shader; `place`, `bound` and `fp16`'s names were made
    // before `text`.
    let mut sh = unsafe {
        super::from_ir::shader_of_owned(&m, own, place, &|n: &str| fp16.has(n), bound, mag_switch, pieces, a)
    }?;
    #[cfg(any(test, feature = "host-test"))]
    held[1].store(
        super::from_ir::WALK_HELD.load(core::sync::atomic::Ordering::Relaxed),
        core::sync::atomic::Ordering::Relaxed,
    );
    #[cfg(any(test, feature = "host-test"))]
    TRANSLATION_PEAK[usize::from(stage == SHC_STAGE_FRAGMENT)][0]
        .store(a.peak(), core::sync::atomic::Ordering::Relaxed);
    // SAFETY: shader_of_owned returns the shader alone; nothing else
    // allocated from `own` on is read again.
    unsafe { sh.compact(own) }?;
    Ok(sh)
}

/// The first stage translated ([`at_ssa_owned`]) through the
/// link's first `gl_nir_opts` before the other stage is translated
/// (`pipeline::link_opts_ahead`): the loop removes most of a translated
/// shader, and while the shader is the arena's top each pass packs it
/// (`Shader::compact_mark`), so the second translation, the link's deepest
/// step, works above a shader of a few hundred instructions instead of
/// one of thousands. The far end then goes back for that translation.
pub(super) fn ahead_of_link(sh: &mut Shader, arch: u32) -> R<()> {
    pipeline::link_opts_ahead(sh, arch)?;
    sh.instrs_from_far_end()?;
    Ok(())
}

/// `pan_arch` of the product's GPUs (Valhall, the Mali-G310 and G610).
const ARCH: u32 = 10;

/// The varying precisions a translated shader declares at the temporary
/// places: the vertex shader's outputs (location, first component,
/// precision), or the fragment shader's inputs (location, precision)
/// (pipeline_tests.rs `shader_precisions`). Into `room`, which the caller
/// allocated before the shader was translated, so that the shader stays
/// the arena's top; a shader with more varying variables than `room`
/// holds gets a list of its own.
pub(super) fn precisions<'a>(
    sh: &Shader,
    m: u32,
    room: &'a mut [(u8, u8, u8)],
    a: &Arena<'a>,
) -> R<&'a [(u8, u8, u8)]> {
    let of = |v: u32| *sh.var(VarId(v));
    let hit = |v: &super::Var| v.mode == m && v.location >= i32::from(VARYING_SLOT_VAR0);
    let n = (0..sh.num_vars()).filter(|&v| hit(&of(v))).count();
    let out = if n <= room.len() { &mut room[..n] } else { a.alloc_filled(n, (0u8, 0u8, 0u8)).map_err(oom)? };
    for (o, v) in out.iter_mut().zip((0..sh.num_vars()).map(of).filter(hit)) {
        *o = (v.location as u8, v.location_frac, v.precision);
    }
    Ok(out)
}

/// One run: the pipeline and the selection of the program `which` on `sh`,
/// its linked shader or a copy, and the back end, whose words alone stay in
/// the arena, parked at its end ([`Run::at`], [`Arena::park`]). Above
/// `mark` the arena holds the shader alone: the back end keeps only the
/// program, which `keep_prog` moves down to there
/// (docs/notes/mali-shader-nir.md 7.5, "The back end after the selection").
fn run<'a>(
    l: &Linked<'a>,
    (sh, mark): (Shader<'a, 'a>, usize),
    which: Which,
    layout: &mut fau::Layout,
    marks: &mut Marks,
) -> R<Run> {
    let a = l.a;
    let mut out = AVec::new();
    let run = match which {
        Which::Vertex(variant) => {
            let mut vsh = sh;
            l.vertex_variant(&mut vsh, variant)?;
            let (m, fl) = (l.vs_module(), l.fs_module());
            let moved = select::moved_uniforms(&m, &fl, &vsh)?;
            let ubo = select::ubo_layout(&select::with_moved(&m, &fl, &moved, a)?, &vsh)?;
            let mut p = prog(a)?;
            let caps = super::loop_cap::lower_loop_cap(&mut vsh)?;
            let rec = select::vs_variant(&mut p, &mut vsh, a)?;
            cap_values(&mut p, &vsh, &caps)?;
            let samplers =
                stage_samplers(&vsh, &l.pair.vs_samplers, &m, rec.textures, rec.samplers, rec.cube_textures)?;
            /* a build that reports ES 2.0 reads a vertex shader's cube as
             * the 2D array of its faces, as the old path does (mod.rs
             * `vertex_cubes_as_layers`, pan_lower_tex.rs `cube_as_layers`) */
            if rec.cube_layers & !rec.cube_textures != 0 {
                return Err(PassError::Mali(MaliError::Defect(super::super::Defect::IrIndex)));
            }
            let samplers = Samplers { layers: rec.cube_layers, ..samplers };
            let tls_size = vsh.scratch_size;
            /* the far end goes back with the shader, which is not read again */
            vsh.drop_instrs();
            // SAFETY: from here on the run reads `p` and Copy values on the
            // stack (`rec`, `samplers`, `ubo`, `tls_size`) alone; the copy
            // and every table above `mark` are not read again.
            unsafe { keep_prog(a, mark, &mut p) };
            let c = finish_passes_nir(&mut p, layout, false, &ubo, a, &mut out, marks)?;
            let ubo = memory_loads(&p).then_some(ubo);
            let no_psiz = match variant {
                Variant::Position => no_psiz_copy(&mut p, &mut out, a)?,
                Variant::Varying | Variant::None => 0,
            };
            Run {
                at: 0,
                words: c.words,
                no_psiz,
                preload: c.preload,
                work_reg_count: c.work_reg_count,
                tls_size,
                vs: rec,
                fs: FsRecord::NONE,
                samplers,
                moved,
                ubo,
            }
        }
        Which::Fragment => {
            let mut fsh = sh;
            /* for one colour buffer, as Mesa's default key */
            pipeline::fragment_of(&mut fsh, &l.pair, 1)?;
            let m = l.fs_module();
            let ubo = select::ubo_layout(&m, &fsh)?;
            let mut p = prog(a)?;
            let caps = super::loop_cap::lower_loop_cap(&mut fsh)?;
            let rec = select::fs_variant(&mut p, &mut fsh, &l.pair.info, a)?;
            cap_values(&mut p, &fsh, &caps)?;
            let samplers =
                stage_samplers(&fsh, &l.pair.fs_samplers, &m, rec.textures, rec.samplers, rec.cube_textures)?;
            let tls_size = fsh.scratch_size;
            fsh.drop_instrs();
            // SAFETY: as in the vertex arm.
            unsafe { keep_prog(a, mark, &mut p) };
            let c = finish_passes_nir(&mut p, layout, true, &ubo, a, &mut out, marks)?;
            let ubo = memory_loads(&p).then_some(ubo);
            Run {
                at: 0,
                words: c.words,
                no_psiz: 0,
                preload: c.preload,
                work_reg_count: c.work_reg_count,
                tls_size,
                vs: VsRecord::NONE,
                fs: rec,
                samplers,
                moved: select::Moved::NONE,
                ubo,
            }
        }
    };
    let words = a.park(out.as_slice()).map_err(oom)?;
    // SAFETY: the run is Copy values; of what it allocated, the parked
    // words alone are read again.
    unsafe { a.reset_to(mark) };
    Ok(Run { at: words.as_ptr() as usize, ..run })
}

/// Give back everything the run allocated at or above `mark` but the
/// program's instruction table, which moves down to there (mod.rs
/// `keep_table`): the back end's passes (`finish_passes_nir`) read and
/// write the BIR program alone, so the translated shaders, the front
/// ends' modules and the selection's tables need not stay under them. The
/// table is cut to the program and room for what the early passes insert
/// (at most three tenths of the program on the committed shaders, the
/// moves of the vectors' lanes; one with more grows).
///
/// # Safety
/// Nothing allocated at or above `mark` but `p.ins` is read or written
/// again (as [`Arena::reset_to`]).
unsafe fn keep_prog<'a>(a: &Arena<'a>, mark: usize, p: &mut crate::shaderc::online::mali::bir::Prog<'a>) {
    cut_table(a, p, p.n / 3 + 32);
    // SAFETY: the caller's contract.
    unsafe { keep_table(a, mark, p) }
}

/// Vertex stage `vs` with the uniforms of fragment stage `fs` the link
/// moved (`moved`, [`Program::vs_moved`]) in its module and reflection, at
/// the dwords the vertex layout gave them (`select::with_moved`): the
/// vertex record's uniform table then names them, and the GL core writes
/// each into the vertex block too (a name in both stages' tables is one
/// location that writes both blocks, gl/program.rs). The block's dwords
/// reach the last of them.
pub fn with_moved_rows<'a>(
    vs: crate::shaderc::online::lower::Lowered<'a>,
    fs: &crate::shaderc::online::lower::Lowered<'a>,
    moved: &select::Moved,
    a: &Arena<'a>,
) -> R<crate::shaderc::online::lower::Lowered<'a>> {
    if !moved.any() {
        return Ok(vs);
    }
    let module = select::with_moved(&vs.module, &fs.module, moved, a)?;
    let added = &module.uniforms[vs.module.uniforms.len()..];
    let n = vs.reflection.uniforms.len() + added.len();
    let fill =
        fs.reflection.uniforms.first().copied().map_or(refuse("a moved uniform without a reflection row"), Ok)?;
    let rows = a.alloc_filled(n, fill).map_err(oom)?;
    rows[..vs.reflection.uniforms.len()].copy_from_slice(vs.reflection.uniforms);
    let mut dwords = vs.reflection.uniform_dwords;
    for (o, d) in rows[vs.reflection.uniforms.len()..].iter_mut().zip(added) {
        let r = fs
            .reflection
            .uniforms
            .iter()
            .find(|r| r.name == d.name)
            .map_or(refuse("a moved uniform the fragment shader's reflection does not name"), Ok)?;
        *o = reflect::UniformRow { dword_off: d.dword_off, ..*r };
        dwords = dwords.max(d.dword_off + d.dwords);
    }
    let reflection = reflect::Reflection { uniforms: rows, uniform_dwords: dwords, ..vs.reflection };
    Ok(crate::shaderc::online::lower::Lowered { module, reflection })
}

/// The kept loops' pass counters ([`super::loop_cap`], a DELIBERATE
/// deviation from Mesa) named to the back end's schedulers, which place
/// Mesa's instructions as if the counters' were not there (bir.rs
/// `Prog::cap`, `Prog::cap_words`), as the old walks name theirs. The
/// selection numbered the defs (`nir_index_ssa_defs`), and a BIR value is
/// its def's index.
fn cap_values(p: &mut crate::shaderc::online::mali::bir::Prog<'_>, sh: &Shader, caps: &super::loop_cap::Caps) -> R<()> {
    for &d in caps.defs() {
        let v = u16::try_from(sh.def(d).index).map_err(|_| PassError::Mali(MaliError::ValueTableFull))?;
        p.cap.set(v);
        p.cap_words.set(v);
    }
    Ok(())
}

/// Whether the program loads uniforms from memory (an `LD_PKA`: an
/// element read at a run-time index, `load_ubo` of a non-constant offset,
/// bi_emit_load_ubo): its record then keeps the block ([`loaded_block`]).
fn memory_loads(p: &crate::shaderc::online::mali::bir::Prog<'_>) -> bool {
    p.as_slice().iter().any(|i| matches!(i.op, crate::shaderc::online::mali::bir::Op::LdPka { .. }))
}

/// The block the record keeps for a stage whose programs load from memory
/// (`MaliShader::ubo`, Mesa's `ubo_mask` bit 0): the layout of the runs
/// that load (`select::ubo_layout`: the stage's uniforms at their
/// `driver_location` words, Mesa's packed parameter storage, which the
/// state tracker uploads whole as UBO 0). The frame uploads each row's
/// words from word 0 up, one after the other (src/mali/frame.rs
/// `check_draw`); a layout with a word no row covers (a uniform variable
/// the pipeline removed below one it kept) is refused by name, as are two
/// vertex variants that load in different layouts.
fn loaded_block(runs: &[&Run]) -> R<old_select::UboLayout> {
    let mut kept: Option<old_select::UboLayout> = None;
    for l in runs.iter().filter_map(|r| r.ubo.as_ref()) {
        match &kept {
            Some(k) if k.as_slice() != l.as_slice() => {
                return refuse("two vertex variants that load the uniform block in different layouts")
            }
            Some(_) => {}
            None => kept = Some(*l),
        }
    }
    let Some(k) = kept else { return Ok(old_select::UboLayout::NONE) };
    let mut next = 0;
    for r in k.as_slice() {
        if r.word != next {
            return refuse("a loaded uniform block with a word no uniform of the stage covers");
        }
        next += r.words();
    }
    k.kept().map_err(PassError::Mali)
}

/// A look-up in either stage whose explicit level the old path remaps in
/// a sampler-state variant (lodkey.rs `remap_mag_switch`: the ES 2.0
/// magnification switch, in a build that reports ES 2.0 only). The draw
/// asks for that variant of a sensitive stage (backend.rs `sensitivity_of`),
/// which this path does not compile (`MaliError::ProgramVariant`): such a
/// program is the old path's. A route decision, not a step the path
/// fails: [`compile_program`] asks it after the runs, so a program the
/// path refuses anyway names that step (the measures and the pins read
/// the first step the path does not lower, tests/mali_snir_tex_sorder.rs).
fn look_ups_with_variants(mag_sensitivity: u32) -> bool {
    crate::REPORT_ES2 && crate::shaderc::lod_variants_enabled().1 && mag_sensitivity != 0
}

/// The sampler bindings of a stage's look-ups ([`Samplers::of`]): the
/// texture descriptors the selection found read (`textures`, of which
/// `cube` as cube maps) and the sampler descriptors (`samplers`), which the
/// GLSL look-up takes at the texture's index (gl_nir_lower_samplers gives
/// `sampler_index` the same value).
fn stage_samplers(
    sh: &Shader,
    b: &Bindings,
    m: &ir::Module<'_>,
    textures: u64,
    samplers: u64,
    cube: u64,
) -> R<Samplers> {
    if samplers & !textures != 0 || cube & !textures != 0 {
        return Err(PassError::Mali(MaliError::Defect(super::super::Defect::IrIndex)));
    }
    Samplers::of(sh, b, m, textures, cube, false)
}

/// [`Samplers::of`] for the arch-7 compile (snir/product_bifrost.rs): the
/// sampler bindings of descriptor indices 0 to the highest one read, of
/// the stage `sh` whose sampler uniforms the link indexed as `b`, from its
/// front-end module `m`; the same rule and the same refusals but one: an
/// element of a sampler array, or a structure's sampler, no look-up reads
/// below an index that is read holds its own binding, as Mesa's ([`Samplers::of`]'s
/// `unread_elements`).
#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
pub(super) fn sampler_bindings(
    sh: &Shader,
    b: &Bindings,
    m: &ir::Module<'_>,
    textures: u64,
) -> R<([u8; MAX_LOOK_UPS], usize)> {
    let s = Samplers::of(sh, b, m, textures, 0, true)?;
    Ok((s.binding, s.n))
}

/// The generic slots of `layout` (the vertex shader's varying layout) as
/// the record's slots: one per slot, at its byte offset, its 32-bit words.
/// The frame's varying size is the largest end of them
/// (src/mali/program.rs `StageMeta::of`); Mesa's is `generic_size_B`
/// (pan_csf.c:1506-1507), equal only when the layout ends on a whole word.
/// `varying` names the varying of the slot at a location in both stages
/// ([`slot_varying`]: the vertex shader's location, the fragment
/// shader's).
fn generic_slots(layout: &[Option<io_vs::VaryingSlot>], varying: impl Fn(u8) -> R<(u8, u8)>) -> R<Generic> {
    let mut g = Generic::NONE;
    let mut end = 0u32;
    for s in layout.iter().flatten().filter(|s| s.section == VaryingSection::Generic) {
        let bytes = u32::from(s.ncomps) * u32::from(s.alu_type.size()) / 8;
        let words = bytes.div_ceil(4);
        let Ok(offset) = u16::try_from(s.offset) else { return refuse("a varying slot at no offset") };
        if s.location < VARYING_SLOT_VAR0 {
            return refuse("a generic varying slot below VARYING_SLOT_VAR0");
        }
        let (vs_location, fs_location) = varying(s.location)?;
        let slot = g.slots.get_mut(g.n).map_or(refuse("more varying slots than the record holds"), Ok)?;
        g.vs_varying[g.n] = Some(vs_location);
        *slot = VaryingSlot {
            varying: Some(fs_location),
            comps: words as u8,
            section: Section::Generic,
            offset,
            mask: ((1u16 << words.min(4)) - 1) as u8,
        };
        g.n += 1;
        end = end.max(u32::from(offset) + bytes);
    }
    if !end.is_multiple_of(4) {
        return refuse("a varying layout that does not end on a whole word (the frame's varying size)");
    }
    Ok(g)
}

/// The empty stage code of `stage`, as `compile_stage` starts it.
pub(in crate::shaderc::online::mali) fn stage_code<'s>(stage: u32, code: &'s [u64], fau: fau::Layout) -> StageCode<'s> {
    let none = VaryingSlot { varying: None, comps: 0, section: Section::Position, offset: 0, mask: 0 };
    StageCode {
        code,
        info: MaliShader {
            magic: super::super::MALI_RECORD_MAGIC,
            stage,
            preload: 0,
            work_reg_count: 0,
            secondary: None,
            no_psiz_offset: None,
            fau: &[],
            attributes: &[],
            varyings: &[],
            colour_f16: false,
            colour_outputs: 0,
            compacted: false,
            moved: &[],
            sampler: None,
            samplers: &[],
            cube_samplers: 0,
            cube_layers: 0,
            helper_threads: false,
            can_discard: false,
            uses_flat_shading: false,
            ubo: &[],
            undef_inputs: false,
            forms_at_link: false,
            program: 0,
            awaits_program: None,
            tls_size: 0,
            arch7: None,
        },
        fau,
        ubo: old_select::UboLayout::NONE,
        attributes: [(0, 0); super::super::MAX_ATTRIBUTES],
        nattr: 0,
        prods: 0,
        rows: 0,
        marks: [0; super::super::Table::ALL.len()],
        varyings: [none; 1 + old_select::MAX_VARYINGS],
        nvar: 0,
        moved: [super::super::motion::Moved::NONE; super::super::motion::MAX_MOVED],
        nmoved: 0,
        samplers: [0; super::super::nir_fs::MAX_LOOK_UPS],
        nsamplers: 0,
    }
}

/// The vertex shader's stage code: the position program, its copy without
/// the point size store, the varying program (mod.rs `compile_stage`'s
/// layout of the words).
fn vertex_code<'s>(code: &'s [u64], pos: &Run, var: &Run, generic: &Generic, fau: fau::Layout) -> R<StageCode<'s>> {
    let (vp, vv) = (&pos.vs, &var.vs);
    let mut sc = stage_code(SHC_STAGE_VERTEX, code, fau);
    sc.info.preload = pos.preload;
    sc.info.work_reg_count = pos.work_reg_count;
    sc.info.tls_size = pos.tls_size.max(var.tls_size);
    if pos.no_psiz > 0 {
        sc.info.no_psiz_offset = Some((pos.words * 8) as u32);
    }
    if var.words > 0 {
        sc.info.secondary = Some(Secondary {
            offset: ((pos.words + pos.no_psiz) * 8) as u32,
            preload: var.preload,
            work_reg_count: var.work_reg_count,
        });
    }
    /* the attribute records both programs read, in location order as the
     * old path lists them */
    for &(loc, record) in vp.attributes[..vp.nattr].iter().chain(&vv.attributes[..vv.nattr]) {
        match sc.attributes[..sc.nattr].iter().find(|a| a.0 == loc) {
            Some(a) if a.1 != record => return refuse("one attribute location at two records"),
            Some(_) => {}
            None => {
                let slot = sc.attributes.get_mut(sc.nattr).map_or(refuse("more attribute records than kept"), Ok)?;
                *slot = (loc, record);
                sc.nattr += 1;
            }
        }
    }
    sc.attributes[..sc.nattr].sort_unstable_by_key(|a| a.0);
    sc.varyings[0] = VaryingSlot { varying: None, comps: 4, section: Section::Position, offset: 0, mask: 0xf };
    sc.nvar = 1;
    /* a varying program stores the generic section; without one the
     * layout has no generic slot the program writes */
    if var.words > 0 {
        for (o, s) in sc.varyings[1..1 + generic.n].iter_mut().zip(generic.vertex_slots()) {
            *o = s;
        }
        sc.nvar += generic.n;
    } else if generic.n > 0 {
        return refuse("generic varyings and no varying program");
    }
    sc.rows = vp.rows | vv.rows;
    sc.ubo = loaded_block(&[pos, var])?;
    Samplers::union(&pos.samplers, &var.samplers)?.publish(&mut sc);
    Ok(sc)
}

/// The fragment shader's stage code.
fn fragment_code<'s>(code: &'s [u64], frag: &Run, generic: &Generic, fau: fau::Layout) -> R<StageCode<'s>> {
    let fr = &frag.fs;
    let mut sc = stage_code(SHC_STAGE_FRAGMENT, code, fau);
    /* a flat load: Mesa then allows no rotating primitives
     * (pan_cmdstream.h:311-317), as the frame does for a record with the
     * flag (src/mali/frame.rs) */
    sc.info.uses_flat_shading = fr.uses_flat_shading;
    sc.info.preload = frag.preload;
    sc.info.work_reg_count = frag.work_reg_count;
    sc.info.tls_size = frag.tls_size;
    sc.info.colour_f16 = fr.colour_f16;
    sc.info.colour_outputs = fr.colour_outputs;
    sc.info.can_discard = fr.can_discard;
    sc.info.helper_threads = fr.helper_threads;
    /* the slots the fragment shader loads from: every generic slot of the
     * layout (nir_opt_varyings removed the vertex outputs it does not
     * read); the frame counts them (`StageMeta::varyings`) */
    if fr.nload > 0 {
        sc.varyings[..generic.n].copy_from_slice(&generic.slots[..generic.n]);
        sc.nvar = generic.n;
    }
    sc.rows = fr.rows;
    sc.ubo = loaded_block(&[frag])?;
    frag.samplers.publish(&mut sc);
    Ok(sc)
}
