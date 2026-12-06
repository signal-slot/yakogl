// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shader NIR path in the product (docs/notes/mali-shader-nir.md
//! sections 7.3, 7.4; step S13): a whole program through the translation,
//! Mesa's passes and the selection, into the two stage records the old
//! path makes (`StageCode`), or a refusal by name.
//!
//! The unit is the program, not the stage. A stage gives no words without
//! the other: the link's `nir_link_varying_precision` and
//! `nir_opt_varyings` read both shaders (pipeline.rs `vertex`,
//! `fragment`), the varyings' places come from both modules
//! (`link_varyings::Placement`), and the fragment shader loads from the
//! vertex shader's varying layout. So the product asks for a program at
//! glLinkProgram, where both sources and the attribute map are known
//! (online/backend.rs `vs_for_fragment` and `link_by_sources`); the
//! compile of one stage only says whether the stage may be the path's
//! ([`owns_alone`]).
//!
//! The steps are the ones the measures run (`pipeline_tests.rs`
//! `translated_at_ssa`, `deqp_measure_tests.rs` `new_path`,
//! `select_tests.rs` `variant_of` and `fs_program_of`): per run, both
//! stages through the front end with the origin table, the classifier, the
//! translation to the `ssa` point, then the pipeline and the selection of
//! one program. The pipeline changes both shaders, so each of the three
//! programs (the vertex shader's position and varying variants, the
//! fragment shader) is made from fresh translations, as the measures make
//! them: three runs, each in an arena of its own over the same part of the
//! scratch, which only the words and the records leave.
//!
//! What the record needs and this path does not give yet is refused here by
//! name, never guessed: a look-up (the sampler units of Mesa's sampler
//! indices are not mapped to the program's bindings yet), a flat varying,
//! a uniform block read from memory, a varying layout of a size that is not
//! whole words.

use super::super::{
    fau, finish_passes_nir, no_psiz_copy, prog, select as old_select, MaliError, MaliShader, Marks, Secondary, Section,
    StageCode, VaryingSlot, MAX_CODE_WORDS,
};
use super::io_link::{VaryingLink, VARYING_SLOT_VAR0};
use super::io_vs::{self, VaryingSection};
use super::link_varyings::{Place, Placement};
use super::pipeline::{self, FragmentOptions, Options, Variant};
use super::select::{self, FsRecord, VsRecord};
use super::{mode, PassError, Shader, VarId};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::{codegen, ir, reflect, sema};
use crate::shaderc::{ShcAttribMap, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

type R<T> = Result<T, PassError>;

/// The pass name of this file's own refusals.
const PASS: &str = "the product's shader NIR program";

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

fn oom<E>(_: E) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

/// The two sources of a program and its attribute map (gl/program.rs
/// `attrib_layout`, `None` when the link keeps the front end's locations).
#[derive(Clone, Copy)]
pub struct Sources<'p> {
    pub vs: &'p [u8],
    pub fs: &'p [u8],
    pub map: Option<&'p ShcAttribMap>,
}

/// A program the path compiled: both stages' code and facts, in the
/// caller's scratch, as `compile_stage` gives them to `record`.
pub struct Program<'s> {
    pub vs: StageCode<'s>,
    pub fs: StageCode<'s>,
    /// The most the three runs held of the scratch at once, in bytes.
    pub scratch_peak: usize,
}

/// Whether the shader NIR path may take stage `glsl` in some program:
/// the front end lowers it and the classifier (`scope::owns`) keeps it.
/// The stage's compile asks it when the old path refuses the stage, to
/// leave the verdict to the link (backend.rs `compile_and_publish_keyed`
/// through `mali::compile_linked_blocks`). False on any refusal.
#[inline(never)]
pub fn owns_alone(stage: u32, glsl: &[u8], scratch: &Arena<'_>) -> bool {
    let Ok(l) = codegen::lower_source_nir(stage, glsl, &[], scratch) else { return false };
    let Some(fp16) = Fp16::of(stage, glsl, scratch) else { return false };
    super::scope::owns(&l.module, &|n: &str| fp16.has(n)).is_ok()
}

/// The program `src` through the path, both stages, or the first refusal.
pub fn compile_program<'s>(src: Sources<'_>, scratch: &Arena<'s>) -> R<Program<'s>> {
    let vs_out = scratch.alloc_filled(MAX_CODE_WORDS, 0u64).map_err(oom)?;
    let fs_out = scratch.alloc_filled(MAX_CODE_WORDS, 0u64).map_err(oom)?;
    /* the rest of the scratch is the runs' (a little is left for the
     * caller's record, made after them from the old front end) */
    let room = scratch.left().saturating_sub(RECORD_ROOM) & !7;
    if room == 0 {
        return Err(PassError::Mali(MaliError::OutOfScratch));
    }
    let buf = scratch.alloc_filled(room, 0u8).map_err(oom)?;
    let mut vs_layout = fau::Layout::EMPTY;
    let mut fs_layout = fau::Layout::EMPTY;
    let mut marks = Marks::default();
    let mut peak = 0usize;
    let pos = {
        let a = Arena::new(&mut buf[..]);
        let r = run(&a, src, Which::Vertex(Variant::Position), &mut vs_layout, vs_out, &mut marks);
        peak = peak.max(a.peak());
        r?
    };
    let pos_words = pos.words + pos.no_psiz;
    let var = {
        let a = Arena::new(&mut buf[..]);
        let r = run(&a, src, Which::Vertex(Variant::Varying), &mut vs_layout, &mut vs_out[pos_words..], &mut marks);
        peak = peak.max(a.peak());
        r?
    };
    let frag = {
        let a = Arena::new(&mut buf[..]);
        let r = run(&a, src, Which::Fragment, &mut fs_layout, fs_out, &mut marks);
        peak = peak.max(a.peak());
        r?
    };
    // SAFETY: `buf` is the scratch's latest allocation and nothing refers
    // to it any more (each run's arena is gone, and only words and Copy
    // records left them).
    unsafe { scratch.give_back(buf) };
    let vs = vertex_code(&vs_out[..pos_words + var.words], &pos, &var, &frag.generic, vs_layout)?;
    let fs = fragment_code(&fs_out[..frag.words], &frag, fs_layout)?;
    Ok(Program { vs, fs, scratch_peak: peak })
}

/// Scratch kept back from the runs for the caller's record (the old front
/// end, the reflection, the attribute rows: `mali::record`).
const RECORD_ROOM: usize = 1 << 20;

/// Which program a run makes.
#[derive(Clone, Copy)]
enum Which {
    Vertex(Variant),
    Fragment,
}

/// What a run gives back besides the words it wrote.
struct Run {
    /// The words written (padding included).
    words: usize,
    /// The words of the copy without the point size store (position
    /// variant only; 0 when it has none).
    no_psiz: usize,
    preload: u64,
    work_reg_count: u8,
    /// A vertex variant's record ([`VsRecord::NONE`] for the fragment
    /// shader's run).
    vs: VsRecord,
    /// The fragment shader's record ([`FsRecord::NONE`] for a vertex
    /// variant's run).
    fs: FsRecord,
    /// The generic slots of the vertex varying layout, which the fragment
    /// shader's run finds (none in a vertex variant's run).
    generic: Generic,
}

/// The generic slots of the vertex shader's varying layout, as the
/// record's [`VaryingSlot`]s (one per slot of `pan_build_varying_layout_
/// compact`, at its byte offset).
#[derive(Clone, Copy)]
struct Generic {
    slots: [VaryingSlot; old_select::MAX_VARYINGS],
    n: usize,
}

impl Generic {
    const NONE: Generic = Generic {
        slots: [VaryingSlot { varying: None, comps: 0, section: Section::Generic, offset: 0, mask: 0 };
            old_select::MAX_VARYINGS],
        n: 0,
    };
}

/// The mediump and lowp uniforms of a stage (the fp16 storage of
/// `LowerPrecisionFloat16Uniforms`, as the measures take them:
/// from_ir_tests.rs `fp16_names`).
struct Fp16<'a> {
    decls: &'a [reflect::UniformDecl<'a>],
}

impl<'a> Fp16<'a> {
    fn of(stage: u32, glsl: &[u8], a: &Arena<'a>) -> Option<Fp16<'a>> {
        let st = if stage == SHC_STAGE_FRAGMENT { sema::Stage::Fragment } else { sema::Stage::Vertex };
        let src = core::str::from_utf8(glsl).ok()?;
        let src = a.alloc_str(src).ok()?;
        let d = reflect::interface(a, st, src).ok()?;
        Some(Fp16 { decls: d.uniforms })
    }

    fn has(&self, name: &str) -> bool {
        use crate::shaderc::online::ast::Precision;
        self.decls.iter().any(|u| u.name == name && matches!(u.precision, Precision::Medium | Precision::Low))
    }
}

/// A stage through the front end with the origin table, at the program's
/// attribute locations for a vertex shader with a map (mod.rs
/// `compile_vs_mapped_blocks`' step).
fn front<'a>(stage: u32, glsl: &[u8], map: Option<&ShcAttribMap>, a: &'a Arena<'a>) -> R<ir::Module<'a>> {
    let l = codegen::lower_source_nir(stage, glsl, &[], a)
        .map_err(|_| PassError::Refused { pass: PASS, shape: "the front end refuses a stage" })?;
    match map.filter(|_| stage == SHC_STAGE_VERTEX) {
        None => Ok(l.module),
        Some(map) => {
            let module = a.alloc_copy(core::slice::from_ref(&l.module)).map_err(oom)?;
            crate::shaderc::online::powervr::abi::with_attrib_map(a, &module[0], l.reflection.attribs, map)
                .map(|(m, _)| *m)
                .map_err(|_| PassError::Refused { pass: PASS, shape: "the attribute map does not apply" })
        }
    }
}

/// A translated stage at the `ssa` point (gl_nir_linker.c:55-66, as
/// pipeline_tests.rs `translated_at_ssa`).
fn at_ssa<'r, 'a>(
    m: &ir::Module<'a>,
    partner: &ir::Module<'_>,
    fp16: &Fp16<'_>,
    a: &'r Arena<'a>,
) -> R<Shader<'r, 'a>> {
    let mut sh = super::from_ir::shader_of(m, Some(partner), &|n: &str| fp16.has(n), a)?;
    super::lower_vars_to_ssa::lower_vars_to_ssa(&mut sh)?;
    super::remove_dead_variables::remove_dead_variables(&mut sh, mode::FUNCTION_TEMP | mode::SHADER_TEMP)?;
    Ok(sh)
}

/// The varying precisions a translated shader declares at the temporary
/// places: the vertex shader's outputs (location, first component,
/// precision), or the fragment shader's inputs (location, precision)
/// (pipeline_tests.rs `shader_precisions`).
fn precisions<'a>(sh: &Shader, m: u32, a: &Arena<'a>) -> R<&'a [(u8, u8, u8)]> {
    let of = |v: u32| *sh.var(VarId(v));
    let hit = |v: &super::Var| v.mode == m && v.location >= i32::from(VARYING_SLOT_VAR0);
    let n = (0..sh.num_vars()).filter(|&v| hit(&of(v))).count();
    let out = a.alloc_filled(n, (0u8, 0u8, 0u8)).map_err(oom)?;
    for (o, v) in out.iter_mut().zip((0..sh.num_vars()).map(of).filter(hit)) {
        *o = (v.location as u8, v.location_frac, v.precision);
    }
    Ok(out)
}

/// One run: both stages translated, the pipeline and the selection of the
/// program `which`, its words into `out`.
fn run<'a>(
    a: &'a Arena<'a>,
    src: Sources<'_>,
    which: Which,
    layout: &mut fau::Layout,
    out: &mut [u64],
    marks: &mut Marks,
) -> R<Run> {
    let vm = front(SHC_STAGE_VERTEX, src.vs, src.map, a)?;
    let fm = front(SHC_STAGE_FRAGMENT, src.fs, None, a)?;
    /* a look-up in either stage: its sampler is not mapped to a binding */
    if [&vm, &fm].iter().any(|m| m.instrs.iter().any(|op| matches!(op, ir::Op::Tex { .. } | ir::Op::TexSize { .. }))) {
        return refuse("a look-up (Mesa's sampler indices are not mapped to the program's bindings yet)");
    }
    let fp16v = Fp16::of(SHC_STAGE_VERTEX, src.vs, a).ok_or(PassError::Mali(MaliError::OutOfScratch))?;
    let fp16f = Fp16::of(SHC_STAGE_FRAGMENT, src.fs, a).ok_or(PassError::Mali(MaliError::OutOfScratch))?;
    let placement = Placement::of(&vm, &fm, a)?;
    let places: &[Place] = placement.places(&fm, a)?;
    let mut vsh = at_ssa(&vm, &fm, &fp16v, a)?;
    let mut fsh = at_ssa(&fm, &vm, &fp16f, a)?;
    let vs_prec = precisions(&vsh, mode::SHADER_OUT, a)?;
    let fs_prec3 = precisions(&fsh, mode::SHADER_IN, a)?;
    let fs_prec = a.alloc_filled(fs_prec3.len(), (0u8, 0u8)).map_err(oom)?;
    for (o, x) in fs_prec.iter_mut().zip(fs_prec3) {
        *o = (x.0, x.2);
    }
    let link = VaryingLink { fs_precision: Some(fs_prec), vs_precision: Some(vs_prec), places: Some(places) };
    match which {
        Which::Vertex(variant) => {
            pipeline::vertex(&mut vsh, Some(&mut fsh), variant, &Options { arch: 10, link }, None)?;
            /* the uniform block's words by the old front end's module, as
             * the measures map them (select_tests.rs `variant_of`) */
            let m = super::super::lower_source(SHC_STAGE_VERTEX, src.vs, &[], a)
                .map_err(|_| PassError::Refused { pass: PASS, shape: "the front end refuses the vertex shader" })?;
            let ubo = select::ubo_layout(&m.module, &vsh)?;
            let mut p = prog(a)?;
            let rec = select::vs_variant(&mut p, &mut vsh, a)?;
            let c = finish_passes_nir(&mut p, layout, false, &ubo, a, out, marks)?;
            memory_loads(&p)?;
            let no_psiz = match variant {
                Variant::Position => no_psiz_copy(&mut p, &mut out[c.words..])?,
                Variant::Varying => 0,
            };
            Ok(Run {
                words: c.words,
                no_psiz,
                preload: c.preload,
                work_reg_count: c.work_reg_count,
                vs: rec,
                fs: FsRecord::NONE,
                generic: Generic::NONE,
            })
        }
        Which::Fragment => {
            let opts = FragmentOptions { arch: 10, link, nr_cbufs_for_fragcolor: 1 };
            let (info, vlayout) = pipeline::fragment_and_layout(&mut fsh, Some(&mut vsh), &opts, None)?;
            let generic = generic_slots(vlayout.as_ref().map(|l| &l[..]).unwrap_or(&[]))?;
            let m = super::super::lower_source(SHC_STAGE_FRAGMENT, src.fs, &[], a)
                .map_err(|_| PassError::Refused { pass: PASS, shape: "the front end refuses the fragment shader" })?;
            let ubo = select::ubo_layout(&m.module, &fsh)?;
            let mut p = prog(a)?;
            let rec = select::fs_variant(&mut p, &mut fsh, &info, a)?;
            let c = finish_passes_nir(&mut p, layout, true, &ubo, a, out, marks)?;
            memory_loads(&p)?;
            Ok(Run {
                words: c.words,
                no_psiz: 0,
                preload: c.preload,
                work_reg_count: c.work_reg_count,
                vs: VsRecord::NONE,
                fs: rec,
                generic,
            })
        }
    }
}

/// A program that loads uniforms from memory (`LD_PKA`) needs the block's
/// layout in its record (`MaliShader::ubo`), which this path does not
/// make: refused. Its selection pushes every uniform word today.
fn memory_loads(p: &crate::shaderc::online::mali::bir::Prog<'_>) -> R<()> {
    if p.as_slice().iter().any(|i| matches!(i.op, crate::shaderc::online::mali::bir::Op::LdPka { .. })) {
        return refuse("a uniform load from memory (the record's block layout is not made)");
    }
    Ok(())
}

/// The generic slots of `layout` (the vertex shader's varying layout) as
/// the record's slots: one per slot, at its byte offset, its 32-bit words.
/// The frame's varying size is the largest end of them
/// (src/mali/program.rs `StageMeta::of`); Mesa's is `generic_size_B`
/// (pan_csf.c:1506-1507), equal only when the layout ends on a whole word.
fn generic_slots(layout: &[Option<io_vs::VaryingSlot>]) -> R<Generic> {
    let mut g = Generic::NONE;
    let mut end = 0u32;
    for s in layout.iter().flatten().filter(|s| s.section == VaryingSection::Generic) {
        let bytes = u32::from(s.ncomps) * u32::from(s.alu_type.size()) / 8;
        let words = bytes.div_ceil(4);
        let Ok(offset) = u16::try_from(s.offset) else { return refuse("a varying slot at no offset") };
        let Some(location) = s.location.checked_sub(VARYING_SLOT_VAR0) else {
            return refuse("a generic varying slot below VARYING_SLOT_VAR0");
        };
        let slot = g.slots.get_mut(g.n).map_or(refuse("more varying slots than the record holds"), Ok)?;
        *slot = VaryingSlot {
            varying: Some(location),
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
            ubo: &[],
            undef_inputs: false,
            program: 0,
            awaits_program: None,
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
        sc.varyings[1..1 + generic.n].copy_from_slice(&generic.slots[..generic.n]);
        sc.nvar += generic.n;
    } else if generic.n > 0 {
        return refuse("generic varyings and no varying program");
    }
    sc.rows = vp.rows | vv.rows;
    Ok(sc)
}

/// The fragment shader's stage code.
fn fragment_code<'s>(code: &'s [u64], frag: &Run, fau: fau::Layout) -> R<StageCode<'s>> {
    let (fr, generic) = (&frag.fs, &frag.generic);
    if fr.textures != 0 || fr.samplers != 0 || fr.cube_textures != 0 {
        return refuse("a look-up (Mesa's sampler indices are not mapped to the program's bindings yet)");
    }
    /* Mesa then allows no rotating primitives (pan_cmdstream.h:311-317),
     * which the frame does not know of */
    if fr.uses_flat_shading {
        return refuse("a flat varying (the frame's provoking-vertex rule)");
    }
    let mut sc = stage_code(SHC_STAGE_FRAGMENT, code, fau);
    sc.info.preload = frag.preload;
    sc.info.work_reg_count = frag.work_reg_count;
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
    Ok(sc)
}
