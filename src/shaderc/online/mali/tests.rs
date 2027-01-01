// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The back end against its references.
//!
//! * The byte reference: Mesa 26.2.1's GL driver on drm-shim
//!   (tools/mali/drm_shim_ref.sh), its programs extracted by
//!   `pan_ref_diff.py extract --draw` into tools/mali/testdata/*.expect.json:
//!   tri and tri_varying (the board's tri.c and tri_varying.c), and the
//!   triangle sample (tools/shaders/gl_test_es100/passthrough.vert and
//!   interp_color.frag, triangle_sample.expect.json, made the same way).
//!   Every region's words are compared one by one, a mismatch printed with
//!   both sides' disassembly; the facts (work registers, preload mask, the
//!   secondary offset, the FAU words) are compared too.
//! * The board: Mesa 25.0.7 (tools/mali/testdata/board-25.0.7/), which
//!   differs from 26.2.1 by the four causes README-pan_shc.md names. Each
//!   region's difference is pinned by its differing word count and digest,
//!   computed as pan_ref_diff.py computes them, so that a gap that closes
//!   and a new difference both fail.
//!
//! A score here says only that nothing these programs cover differs.
//!
//! A test that compiles GLSL ES 3.00 is `cfg(not(feature = "report-es2"))`:
//! a `report-es2` build (the boards' dEQP-GLES2 images) refuses such a
//! source in the front end, before this back end, which is the same code in
//! both builds. The Mali feature set without `report-es2` runs those tests;
//! `the_corpus_verdicts_are_pinned` checks the refusal.

use super::bir;
use super::fau::FauWord;
use super::isa;
use super::{MaliError, MaliShader, Section, VaryingSlot};
use crate::shaderc::online::codegen::{self, CompileError};
use crate::shaderc::online::ir::{self, AluOp};
use crate::shaderc::online::store;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
use std::fmt::Write as _;

/* ---- the references, as committed ---------------------------------- */

const TRI_VS: &str = include_str!("../../../../tools/mali/testdata/tri.vert");
const TRI_FS: &str = include_str!("../../../../tools/mali/testdata/tri.frag");
const TV_VS: &str = include_str!("../../../../tools/mali/testdata/tri_varying.vert");
const TV_FS: &str = include_str!("../../../../tools/mali/testdata/tri_varying.frag");
const SAMPLE_VS: &str = include_str!("../../../../tools/shaders/gl_test_es100/passthrough.vert");
const SAMPLE_FS: &str = include_str!("../../../../tools/shaders/gl_test_es100/interp_color.frag");
const TRI_26: &str = include_str!("../../../../tools/mali/testdata/tri.expect.json");
const TV_26: &str = include_str!("../../../../tools/mali/testdata/tri_varying.expect.json");
const SAMPLE_26: &str = include_str!("../../../../tools/mali/testdata/triangle_sample.expect.json");
const SAMPLE_96X64: &str = include_str!("../../../../tools/mali/testdata/triangle_sample_96x64.expect.json");
const TRI_25: &str = include_str!("../../../../tools/mali/testdata/board-25.0.7/tri.expect.json");
const TV_25: &str = include_str!("../../../../tools/mali/testdata/board-25.0.7/tri_varying.expect.json");

/// One region of an expect.json (pan_ref_diff.py's `extract` output).
#[derive(Debug, Default)]
pub(super) struct Region {
    pub words: Vec<u64>,
    pub work_reg_count: u8,
    pub preload: u64,
    /// None when the trace printed no FAU table for the region.
    pub fau: Option<Vec<u32>>,
}

/// The text after `"key":` in `s`.
fn after<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("\"{key}\":");
    s.find(&k).map(|i| s[i + k.len()..].trim_start())
}

/// The quoted hex strings of the array that starts `s`.
fn hex_array(s: &str) -> Option<Vec<u64>> {
    if s.starts_with("null") {
        return None;
    }
    let end = s.find(']')?;
    Some(s[1..end].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect())
}

/// A region by name, or None when the expect.json has none.
pub(super) fn region(json: &str, name: &str) -> Option<Region> {
    let r = after(json, name)?;
    let end = r.find("\n  }").unwrap_or(r.len());
    let r = &r[..end];
    let num = |k: &str| after(r, k).map(|t| t.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or(""));
    Some(Region {
        words: hex_array(after(r, "words")?)?,
        work_reg_count: num("work_reg_count")?.parse().ok()?,
        preload: u64::from_str_radix(after(r, "preload")?.trim_matches(|c| c == '"').get(2..18)?, 16).ok()?,
        fau: hex_array(after(r, "fau")?).map(|v| v.into_iter().map(|w| w as u32).collect()),
    })
}

/// The top-level `secondary_offset`.
pub(super) fn secondary_offset(json: &str) -> Option<u32> {
    after(json, "secondary_offset")?.split(',').next()?.trim().parse().ok()
}

/* ---- our side ------------------------------------------------------- */

/// A compiled stage: its code as 64-bit words and its record.
pub(super) struct Stage {
    pub code: Vec<u64>,
    pub info: Info,
    /// The uniform rows of the record (name, first dword, dwords).
    pub uniforms: Vec<(String, u16, u16)>,
}

/// A copy of a [`MaliShader`] that owns its arrays: the record's own live
/// in a keep transaction that ends with the compile (it keeps nothing), so
/// the next compile reuses that memory.
#[derive(Clone, Debug)]
pub(super) struct Info {
    pub stage: u32,
    pub preload: u64,
    pub work_reg_count: u8,
    pub secondary: Option<super::Secondary>,
    pub no_psiz_offset: Option<u32>,
    pub fau: Vec<FauWord>,
    pub attributes: Vec<(u8, u8)>,
    pub varyings: Vec<VaryingSlot>,
    pub colour_f16: bool,
    pub colour_outputs: u32,
    pub compacted: bool,
    pub moved: Vec<super::motion::Moved>,
    pub sampler: Option<u8>,
    pub samplers: Vec<u8>,
    pub cube_samplers: u64,
    pub cube_layers: u64,
    pub helper_threads: bool,
    pub can_discard: bool,
    pub uses_flat_shading: bool,
    pub ubo: Vec<super::UboRow>,
    pub undef_inputs: bool,
    pub forms_at_link: bool,
    pub program: u64,
    pub awaits_program: Option<MaliError>,
    pub tls_size: u32,
}

impl Info {
    fn of(r: &MaliShader<'_>) -> Info {
        Info {
            stage: r.stage,
            preload: r.preload,
            work_reg_count: r.work_reg_count,
            secondary: r.secondary,
            no_psiz_offset: r.no_psiz_offset,
            fau: r.fau.to_vec(),
            attributes: r.attributes.to_vec(),
            varyings: r.varyings.to_vec(),
            colour_f16: r.colour_f16,
            colour_outputs: r.colour_outputs,
            compacted: r.compacted,
            moved: r.moved.to_vec(),
            sampler: r.sampler,
            samplers: r.samplers.to_vec(),
            cube_samplers: r.cube_samplers,
            cube_layers: r.cube_layers,
            helper_threads: r.helper_threads,
            can_discard: r.can_discard,
            uses_flat_shading: r.uses_flat_shading,
            ubo: r.ubo.to_vec(),
            undef_inputs: r.undef_inputs,
            forms_at_link: r.forms_at_link,
            program: r.program,
            awaits_program: r.awaits_program,
            tls_size: r.tls_size,
        }
    }

    /// The record again, borrowing this copy's arrays.
    pub fn shader(&self) -> MaliShader<'_> {
        MaliShader {
            magic: super::MALI_RECORD_MAGIC,
            stage: self.stage,
            preload: self.preload,
            work_reg_count: self.work_reg_count,
            secondary: self.secondary,
            no_psiz_offset: self.no_psiz_offset,
            fau: &self.fau,
            attributes: &self.attributes,
            varyings: &self.varyings,
            colour_f16: self.colour_f16,
            colour_outputs: self.colour_outputs,
            compacted: self.compacted,
            moved: &self.moved,
            sampler: self.sampler,
            samplers: &self.samplers,
            cube_samplers: self.cube_samplers,
            cube_layers: self.cube_layers,
            helper_threads: self.helper_threads,
            can_discard: self.can_discard,
            uses_flat_shading: self.uses_flat_shading,
            ubo: &self.ubo,
            undef_inputs: self.undef_inputs,
            forms_at_link: self.forms_at_link,
            program: self.program,
            awaits_program: self.awaits_program,
            tls_size: self.tls_size,
            arch7: None,
        }
    }
}

/// One stage compiled alone, by the code generator itself: no back-end
/// entry point, no cache, no link. A program's words are what
/// [`compile_linked`] returns; this is for a test of one stage (a gap, a
/// stage-alone pan_shc reference, the corpus verdicts), and its name says
/// so at every call.
///
/// With the shader NIR path in the product (feature `mali-shader-nir`) a
/// stage the old path refuses and that path may own compiles to a record
/// that awaits the program ([`Info::awaits_program`], the verdict left to
/// glLinkProgram): that is the old path's refusal here, as a stage alone
/// has no program.
pub(super) fn compile_alone(stage: u32, src: &str) -> Result<Stage, CompileError> {
    let _k = store::test_keep();
    let st = store::with_scratch(|s| {
        codegen::compile_linked_blocks(stage, src.as_bytes(), 0, &[], s, store::keep()).map(|(sh, _)| stage_of(&sh))
    })
    .expect("the scratch arena is free")?;
    match st.info.awaits_program {
        Some(e) => Err(CompileError::BackEnd(codegen::BackEndError::Mali(e))),
        None => Ok(st),
    }
}

/// A compiled record as the tests read it (its arrays copied out of keep).
fn stage_of(sh: &crate::shaderc::ShcShader) -> Stage {
    let dw = sh.usc_words();
    let code = dw.chunks(2).map(|c| c[0] as u64 | (c[1] as u64) << 32).collect();
    let uniforms = if sh.uniforms.is_null() {
        Vec::new()
    } else {
        // SAFETY: the record's rows live in keep, as long as `sh`.
        let rows = unsafe { core::slice::from_raw_parts(sh.uniforms, sh.num_uniforms as usize) };
        rows.iter()
            .map(|u| {
                let bytes: Vec<u8> = u.name.iter().map(|&b| b as u8).take_while(|&b| b != 0).collect();
                (String::from_utf8_lossy(&bytes).into_owned(), u.dword_off, u.dwords)
            })
            .collect()
    };
    Stage { code, info: Info::of(MaliShader::of(sh).expect("a Mali record")), uniforms }
}

/// A program's words without the zero padding (a program never ends in an
/// all-zero word, va_pack.c:1225-1239).
fn trim(w: &[u64]) -> Vec<u64> {
    let mut v = w.to_vec();
    while v.last() == Some(&0) {
        v.pop();
    }
    v
}

/// The regions of a vertex stage: position, then varying (empty when none).
fn vs_regions(s: &Stage) -> (Vec<u64>, Vec<u64>) {
    match s.info.secondary {
        Some(sec) => {
            let at = sec.offset as usize / 8;
            (trim(&s.code[..at]), trim(&s.code[at..]))
        }
        None => (trim(&s.code), Vec::new()),
    }
}

/// The position programs of a vertex stage, each with its byte offset in
/// the code. A shader that writes gl_PointSize has two: with the point size
/// store at 0, which a point draw runs, and without it at `no_psiz_offset`,
/// which every other draw runs. Any other shader has one.
fn vs_positions(s: &Stage) -> Vec<(u32, Vec<u64>)> {
    let end = s.info.secondary.map_or(s.code.len(), |sec| sec.offset as usize / 8);
    match s.info.no_psiz_offset {
        Some(at) => {
            let cut = at as usize / 8;
            vec![(0, trim(&s.code[..cut])), (at, trim(&s.code[cut..end]))]
        }
        None => vec![(0, trim(&s.code[..end]))],
    }
}

/// The position program of `s` that the draw of the reference `json` ran:
/// its byte offset and its words. An expect.json holds as `vs.position`
/// only that one, and its `secondary_offset` is the distance from it to
/// the varying program: the program with the store ran when that distance
/// is ours from the start of the code (the caller checks the distance
/// against the offset returned here). A reference without a varying
/// program names no distance: there the program with the store ran when
/// its words are the reference's, and a reference equal to neither is
/// reported against the program without the store, the one gl_ref.py's
/// default draw runs.
fn vs_ran(s: &Stage, json: &str) -> (u32, Vec<u64>) {
    let mut all = vs_positions(s);
    let last = all.pop().expect("a position program");
    let Some(with_store) = all.pop() else {
        return last;
    };
    let with_store_ran = match (s.info.secondary, secondary_offset(json)) {
        (Some(sec), Some(distance)) => sec.offset == distance,
        _ => region(json, "vs.position").is_some_and(|r| r.words == with_store.1),
    };
    if with_store_ran {
        with_store
    } else {
        last
    }
}

/// The bytes a program of `words` 64-bit words takes in the code: up to the
/// next 128 bytes past 16 more.
fn padded_words(words: usize) -> usize {
    (words * 8 + 16).div_ceil(128) * 16
}

fn text(w: u64) -> String {
    let mut s = String::new();
    match isa::describe_word(w, &mut s) {
        Ok(()) => s,
        Err(e) => format!("{e:?}"),
    }
}

/// Byte-equal, word by word; a mismatch lists every differing word with
/// both disassemblies.
fn assert_words(name: &str, ours: &[u64], theirs: &[u64]) {
    if ours == theirs {
        return;
    }
    let mut m = format!("{name}: {} words ours, {} reference\n", ours.len(), theirs.len());
    for i in 0..ours.len().max(theirs.len()) {
        let (o, t) = (ours.get(i), theirs.get(i));
        let mark = if o == t { ' ' } else { '*' };
        let _ = writeln!(
            m,
            "{mark}[{i:2}] ours {:<18} {}\n      ref  {:<18} {}",
            o.map_or("(none)".into(), |w| format!("{w:016x}")),
            o.map_or(String::new(), |w| text(*w)),
            t.map_or("(none)".into(), |w| format!("{w:016x}")),
            t.map_or(String::new(), |w| text(*w)),
        );
    }
    panic!("{m}");
}

/// One change the kept-loop cap makes to a Mesa 26.2.1 fragment program
/// (nir_fs.rs `loop_cap_limit`, a DELIBERATE deviation: Mesa has no pass
/// counter; docs/notes/mali-loop-board-failures.md). Positions are of the
/// result, the edits applied in order; every word no edit names still
/// compares against the reference, and the facts (work registers, preload,
/// FAU) are the reference's.
#[derive(Clone, Copy, Debug)]
pub(super) enum CapEdit {
    /// A word of the cap, inserted at this position: the pre-header's
    /// `IADD_IMM.i32.reconverge rc, 0x0, #0x1000` (LOOP_CAP, or a counted
    /// loop's own count of head entries: `#0x66` for 101 passes), the header's
    /// `IADD_IMM.i32 rc, rc^, #0xFFFFFFFF` and `ICMP_OR.s32.lt.m1 rs, rc,
    /// 0x0, 0x0`, and after a float test the `LSHIFT_OR.i32 .., 0x0.b00, rs^`
    /// that ORs `rs` in (an integer test takes it as its third source).
    Add(usize, u64),
    /// The reference's word at this position, rewritten: a branch offset
    /// over the cap's words, a register the counter's moved, the pre-header
    /// word whose `.reconverge` the counter's start takes, the integer head
    /// test whose third source is `rs^` in place of `0x0`.
    Fix(usize, u64),
}

/// Region `r` with the cap's `edits` applied ([`CapEdit`]). An added word
/// must be one of the cap's forms.
///
/// Both compile paths keep the same counter (the old walks'
/// `walk_kept_loop`, the shader NIR path's snir/loop_cap.rs), so the edits
/// apply to a program of either.
fn capped(mut r: Region, edits: &[CapEdit]) -> Region {
    for &e in edits {
        match e {
            CapEdit::Add(at, w) => {
                let t = text(w);
                /* the pre-header's limit: LOOP_CAP, or a counted loop's own
                 * count of head entries (`loop_cap_limit`) */
                let cap = (t.starts_with("IADD_IMM.i32.reconverge ") && t.contains(", 0x0, #0x"))
                    || (t.starts_with("IADD_IMM.i32 ") && t.ends_with("^, #0xFFFFFFFF"))
                    || (t.starts_with("ICMP_OR.s32.lt.m1 ") && t.ends_with(", 0x0, 0x0"))
                    || (t.starts_with("LSHIFT_OR.i32 ") && t.contains(", 0x0.b00, "));
                assert!(cap, "{e:?}: `{t}` is not a word of the loop cap");
                r.words.insert(at, w);
            }
            CapEdit::Fix(at, w) => {
                assert_ne!(r.words[at], w, "{e:?}: the reference already has the word");
                r.words[at] = w;
            }
        }
    }
    r
}

/// The viewport sysvals of a shim draw (`panfrost_upload_viewport_*_sysval`,
/// pan_cmdstream.c:989-1010), as fp32 bits.
#[derive(Clone, Copy)]
pub(super) struct Viewport {
    scale: [u32; 3],
    offset: [u32; 3],
}

/// gl_ref.py's default draw: a 64x64 framebuffer, the whole of it as the
/// viewport and the depth range 0,1, so the scale and offset are (32, 32,
/// 0.5) both (the trace's words read 0x42000000 and 0x3f000000). This
/// viewport cannot tell scale from offset, or x from y: [`VIEWPORT_96X64`]
/// can.
const VIEWPORT_64X64: Viewport =
    Viewport { scale: [0x4200_0000, 0x4200_0000, 0x3f00_0000], offset: [0x4200_0000, 0x4200_0000, 0x3f00_0000] };

/// triangle_sample_96x64.expect.json's draw (`--size 96x64 --viewport
/// 8,4,80,56 --depth-range 0.25,0.75`): scale (40, 28, 0.25), offset (48,
/// 32, 0.5), six distinct words.
const VIEWPORT_96X64: Viewport =
    Viewport { scale: [0x4220_0000, 0x41e0_0000, 0x3e80_0000], offset: [0x4240_0000, 0x4200_0000, 0x3f00_0000] };

/// The value of each FAU word in a shim draw with viewport `vp`, the blend
/// constants 0, padded with a zero word to whole 64-bit slots as the trace
/// prints them.
fn fau_values(f: &[FauWord], vp: Viewport, uv: &dyn Fn(u16) -> u32) -> Vec<u32> {
    use super::bir::Sysval;
    let mut v: Vec<u32> = f
        .iter()
        .map(|w| match *w {
            FauWord::Sysval(Sysval::ViewportScale, c) => vp.scale[c as usize],
            FauWord::Sysval(Sysval::ViewportOffset, c) => vp.offset[c as usize],
            FauWord::BlendConstant(_) => 0,
            FauWord::Constant(c) => c,
            FauWord::Uniform { dword } => uv(dword),
            FauWord::UniformHalves { lo, hi } => {
                let h = |d: Option<u16>| d.map_or(0, |d| crate::mali::frame::f32_to_f16(uv(d)) as u32);
                h(Some(lo)) | h(hi) << 16
            }
            /* gl_ref.py draws into a pbuffer, which Mesa does not flip, and
             * its viewport is the whole target (the offset's y its middle) */
            FauWord::FbWposYTransform(c) => {
                let height = (2.0 * f32::from_bits(vp.offset[1])) as u32;
                crate::mali::frame::fb_wpos_y_transform(false, height, usize::from(c)).to_bits()
            }
        })
        .collect();
    if v.len() % 2 == 1 {
        v.push(0);
    }
    v
}

fn assert_facts(name: &str, r: &Region, wrc: u8, preload: u64, fau: &[FauWord], vp: Viewport, uv: &dyn Fn(u16) -> u32) {
    assert_eq!(wrc, r.work_reg_count, "{name}: work_reg_count");
    assert_eq!(preload, r.preload, "{name}: preload");
    assert_eq!(Some(fau_values(fau, vp, uv)), r.fau, "{name}: FAU words");
}

/// The uniforms a program declares, in gl_ref.py's `uniforms()` order: the
/// vertex shader's, then the fragment shader's not already declared.
fn uniform_names(vs: &str, fs: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for text in [vs, fs] {
        let mut t = String::new();
        let mut rest = text;
        while let Some(a) = rest.find("/*") {
            t.push_str(&rest[..a]);
            rest = rest[a..].find("*/").map_or("", |b| &rest[a + b + 2..]);
        }
        t.push_str(rest);
        /* the preprocessor's lines and `//` comments are no declaration
         * (femtovg's `#define`s before its `uniform vec2 viewSize`) */
        let t: String = t
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .map(|l| l.split("//").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n");
        for stmt in t.split([';', '{', '}']) {
            let w: Vec<&str> = stmt.split_whitespace().collect();
            if w.first() != Some(&"uniform") {
                continue;
            }
            /* `uniform [precision] type a, b, ...`: each declarator in
             * order (gl_test case 192's `uniform float u_x, u_q, u_a, u_b`) */
            let skip = if matches!(w.get(1), Some(&("lowp" | "mediump" | "highp"))) { 3 } else { 2 };
            let names = w.get(skip..).unwrap_or(&[]).join(" ");
            for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                let name = name.to_string();
                if !out.contains(&name) {
                    out.push(name);
                }
            }
        }
    }
    out
}

/// The value gl_ref.py's `--uniform-values` gave the uniform dword `d` of
/// a stage (component c of uniform k: 16 (k + 1) + c), as fp32 bits. An
/// array (`uniform vec4 u_p[64]`) gets none: gl_ref.py asks for the
/// location of its declarator, `u_p[64]`, one past its last element, which
/// is -1, so every word of it stays 0 (varyconst_150_a.expect.json).
fn uniform_value(names: &[String], rows: &[(String, u16, u16)], d: u16) -> u32 {
    let (name, first, _) = rows.iter().find(|r| d >= r.1 && d < r.1 + r.2).expect("a uniform row holds the dword");
    if names.iter().any(|n| n.strip_prefix(name.as_str()).is_some_and(|t| t.starts_with('['))) {
        return 0;
    }
    let k = names.iter().position(|n| n == name).expect("the uniform is declared");
    (16.0 * (k as f32 + 1.0) + (d - first) as f32).to_bits()
}

/// One program pair against an expect.json (26.2.1) of gl_ref.py's default
/// draw, linked as the product links it ([`compile_linked`]).
fn check_program(vs: &str, fs: &str, json: &str) -> (Stage, Stage) {
    check_program_in(vs, fs, json, VIEWPORT_64X64)
}

/// [`check_program`] against a draw of viewport `vp`.
fn check_program_in(vs: &str, fs: &str, json: &str, vp: Viewport) -> (Stage, Stage) {
    let (v, f) = compile_linked(vs, fs);
    check_vs_stage(&v, vs, fs, json, vp);
    check_fs_stage(&f, vs, fs, json, vp);
    (v, f)
}

/// The fragment program `f` (of `fs`, in a program with `vs`) against an
/// expect.json: its words, facts and padding.
fn check_fs_stage(f: &Stage, vs: &str, fs: &str, json: &str, vp: Viewport) {
    check_fs_stage_capped(f, vs, fs, json, vp, &[]);
}

/// [`check_fs_stage`] against the reference with the kept-loop cap's
/// `edits` applied ([`capped`]).
fn check_fs_stage_capped(f: &Stage, vs: &str, fs: &str, json: &str, vp: Viewport, edits: &[CapEdit]) {
    let names = uniform_names(vs, fs);
    check_fs_stage_with(f, json, vp, edits, &|d| uniform_value(&names, &f.uniforms, d));
}

/// [`check_fs_stage_capped`] with the uniform words of the reference's
/// draw given by `uv` (a dword of the stage's uniforms to its fp32 bits).
fn check_fs_stage_with(f: &Stage, json: &str, vp: Viewport, edits: &[CapEdit], uv: &dyn Fn(u16) -> u32) {
    let rf = capped(region(json, "fs.fragment").expect("fs.fragment"), edits);
    assert_words("fs.fragment", &trim(&f.code), &rf.words);
    assert_facts("fs.fragment", &rf, f.info.work_reg_count, f.info.preload, &f.info.fau, vp, uv);
    /* the padding: up to the next 128 bytes past 16 more */
    assert_eq!(f.code.len(), padded_words(rf.words.len()));
}

/// The vertex stage of a program pair, linked as the product links it
/// ([`compile_linked`]), against an expect.json: both IDVS programs, their
/// facts and the secondary offset (`fs` names the uniforms gl_ref.py set).
fn check_vs_in(vs: &str, fs: &str, json: &str, vp: Viewport) -> Stage {
    let (v, _) = compile_linked(vs, fs);
    check_vs_stage(&v, vs, fs, json, vp);
    v
}

/// [`check_vs_in`] of the compiled vertex stage `v`.
fn check_vs_stage(v: &Stage, vs: &str, fs: &str, json: &str, vp: Viewport) {
    let names = uniform_names(vs, fs);
    check_vs_stage_with(v, json, vp, &|d| uniform_value(&names, &v.uniforms, d));
}

/// [`check_vs_stage`] with the uniform words of the reference's draw given
/// by `uv_v`.
fn check_vs_stage_with(v: &Stage, json: &str, vp: Viewport, uv_v: &dyn Fn(u16) -> u32) {
    let (ran_at, pos) = vs_ran(v, json);
    let var = vs_regions(v).1;
    let rp = region(json, "vs.position").expect("vs.position");
    assert_words("vs.position", &pos, &rp.words);
    assert_facts("vs.position", &rp, v.info.work_reg_count, v.info.preload, &v.info.fau, vp, uv_v);
    match region(json, "vs.varying") {
        Some(rv) => {
            assert_words("vs.varying", &var, &rv.words);
            let sec = v.info.secondary.expect("a varying program");
            assert_facts("vs.varying", &rv, sec.work_reg_count, sec.preload, &v.info.fau, vp, uv_v);
            assert_eq!(Some(sec.offset - ran_at), secondary_offset(json), "secondary_offset");
        }
        None => {
            assert!(var.is_empty() && v.info.secondary.is_none(), "no varying program in the reference");
            assert_eq!(secondary_offset(json), None);
        }
    }
    assert_eq!(
        v.code.len(),
        vs_positions(v).iter().map(|(_, words)| padded_words(words.len())).sum::<usize>()
            + if var.is_empty() { 0 } else { padded_words(var.len()) }
    );
}

/// [`check_vs_stage_with`] of a vertex shader whose varying program holds
/// a kept loop: its words Mesa's with the kept-loop cap's `edits`
/// ([`CapEdit`], [`capped`]), the facts the reference's.
fn check_vs_stage_capped(v: &Stage, json: &str, vp: Viewport, edits: &[CapEdit], uv_v: &dyn Fn(u16) -> u32) {
    let (ran_at, pos) = vs_ran(v, json);
    let var = vs_regions(v).1;
    let rp = region(json, "vs.position").expect("vs.position");
    assert_words("vs.position", &pos, &rp.words);
    assert_facts("vs.position", &rp, v.info.work_reg_count, v.info.preload, &v.info.fau, vp, uv_v);
    let rv = capped(region(json, "vs.varying").expect("vs.varying"), edits);
    assert_words("vs.varying", &var, &rv.words);
    let sec = v.info.secondary.expect("a varying program");
    assert_facts("vs.varying", &rv, sec.work_reg_count, sec.preload, &v.info.fau, vp, uv_v);
    /* the position program is Mesa's: the varying one starts where it does */
    assert_eq!(Some(sec.offset - ran_at), secondary_offset(json), "secondary_offset");
}

/// A program pair as the product links it: the program's two stages
/// through the back end's entry points in the GL core's order
/// ([`link_stages`], [`link_records`]). Panics when the route refuses it.
fn compile_linked(vs: &str, fs: &str) -> (Stage, Stage) {
    match link_stages(vs, fs) {
        Ok(p) => p,
        Err(r) => panic!("the pair does not link through the entry points: {r:?}"),
    }
}

/// [`compile_linked`], a refusal returned, not a panic.
fn try_compile_linked(vs: &str, fs: &str) -> Result<(Stage, Stage), Refused> {
    link_stages(vs, fs)
}

/// The vertex shader's location of the varying at the fragment shader's
/// location `loc`: the stages number their own declarations, the link pairs
/// them by name (link.rs `pair`).
fn vertex_location(vs: &str, fs: &str, loc: u8) -> Option<u8> {
    store::with_scratch(|s| {
        let f = super::lower_source(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], s).ok()?;
        let v = super::lower_source(SHC_STAGE_VERTEX, vs.as_bytes(), &[], s).ok()?;
        let (name, _) = super::varying_decl(f.module.inputs, |io| io.location == loc)?;
        super::varying_decl(v.module.outputs, |io| io.name == name).map(|(_, l)| l)
    })
    .expect("the scratch arena is free")
}

/// [`compile_linked`] checked against an expect.json, every region, and
/// each fragment read at the offset of the vertex output of its name (the
/// link's rule).
fn check_linked(vs: &str, fs: &str, json: &str) -> (Stage, Stage) {
    check_linked_capped(vs, fs, json, &[])
}

/// [`check_linked`] with the kept-loop cap's `edits` applied to the
/// fragment program's reference ([`capped`]).
fn check_linked_capped(vs: &str, fs: &str, json: &str, edits: &[CapEdit]) -> (Stage, Stage) {
    let (v, f) = compile_linked(vs, fs);
    check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
    check_fs_stage_capped(&f, vs, fs, json, VIEWPORT_64X64, edits);
    /* each record names a varying by its own stage's location, on either
     * path (the shader NIR path's from its one layout, snir/product.rs
     * `slot_varying`) */
    for s in &f.info.varyings {
        let at = s.varying.map(|loc| vertex_location(vs, fs, loc).expect("a vertex output of the read's name"));
        assert!(
            v.info.varyings.iter().any(|x| x.varying == at && x.offset == s.offset && x.mask == s.mask),
            "{s:?} (vertex location {at:?}) in {:?}",
            v.info.varyings
        );
    }
    (v, f)
}

/* ---- the byte reference --------------------------------------------- */

#[test]
fn tri_is_byte_equal_to_mesa_26_2_1() {
    let (v, f) = check_program(TRI_VS, TRI_FS, TRI_26);
    use super::bir::Sysval::{ViewportOffset as O, ViewportScale as S};
    /* pan_shc-out/tri.json names the words */
    assert_eq!(
        v.info.fau,
        [
            FauWord::Sysval(S, 0),
            FauWord::Sysval(O, 0),
            FauWord::Sysval(S, 1),
            FauWord::Sysval(O, 1),
            FauWord::Sysval(O, 2),
            FauWord::Constant(4),
            FauWord::Constant(8),
            FauWord::Constant(12),
        ]
    );
    assert_eq!(
        f.info.fau,
        [
            FauWord::BlendConstant(0),
            FauWord::BlendConstant(1),
            FauWord::BlendConstant(2),
            FauWord::BlendConstant(3),
            FauWord::Constant(0x3c00),
        ]
    );
    assert_eq!(v.info.attributes, [(0, 0)]);
    assert_eq!(
        v.info.varyings,
        [VaryingSlot { varying: None, comps: 4, section: Section::Position, offset: 0, mask: 0xf }]
    );
    assert!(f.info.varyings.is_empty() && f.info.colour_f16);
}

#[test]
fn tri_varying_is_byte_equal_to_mesa_26_2_1() {
    let (v, f) = check_program(TV_VS, TV_FS, TV_26);
    /* pan_shc-out/tri_varying.json: col at location 1 is attribute record
     * 1; the layout's generic slot VAR0 has 3 components at offset 0 */
    assert_eq!(v.info.attributes, [(0, 0), (1, 1)]);
    assert_eq!(
        v.info.varyings,
        [
            VaryingSlot { varying: None, comps: 4, section: Section::Position, offset: 0, mask: 0xf },
            VaryingSlot { varying: Some(0), comps: 3, section: Section::Generic, offset: 0, mask: 0x7 },
        ]
    );
    assert_eq!(
        f.info.varyings,
        [VaryingSlot { varying: Some(0), comps: 3, section: Section::Generic, offset: 0, mask: 0x7 }]
    );
    assert_eq!(f.info.fau.last(), Some(&FauWord::Constant(0x3c00_3c00)));
}

/// gl_test case 209 varyorder (#33): one vertex shader, its fragment
/// shader declaring the varyings in the vertex order and in the reverse
/// one. Mesa's link gives the fragment shader the vertex shader's layout,
/// so both pairs are one program, byte for byte (the shim drew each twice,
/// 0dce654a8:tools/mali/board-ref/2026-10-23-varying-order/shim/: the four extracts
/// equal but for the trace's name). The reverse one is ours through the
/// back end's own compile and link (link.rs `VaryingOrder`); compiled alone
/// it is in its own order and is not Mesa's.
#[test]
fn a_pair_in_another_order_is_byte_equal_to_mesa_26_2_1() {
    const VS: &str = include_str!("../../../../tools/mali/testdata/varyorder.vert");
    const FWD: &str = include_str!("../../../../tools/mali/testdata/varyorder.frag");
    const REV: &str = include_str!("../../../../tools/mali/testdata/varyorder_rev.frag");
    const JSON: &str = include_str!("../../../../tools/mali/testdata/varyorder_rev.expect.json");
    /* the shader NIR path (feature `mali-shader-nir`) takes both pairs
     * whole, its one varying layout in both stages: Mesa's words */
    if cfg!(mali_snir) {
        check_program(VS, FWD, JSON);
        check_linked(VS, REV, JSON);
    }
    /* the old path's link of the other order (link.rs `VaryingOrder`) */
    let _old = OldPathAlone::hold();
    /* the vertex shader's order: the stage alone is Mesa's */
    check_program(VS, FWD, JSON);
    let (v, f) = compile_linked(VS, REV);
    let alone = compile_alone(SHC_STAGE_FRAGMENT, REV).expect("compiles alone");
    let rf = region(JSON, "fs.fragment").expect("fs.fragment");
    assert_words("fs.fragment", &trim(&f.code), &rf.words);
    assert_facts("fs.fragment", &rf, f.info.work_reg_count, f.info.preload, &f.info.fau, VIEWPORT_64X64, &|_| 0);
    assert_eq!(f.code.len(), padded_words(rf.words.len()));
    assert_ne!(trim(&alone.code), rf.words, "compiled alone, its own order");
    let generic = |s: &Stage, loc: u8| {
        s.info.varyings.iter().find(|x| x.section == Section::Generic && x.varying == Some(loc)).map(|x| x.offset)
    };
    /* v_b, v_uv, v_a: the fragment locations 0, 1, 2 at the vertex locations 2, 1, 0's offsets */
    for (fl, vl) in [(0, 2), (1, 1), (2, 0)] {
        assert_eq!(generic(&f, fl), generic(&v, vl), "fragment location {fl}");
    }
    /* the board's Mesa 25.0.7 drew both orders with one program
     * (board-25.0.7/varyorder.expect.json, its first draw; the second
     * draw's three regions are the same words,
     * 0dce654a8:tools/mali/board-ref/2026-10-23-varying-order/README.md): ours
     * differs from it by causes the_board_s_25_0_7_programs_differ_by_the_
     * four_named_causes names, pinned by count and digest. The VS stores
     * (one STORE per output in 25.0.7, per word with SHADDX in 26.2.1:
     * 22 of 24/14 and 41 of 41/11); in the FS the colour's conversion
     * (V2F32_TO_V2F16 against FADD.f32 `.h0`, four words) and ATEST's place
     * (after the two MKVEC in 25.0.7, reading r1.h1), 7 of 17/17. The three
     * loads, whose offsets are what the order decides, are equal. */
    const BOARD: &str = include_str!("../../../../tools/mali/testdata/board-25.0.7/varyorder.expect.json");
    let (pos, var) = vs_regions(&v);
    let pin = [
        ("vs.position", pos, 22usize, "fbe547972810"),
        ("vs.varying", var, 41, "54d6d9047f31"),
        ("fs.fragment", trim(&f.code), 7, "a687d07593bb"),
    ];
    for (reg, ours, n, d) in pin {
        let board = region(BOARD, reg).expect("the board region");
        assert_eq!(digest(&ours, &board.words), (n, d.to_string()), "{reg}");
    }
    let board_fs = region(BOARD, "fs.fragment").expect("the board region");
    assert_eq!((f.info.work_reg_count, f.info.preload), (board_fs.work_reg_count, board_fs.preload));
    assert_eq!(trim(&f.code)[..3], board_fs.words[..3], "the three loads");
}

/// The triangle sample's vertex FAU, by name (the value check of a 64x64
/// draw cannot tell scale from offset or x from y; the 96x64 draw below
/// can): scale.x, offset.x, scale.y, offset.y paired by their FMAs, then
/// scale.z/offset.z, the clamp of 1/w and the store offsets.
fn assert_sample_vs_fau(fau: &[FauWord]) {
    use super::bir::Sysval::{ViewportOffset as O, ViewportScale as S};
    assert_eq!(
        fau,
        [
            FauWord::Sysval(S, 0),
            FauWord::Sysval(O, 0),
            FauWord::Sysval(S, 1),
            FauWord::Sysval(O, 1),
            FauWord::Sysval(S, 2),
            FauWord::Sysval(O, 2),
            FauWord::Constant(0xc700_0000),
            FauWord::Constant(0x4700_0000),
            FauWord::Constant(4),
            FauWord::Constant(8),
            FauWord::Constant(12),
        ]
    );
}

#[test]
fn the_triangle_sample_is_byte_equal_to_mesa_26_2_1() {
    let (v, _) = check_program(SAMPLE_VS, SAMPLE_FS, SAMPLE_26);
    assert_sample_vs_fau(&v.info.fau);
}

/// The same program drawn with a 96x64 framebuffer, viewport 8,4,80,56 and
/// depth range 0.25,0.75 (`drm_shim_ref.sh run ... --size 96x64 --viewport
/// 8,4,80,56 --depth-range 0.25,0.75`): the bytes are the 64x64 draw's,
/// and every sysval word has its own value, so a word that names the wrong
/// sysval or component fails the value check.
#[test]
fn the_triangle_sample_s_fau_words_are_named_by_a_draw_that_tells_them_apart() {
    let vp = VIEWPORT_96X64;
    let words = [vp.scale[0], vp.offset[0], vp.scale[1], vp.offset[1], vp.scale[2], vp.offset[2]];
    for (i, a) in words.iter().enumerate() {
        assert!(!words[i + 1..].contains(a), "the draw's sysval words are distinct");
    }
    let (v, _) = check_program_in(SAMPLE_VS, SAMPLE_FS, SAMPLE_96X64, vp);
    assert_sample_vs_fau(&v.info.fau);
    let rp = region(SAMPLE_96X64, "vs.position").expect("vs.position");
    assert_eq!(rp.fau.as_deref().map(|f| &f[..6]), Some(&words[..]), "the trace's six sysval words");
}

/// The population of the selector: every combination its code admits
/// (select.rs `plan_vs`: the position Xy01 or Whole, times no varying or a
/// varying of 1 to 4 components copying another attribute or, at the
/// position's own size, the position's attribute; the fragment side: the pairs
/// (Cc, Cc) with no varying, (Vc, Cc) for a float, (Vv, Cc) for a vec2,
/// (Vv, Vc) for a vec3, (Vv, Vv) for a vec4, since every lane of the
/// varying is read in place; the alpha is a constant unless the varying is
/// a vec4; a trailing `return` in either stage, and an unread varying in
/// the fragment shader). Each pair below was drawn once on the shim
/// (`drm_shim_ref.sh run`, Mesa 26.2.1, then `pan_ref_diff.py extract
/// --draw`); with tri, tri_varying and the triangle sample above it covers
/// every combination. A combination the code admits and no case here
/// draws is the class that reaches a board: add its case before taking it.
const POPULATION: [(&str, &str, &str, &str); 10] = [
    (
        "sel_return",
        include_str!("../../../../tools/mali/testdata/sel_return.vert"),
        include_str!("../../../../tools/mali/testdata/sel_return.frag"),
        include_str!("../../../../tools/mali/testdata/sel_return.expect.json"),
    ),
    (
        "sel_xy01_vec2_same",
        include_str!("../../../../tools/mali/testdata/sel_xy01_vec2_same.vert"),
        include_str!("../../../../tools/mali/testdata/sel_xy01_vec2_same.frag"),
        include_str!("../../../../tools/mali/testdata/sel_xy01_vec2_same.expect.json"),
    ),
    (
        "sel_xy01_vec2_other",
        include_str!("../../../../tools/mali/testdata/sel_xy01_vec2_other.vert"),
        include_str!("../../../../tools/mali/testdata/sel_xy01_vec2_other.frag"),
        include_str!("../../../../tools/mali/testdata/sel_xy01_vec2_other.expect.json"),
    ),
    (
        "sel_xy01_float",
        include_str!("../../../../tools/mali/testdata/sel_xy01_float.vert"),
        include_str!("../../../../tools/mali/testdata/sel_xy01_float.frag"),
        include_str!("../../../../tools/mali/testdata/sel_xy01_float.expect.json"),
    ),
    (
        "sel_xy01_vec4",
        include_str!("../../../../tools/mali/testdata/sel_xy01_vec4.vert"),
        include_str!("../../../../tools/mali/testdata/sel_xy01_vec4.frag"),
        include_str!("../../../../tools/mali/testdata/sel_xy01_vec4.expect.json"),
    ),
    (
        "sel_whole_none",
        include_str!("../../../../tools/mali/testdata/sel_whole_none.vert"),
        include_str!("../../../../tools/mali/testdata/sel_whole_none.frag"),
        include_str!("../../../../tools/mali/testdata/sel_whole_none.expect.json"),
    ),
    (
        "sel_whole_float",
        include_str!("../../../../tools/mali/testdata/sel_whole_float.vert"),
        include_str!("../../../../tools/mali/testdata/sel_whole_float.frag"),
        include_str!("../../../../tools/mali/testdata/sel_whole_float.expect.json"),
    ),
    (
        "sel_whole_vec2",
        include_str!("../../../../tools/mali/testdata/sel_whole_vec2.vert"),
        include_str!("../../../../tools/mali/testdata/sel_whole_vec2.frag"),
        include_str!("../../../../tools/mali/testdata/sel_whole_vec2.expect.json"),
    ),
    (
        "sel_whole_vec3_loc1",
        include_str!("../../../../tools/mali/testdata/sel_whole_vec3_loc1.vert"),
        include_str!("../../../../tools/mali/testdata/sel_whole_vec3_loc1.frag"),
        include_str!("../../../../tools/mali/testdata/sel_whole_vec3_loc1.expect.json"),
    ),
    (
        "sel_whole_vec4_same",
        include_str!("../../../../tools/mali/testdata/sel_whole_vec4_same.vert"),
        include_str!("../../../../tools/mali/testdata/sel_whole_vec4_same.frag"),
        include_str!("../../../../tools/mali/testdata/sel_whole_vec4_same.expect.json"),
    ),
];

#[test]
fn the_selector_s_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in POPULATION {
        if let Err(e) = std::panic::catch_unwind(|| check_program(vs, fs, json)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_default();
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), POPULATION.len(), failed.join("\n"));
}

/* ---- the board (Mesa 25.0.7) ---------------------------------------- */

/// pan_ref_diff.py's `word_digest` over the differing positions.
fn digest(ours: &[u64], theirs: &[u64]) -> (usize, String) {
    let mut s = String::new();
    let mut n = 0;
    for i in 0..ours.len().max(theirs.len()) {
        let (o, t) = (ours.get(i), theirs.get(i));
        if o == t {
            continue;
        }
        n += 1;
        let f = |w: Option<&u64>| w.map_or("(none)".to_string(), |w| format!("{w:016x}"));
        let _ = writeln!(s, "{i} {} {}", f(o), f(t));
    }
    let d = crate::shaderc::sha256::sha256(s.as_bytes());
    let hex: String = d.iter().map(|b| format!("{b:02x}")).collect();
    (n, hex[..12].to_string())
}

/// Against the board's 25.0.7 programs, exactly the four named
/// differences (README-pan_shc.md, "Results"; the counts and digests are
/// the ones it prints for pan_shc, whose programs these are):
///
/// * the VS stores: one STORE.i128/.i96 in 25.0.7, per-word STORE.i32 with
///   SHADDX addresses in 26.2.1 (vs.position 16 of 19/7, vs.varying 11 of
///   11/3), which also moves the varying program to offset 256;
/// * the constants in the FAU (tri's FS `MOV u2.w0` for 0x3c00 against
///   `IADD_IMM`; the store offsets 4, 8, 12 as FAU words);
/// * ATEST's alpha (tri's FS: the fp32 constant 1.0 against the packed
///   half), with the previous cause 3 of 7/7;
/// * the mediump varying load (tri_varying's FS: LD_VAR f32 and a separate
///   conversion against LD_VAR f16), 8 of 8/6.
#[test]
fn the_board_s_25_0_7_programs_differ_by_the_four_named_causes() {
    let pin = [
        ("tri vs.position", TRI_VS, TRI_25, "vs.position", 16, "41ef03dff988"),
        ("tri fs.fragment", TRI_FS, TRI_25, "fs.fragment", 3, "8eb3c005a976"),
        ("tri_varying vs.position", TV_VS, TV_25, "vs.position", 16, "41ef03dff988"),
        ("tri_varying vs.varying", TV_VS, TV_25, "vs.varying", 11, "ec221f7f002c"),
        ("tri_varying fs.fragment", TV_FS, TV_25, "fs.fragment", 8, "a2e324f5d090"),
    ];
    for (name, src, json, reg, n, d) in pin {
        let stage = if reg.starts_with("vs") { SHC_STAGE_VERTEX } else { SHC_STAGE_FRAGMENT };
        let s = compile_alone(stage, src).expect("compiles");
        let ours = match reg {
            "vs.position" => vs_regions(&s).0,
            "vs.varying" => vs_regions(&s).1,
            _ => trim(&s.code),
        };
        let board = region(json, reg).expect("the board region").words;
        assert_eq!(digest(&ours, &board), (n, d.to_string()), "{name}");
        /* the facts the four causes leave alone */
        let r = region(json, reg).unwrap();
        assert_eq!((s.info.work_reg_count, s.info.preload), (r.work_reg_count, r.preload), "{name}");
    }
    let v = compile_alone(SHC_STAGE_VERTEX, TV_VS).unwrap();
    assert_eq!((v.info.secondary.unwrap().offset, secondary_offset(TV_25)), (256, Some(128)));
}

/* ---- the population ------------------------------------------------- */

/// The ISA ops the back end emits, derived from the corpus's programs:
/// a new op (or one gone) changes the count and fails here until the pin
/// is re-derived.
#[test]
fn the_ops_the_generator_uses_are_pinned() {
    let mut ops = std::collections::BTreeSet::new();
    let mut words = 0;
    for (st, src) in [
        (SHC_STAGE_VERTEX, TRI_VS),
        (SHC_STAGE_FRAGMENT, TRI_FS),
        (SHC_STAGE_VERTEX, TV_VS),
        (SHC_STAGE_FRAGMENT, TV_FS),
        (SHC_STAGE_VERTEX, SAMPLE_VS),
        (SHC_STAGE_FRAGMENT, SAMPLE_FS),
    ] {
        let s = compile_alone(st, src).unwrap();
        for &w in s.code.iter().filter(|w| **w != 0) {
            ops.insert(isa::decode(w).expect("our word decodes").op.info().mnemonic);
            words += 1;
        }
    }
    assert_eq!(words, 19 + 7 + 19 + 11 + 8 + 24 + 15 + 7, "the corpus's instructions");
    assert_eq!(ops.len(), 18, "{ops:?}");
}

/// The ISA ops the uniform population adds to the corpus's, derived from
/// its programs: FADD_IMM and FMA.v2f16 (FADD.f32 the corpus has), pinned
/// by name, so a new op fails here until a reference has it.
#[test]
fn the_ops_the_uniform_population_adds_are_pinned() {
    let mut ops = std::collections::BTreeSet::new();
    for (_, vs, fs, _) in UNIFORM_POPULATION {
        for (st, src) in [(SHC_STAGE_VERTEX, vs), (SHC_STAGE_FRAGMENT, fs)] {
            for &w in compile_alone(st, src).unwrap().code.iter().filter(|w| **w != 0) {
                ops.insert(isa::decode(w).expect("our word decodes").op.info().mnemonic);
            }
        }
    }
    let mut corpus = std::collections::BTreeSet::new();
    for (st, src) in [(SHC_STAGE_VERTEX, TRI_VS), (SHC_STAGE_FRAGMENT, TRI_FS), (SHC_STAGE_VERTEX, TV_VS)]
        .into_iter()
        .chain([(SHC_STAGE_FRAGMENT, TV_FS), (SHC_STAGE_VERTEX, SAMPLE_VS), (SHC_STAGE_FRAGMENT, SAMPLE_FS)])
    {
        for &w in compile_alone(st, src).unwrap().code.iter().filter(|w| **w != 0) {
            corpus.insert(isa::decode(w).expect("our word decodes").op.info().mnemonic);
        }
    }
    let new: Vec<_> = ops.difference(&corpus).collect();
    assert_eq!(new, [&"FADD_IMM.f32", &"FMA.v2f16"], "{ops:?}");
}

/* ---- the gaps ------------------------------------------------------- */

/// The refusal of a shader that is refused by construction: an injected
/// refusal ([`InjectedRefusals`]) or a table's limit. A shape that is
/// refused only because no lowering takes it yet is
/// [`refused_or_compiles`]'s.
fn gap(stage: u32, src: &str) -> MaliError {
    match compile_alone(stage, src) {
        Err(CompileError::BackEnd(codegen::BackEndError::Mali(e))) => e,
        Err(e) => panic!("{src}: not a Mali gap: {e:?}"),
        Ok(_) => panic!("{src}: compiled"),
    }
}

/// A shape no lowering takes yet: the back end refuses it by a gap
/// ([`MaliError::GAPS`]) or compiles it, never a defect, the front end's
/// verdict or a panic. Which gap, and whether it is still one, is the
/// back end's progress, not this check's: a shape that compiles, or stops
/// at another gap, is printed. A shape with a Mesa reference is
/// [`refused_or_compared`]'s.
pub(super) fn refused_or_compiles(stage: u32, src: &str) {
    match compile_alone(stage, src) {
        Err(CompileError::BackEnd(codegen::BackEndError::Mali(e))) => {
            assert!(MaliError::GAPS.contains(&e), "{src}: refused by {e:?}, not a gap");
            println!("refused ({e:?}): {src}");
        }
        Err(e) => panic!("{src}: neither compiled nor refused by a gap: {e:?}"),
        Ok(_) => println!("compiles: {src}"),
    }
}

/// [`refused_or_compiles`] of a program through the link.
fn linked_refused_or_compiles(vs: &str, fs: &str) {
    match try_compile_linked(vs, fs) {
        Err(r) => {
            let e = MaliError::GAPS.iter().find(|e| r.is(**e));
            assert!(e.is_some(), "{fs}: linked: refused by no gap: {r:?}");
            println!("linked refused ({:?}): {fs}", e.unwrap());
        }
        Ok(_) => println!("linked compiles: {fs}"),
    }
}

/// A shape with a reference of Mesa's words that no lowering takes yet:
/// the program is refused by a gap, or it compiles, and is then compared
/// with the reference ([`check_linked`]) and the verdict printed. Never a
/// defect or a panic of the compile; whether it is refused, and whether its
/// words are Mesa's once it compiles, is the back end's progress, which the
/// change that lowers it pins in its own byte-equal test.
fn refused_or_compared(name: &str, vs: &str, fs: &str, json: &str) {
    match try_compile_linked(vs, fs) {
        Err(r) => {
            assert!(MaliError::GAPS.iter().any(|e| r.is(*e)), "{name}: linked: refused by no gap: {r:?}");
            refused_or_compiles(SHC_STAGE_VERTEX, vs);
            refused_or_compiles(SHC_STAGE_FRAGMENT, fs);
        }
        Ok(_) => match std::panic::catch_unwind(|| check_linked(vs, fs, json)) {
            Ok(_) => println!("{name}: compiles byte-equal"),
            Err(_) => println!("{name}: compiles, not byte-equal"),
        },
    }
}

/// The Mali back end's verdict on every shader source under tools/shaders
/// (`.vert` and `.frag`, recursively), one line each, sorted by path:
/// `<path>: ok`, `<path>: <the gap>`, or the front end's refusal.
fn corpus_verdict_lines() -> Vec<String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("a readable directory").flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "vert" || x == "frag") {
                out.push(p);
            }
        }
    }
    let root = std::path::Path::new(repo_root!());
    let mut files = Vec::new();
    walk(&root.join("tools/shaders"), &mut files);
    files.sort();
    let mut lines = Vec::new();
    for f in files {
        let Ok(src) = std::fs::read_to_string(&f) else { continue };
        let stage = if f.extension().is_some_and(|x| x == "vert") { SHC_STAGE_VERTEX } else { SHC_STAGE_FRAGMENT };
        let verdict = match compile_alone(stage, &src) {
            Ok(_) => "ok".to_string(),
            Err(CompileError::BackEnd(codegen::BackEndError::Mali(e))) => e.message().to_string(),
            Err(e) => format!("front end: {e:?}"),
        };
        lines.push(format!("{}: {verdict}", f.strip_prefix(root).unwrap_or(&f).display()));
    }
    lines
}

/// The corpus's verdicts only move forward: every source that
/// tools/mali/corpus-verdicts.txt lists (`<path>: ok`, the sources the back
/// end compiles) still compiles. A source refused today is not listed, so a
/// refusal that becomes `ok` passes here and is printed, and a source added
/// to tools/shaders or removed from it is not a verdict that moved.
/// `tools/mali/corpus-verdicts.sh --write` lists the sources that compile
/// now. With YAKOGL_CORPUS_PRINT set it prints every verdict (`corpus:
/// <line>`, `ok` or the refusal) and compares nothing: what the script
/// reads.
///
/// The file holds the verdicts of the build the script runs, which reports
/// ES 3.0. A `report-es2` build refuses every GLSL ES 3.00 source in the
/// front end (pp.rs `out_of_scope`), before this back end: there the test
/// wants that refusal for each source that starts `#version 300 es` and
/// compares the others with the file.
#[test]
fn the_corpus_verdicts_are_pinned() {
    let lines = corpus_verdict_lines();
    if std::env::var_os("YAKOGL_CORPUS_PRINT").is_some() {
        for l in &lines {
            println!("corpus: {l}");
        }
        return;
    }
    let path = |l: &str| l.split(": ").next().unwrap_or("").to_string();
    let root = std::path::Path::new(repo_root!());
    let es3 = |l: &&str| {
        crate::REPORT_ES2 && std::fs::read_to_string(root.join(path(l))).is_ok_and(|s| s.starts_with("#version 300 es"))
    };
    let refused: Vec<&str> = lines.iter().map(String::as_str).filter(es3).collect();
    let not_refused: Vec<_> =
        refused.iter().filter(|l| !l.contains("GLSL ES 3.00 source; this build reports OpenGL ES 2.0")).collect();
    assert!(not_refused.is_empty(), "GLSL ES 3.00 sources a report-es2 build did not refuse: {not_refused:#?}");
    assert_eq!(refused.is_empty(), !crate::REPORT_ES2, "the corpus has GLSL ES 3.00 sources");
    let listed: Vec<&str> = include_str!("../../../../tools/mali/corpus-verdicts.txt")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter(|l| !es3(l))
        .collect();
    let now: std::collections::BTreeMap<String, &str> = lines
        .iter()
        .map(String::as_str)
        .filter(|l| !es3(l))
        .map(|l| (path(l), l.split_once(": ").map_or("", |(_, v)| v)))
        .collect();
    let malformed: Vec<_> = listed.iter().filter(|l| !l.ends_with(": ok")).collect();
    assert!(malformed.is_empty(), "tools/mali/corpus-verdicts.txt lists `<path>: ok` lines only: {malformed:#?}");
    let listed_paths: std::collections::BTreeSet<String> = listed.iter().map(|l| path(l)).collect();
    /* a listed source that is still in the tree and no longer compiles */
    let back: Vec<String> = listed_paths
        .iter()
        .filter_map(|p| now.get(p).filter(|v| **v != "ok").map(|v| format!("{p}: ok -> {v}")))
        .collect();
    for (p, _) in now.iter().filter(|(p, v)| **v == "ok" && !listed_paths.contains(*p)) {
        println!("  now ok, not listed (tools/mali/corpus-verdicts.sh --write lists it): {p}");
    }
    assert!(back.is_empty(), "corpus sources that compiled and are refused now:\n{}", back.join("\n"));
}

#[test]
fn every_gap_has_its_own_message_of_the_not_lowered_class() {
    for (i, a) in MaliError::GAPS.iter().enumerate() {
        assert!(a.message().ends_with("is not lowered yet"), "{a:?}");
        assert_eq!(format!("{a:?}"), a.message());
        for b in &MaliError::GAPS[i + 1..] {
            assert_ne!(a.message(), b.message());
        }
    }
}

/// What a program both paths refuse reports: the shader NIR path's pass and
/// shape, then the old walks' refusal, each in the gap's form that
/// tools/cts/mali-deqp-tally.py reads; no other refusal takes an old one.
#[test]
fn a_shader_nir_refusal_names_its_pass_and_shape_before_the_old_path_s() {
    let nir = MaliError::ShaderNir { pass: "glsl_to_nir", shape: "a shape of the test", old: None };
    let own = "Valhall: a shape the shader NIR path refuses is not lowered yet (glsl_to_nir: a shape of the test)";
    assert_eq!(format!("{nir:?}"), own);
    let old = MaliError::ControlFlow;
    assert_eq!(format!("{:?}", nir.after(old)), format!("{own}; the old path's refusal: {}", old.message()));
    assert_eq!(MaliError::OutOfScratch.after(old), MaliError::OutOfScratch);
}

/// Why a gap cannot be reached from GLSL ES 1.00 source today, or None
/// for a gap a test below reaches. The match is exhaustive: a new gap does
/// not compile until it is put on one side.
fn unreachable_from_es100(e: MaliError) -> Option<&'static str> {
    use MaliError as E;
    match e {
        E::FragOutput => Some(
            "ES 1.00 has no fragment output but gl_FragColor and gl_FragData[0] (both FragColor(0)); the \
             front end refuses gl_FragData[n > 0] (the test pins its verdict), and a vertex shader writes none",
        ),
        E::Interpolation => Some("ES 1.00 has no interpolation qualifier: every varying is smooth"),
        E::Arch7Variant => Some(
            "an arch-7 Mali's records (mali_codegen::arch7_gpu, set at a G31's bring-up only): a variant of a \
             stage its link does not ask for; tools/mali/panfrost's tests reach the arch-7 path",
        ),
        E::ProgramVariant | E::ProgramMixed => Some(
            "the shader NIR path's program records (feature mali-shader-nir, snir/product.rs): a link's \
             refusals, not a stage's; tests/mali_shader_nir.rs reaches them",
        ),
        E::UniformType => Some(
            "every ES 1.00 uniform type a shader reads as a value has an arm in nir.rs `uniform_of` (an int or \
             ivec read as its words since plan #387 intval-vs16, vs16-2); ES 3.00's non-square matrices meet it",
        ),
        E::CompareForm => Some(
            "no raiser left: the highp `!=` of floats and ints is FCMP_OR/ICMP_OR .ne (deqp_misc_cmp_fne_hp, \
             deqp_misc_cmp_ine0_hp); a mediump `!=` refuses on its mediump arm before it",
        ),
        E::ConvertWiden => Some(
            "no test or corpus shader gives U32_TO_F32 or S32_TO_F32 a constant source (the only way a narrowed \
             source reaches them: the constant lowering's table byte or half)",
        ),
        E::TexArrayElement => Some(
            "no raiser left: a look-up of a sampler array element other than the first reads Mesa's descriptor \
             index (nir_fs::sampler_desc_index; deqp_texcoord_ta1_*, fstex_cubeno_texarrayelement_*)",
        ),
        E::IntColour => Some("ES 1.00 has no fragment output but gl_FragColor and gl_FragData, both vec4"),
        E::FauFull => Some(
            "the sysvals are at most 6 words (VS) and 4 (FS) of 128, pushed first; uniforms that do not fit are \
             loaded from the UBO (or UboFallback)",
        ),
        E::ValueTableFull => Some(
            "the values' index is a u16 (bir.rs MAX_NODES) and no table is sized by it: a program reaches the \
             front end's IR values or the scratch arena long before 65535",
        ),
        E::InstrTableFull => Some(
            "a compile's program grows its instruction table in the scratch arena (bir.rs Prog::new_in) and stops \
             only at the arena (OutOfScratch); the fixed tables are the preload and blend programs', of a few \
             instructions",
        ),
        E::Spill | E::TooManyConstants | E::BlockTableFull => None,
        E::TooManyUniforms => {
            Some("a stage's uniforms are bounded by MAX_*_UNIFORM_VECTORS, far below the record's 65,535 rows (#7106)")
        }
        E::IfForm => Some(
            "the front end makes every if condition a comparison's value or a bool value it refuses first \
             (IntValue for a constant, Arithmetic for a boolean operator, UniformType for a bool uniform)",
        ),
        E::BirLacksOp => Some(
            "only the shader NIR path (snir/, tests only) makes the form left, S32_TO_F32 of an S16_TO_S32 \
             (opt.rs small_int_to_f32); the walks select no S16_TO_S32",
        ),
        E::UniformPrecision => Some(
            "every struct member is fp32 in the block whatever its precision, an array on its path or not, its \
             mediump reads narrowed where read (plan #402 lower-vsuniarr: mod.rs, nir.rs `vs_is_member32`; the \
             old probe `s[0].b[1].b[0].x` is deqp_unif2_arr_struct_array, byte-equal); a plain float, vec, mat or \
             float/matrix array not highp is fp16 (nir.rs `fp16_uniform`), a bool or int a word whatever its \
             precision: no not-highp uniform is left without a form",
        ),
        E::IndexedLocal => Some(
            "the front end reads and writes a local at a run-time index by a select ladder over its slots or \
             lanes (lower.rs), which glsl.rs rewrites into Mesa's ilt trees; it emits no indexed LoadLocal or \
             StoreLocal, the walks' guard",
        ),
        E::BlendVariantNotLowered
        | E::AttribLocationsAtLink
        | E::ControlFlow
        | E::ControlFlowAtLink
        | E::Arithmetic
        | E::IntValue
        | E::UniformArray
        | E::UniformIndexed
        | E::FsUniform
        | E::MixedPrecision
        | E::PrecisionUnknown
        | E::UboFallback
        | E::UboRowsFull
        | E::ArithConstant
        | E::NegZeroShared
        | E::Rebalance
        | E::ConstantFold
        | E::FusedMultiplyAdd
        | E::Invariant
        | E::TexVertex
        | E::TexKind
        | E::TexCount
        | E::TexCoord
        | E::TexCoordShared
        | E::TexLanes
        | E::TexHighp
        | E::DiscardForm
        | E::LoopForm
        | E::LoopMediump
        | E::GuardMediump
        | E::LoopVertex
        | E::SpecialInput
        | E::NoPosition
        | E::PositionLane
        | E::VaryingLocation
        | E::VaryingForm
        | E::VaryingNotFromAttribute
        | E::VaryingDuplicate
        | E::FragmentTooLarge
        | E::FsOperandForm
        | E::NoColour
        | E::ColourForm
        | E::ColourPair
        | E::FsVaryingLoad
        | E::ColourZeroHalf
        | E::Fp16Inexact
        | E::TooManyLocals
        | E::TooManyValues
        | E::AlgebraicForm
        | E::MovedTooLarge
        | E::AttributeNumbering
        | E::FragCoordMediump => None,
        E::OutOfScratch | E::Defect(_) | E::ShaderNir { .. } => Some("not a gap"),
    }
}

/// The ES 1.00 sources that reach each reachable gap, one or more per gap.
fn gap_cases() -> Vec<(u32, String, MaliError)> {
    const FS: u32 = SHC_STAGE_FRAGMENT;
    const VS: u32 = SHC_STAGE_VERTEX;
    /* one past nir.rs MAX_LOCALS (512) */
    let locals: String = (0..513)
        .map(|i| format!("vec4 a{i} = {}; ", if i == 0 { "p".into() } else { format!("a{}", i - 1) }))
        .collect();
    let varyings: String = (0..17).map(|i| format!("varying float v{i}; ")).collect();
    let mut v: Vec<(u32, String, MaliError)> = [
        /* `abs`, `fract`, `sqrt`, the highp kernels and a mediump `max`
         * of two computed operands are taken; a reduction of a vec4
         * compare with a constant is not */
        (
            VS,
            "attribute vec4 p; varying vec4 v; void main(){ gl_Position = p; v = vec4(any(greaterThan(p, vec4(0.5))) ? 1.0 : 0.0); }",
            MaliError::Arithmetic,
        ),
        /* a constant times a product with a constant across a change of
         * width: GLSL's reassociate_constant moves it (glsl.rs), which is
         * not transcribed for a vector times a scalar product */
        (VS, "attribute vec2 p; attribute float q; void main(){ gl_Position = vec4(vec2(3.0) * (q * 0.75), 0.0, 1.0); }", MaliError::ArithConstant),
        /* fmul(fneg(a), fneg(b)) */
        (VS, "attribute vec2 p; attribute vec2 q; void main(){ gl_Position = vec4((-p) * (-q), 0.0, 1.0); }", MaliError::ArithConstant),
        /* the same product after a fold the back end makes late: the code
         * walk folds `d`'s lanes away, the numbering walk keeps them and
         * meets `fmul(fneg(a), fneg(b))` (nir.rs `build`) */
        (VS, "attribute vec4 p; attribute vec4 d; attribute vec4 b; varying vec4 v; void main(){ gl_Position = p; v = b + (-(d * vec4(0.0, -0.0, 0.0, 0.0))) * (-b); }", MaliError::AttributeNumbering),
        /* a varying lane only that late fold makes a lane of uniforms:
         * Mesa's link keeps it computed and smooth, ours would make it
         * flat (one it makes a constant is stored: dEQP 1405_0's shape,
         * deqp_attrnum_be_v19) */
        (VS, "attribute vec4 p; attribute vec4 d; uniform vec4 u; varying vec4 v; void main(){ gl_Position = p; v = u + d * vec4(0.0, -0.0, 0.0, 0.0); }", MaliError::AttributeNumbering),
        /* a -0.0 local two compares read (negzero_const_vector) */
        (FS, "precision highp float; varying vec2 a2; void main() { const vec2 z = vec2(-0.0); gl_FragColor = vec4(z.x == a2.x ? 1.0 : 0.25, a2.y == z.y ? 1.0 : 0.5, 0.0, 1.0); }", MaliError::NegZeroShared),
        /* (an int uniform read as a value: its words since plan #387
         * intval-vs16; a mat2 is deqp_unitype_vsmat2_highp's) */
        (VS, "uniform mat2 u[2]; void main(){ gl_Position = vec4(u[1][0], 0.0, 1.0); }", MaliError::UniformArray),
        /* a zero w beside a lane that is not constant: Mesa drops the
         * viewport clamp and stores w = +inf (a constant vector's zero w is
         * deqp_cfold2_zero_operand_rcp_inf's, clamped to 2^15) */
        (VS, "attribute vec2 p; void main(){ gl_Position = vec4(p, 0.0, 0.0); }", MaliError::ConstantFold),
        /* reflect(i, 0): the dot and its scale fold, the fma stays */
        (VS, "attribute vec4 p; void main(){ gl_Position = reflect(p, vec4(0.0)); }", MaliError::FusedMultiplyAdd),
        /* an invariant output with arithmetic compiles, beside a computed
         * non-invariant one too (exact per value, nir.rs `Nir::mark_exact`:
         * deqp_misc_invariant_position, deqp_misc2_invariant_posonly,
         * deqp_misc2_invariant_cse's vertex shader); the pragma alone:
         * refused as the specification reads it, wider than Mesa, which
         * gives the pragma to no built-in (nir.rs `build`) */
        (
            VS,
            "#pragma STDGL invariant(all)\nattribute vec4 p; void main(){ gl_Position = p * p; }",
            MaliError::Invariant,
        ),
        (VS, "attribute vec2 p; void main(){ gl_Position.xy = p; }", MaliError::PositionLane),
        (FS, "precision mediump float; uniform vec4 u; void main(){ gl_FragColor = u.yxzw; }", MaliError::FsUniform),
        /* a highp uniform's lanes paired other than in order (in order is
         * deqp_unitype_fshighp_color's) */
        (FS, "precision mediump float; uniform highp vec4 u; void main(){ gl_FragColor = u.yxzw; }", MaliError::FsUniform),
        /* an absolute value second in a sum is a place no reference draws
         * (a uniform first in a product is case 166's, unitype_166a) */
        (FS, "precision mediump float; varying vec4 v; varying vec4 w; void main(){ gl_FragColor = v + abs(w); }", MaliError::FsOperandForm),
        /* a run-time index into an array that does not start the block
         * (its byte offset would add the base), and reads of two array
         * types (several reads of one are deqp_uniarray_dyn_*_fs's) */
        (FS, "precision mediump float; uniform int i; uniform vec4 u[2]; void main(){ gl_FragColor = u[i]; }", MaliError::UniformIndexed),
        (FS, "precision mediump float; uniform vec4 u[2]; uniform vec2 w[2]; uniform int i; void main(){ gl_FragColor = u[i] + w[i].xyxy; }", MaliError::UniformIndexed),
        /* a mediump varying of a highp shader is an fp16 load; a highp
         * varying's sum in a mediump shader is fp32; a mediump local of a
         * highp shader is fp16 */
        (FS, "precision highp float; varying mediump vec4 v; void main(){ gl_FragColor = v; }", MaliError::MixedPrecision),
        (FS, "precision mediump float; varying highp vec4 a; varying highp vec4 b; void main(){ gl_FragColor = a + b; }", MaliError::MixedPrecision),
        (FS, "precision highp float; varying vec4 v; void main(){ mediump vec4 t = v; gl_FragColor = t; }", MaliError::MixedPrecision),
        /* a lowp sampler's texels of a highp shader are fp16, their
         * product too (mixed_44_hdrsample): one by two constants a pair,
         * one read at fp32 by other arithmetic, and one stored to the
         * mediump gl_FragColor have no reference */
        (FS, "precision highp float; uniform sampler2D s; varying vec2 v; void main(){ gl_FragColor = texture2D(s, v) * vec4(0.5, 0.25, 0.5, 0.5); }", MaliError::MixedPrecision),
        (FS, "precision highp float; uniform sampler2D s; varying vec2 v; void main(){ gl_FragColor = texture2D(s, v) * 0.5 + texture2D(s, v) * v.x; }", MaliError::MixedPrecision),
        (FS, "precision highp float; uniform sampler2D s; varying vec2 v; void main(){ gl_FragColor = texture2D(s, v) * 0.5; }", MaliError::MixedPrecision),
        /* the compare is lowered (vs-cmp-clamp); the `if` is not */
        (VS, "attribute vec4 p; void main(){ if (p.x > 0.0) gl_Position = p; }", MaliError::ControlFlow),
        /* a `break` behind a run-time condition: a loop Mesa keeps (an
         * unconditional one is one pass since plan #402 lower-vsloop) */
        (VS, "attribute vec4 p; void main(){ vec4 v = p; while (true) { if (v.x > 1.0) break; v = v * 0.5; } gl_Position = v; }", MaliError::LoopVertex),
        /* a mediump `if` with a look-up under it keeps its branch
         * (cflow_148_texbranch, nir_fs.rs `kept16`): one over a varying,
         * or whose look-up reads a varying, has no reference there
         * (`branch_forms`); its side's arithmetic flattened into selects
         * reaches the operand forms instead: a varying's compare selects
         * any pair (vbranch_*, tests/mali_varying_branch.rs), a
         * uniform's only uniforms (cflow_68_armselect) */
        (FS, "precision mediump float; varying vec4 v; varying vec2 uv; uniform sampler2D s; void main(){ vec4 c = v; if (v.x > 0.5) c = texture2D(s, uv); gl_FragColor = c; }", MaliError::ControlFlow),
        (FS, "precision mediump float; uniform vec4 u; varying vec4 v; void main(){ vec4 c = v; if (u.x > 0.5) c = v * v; gl_FragColor = c; }", MaliError::FsOperandForm),
        /* the intloop references no lowering takes yet, each at its own
         * gap (docs/notes/mali-loop-break.md, Part 2 status; the vertex
         * intloop_loop_nested_vs compiles since plan #494
         * fix-vsloop-tricky, tests/mali_vsloop_tricky.rs;
         * intloop_loop_nested.frag since its fix-lp3-tricky2, so
         * LoopMediump's case is a local array read by the kept loop's
         * counter, which Mesa keeps in scratch memory:
         * deqp_cflow2_kept_idx_tmparr's form) */
        (FS, "precision mediump float; uniform int n; void main(){ float a[40]; a[0] = 0.125; a[1] = 0.25; float r = 0.0; for (int i = 0; i < n; i++) r += a[i]; gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }", MaliError::LoopMediump),
        (FS, include_str!("../../../../tools/mali/testdata/intloop_contloops.frag"), MaliError::GuardMediump),
        /* an integer product compiles since plan #377's lower-intval-2
         * (the vertex stage's `IMUL.i32`); the stage's IntValue is left to
         * `%` by other than a power of two and the unsigned forms (ES 3.00,
         * `the_builtin_lowering_keeps_its_gaps`) */
        (VS, "attribute vec4 p; void main(){ }", MaliError::NoPosition),
        (VS, "attribute vec4 p; varying vec4 v; void main(){ v = p; }", MaliError::NoPosition),
        (VS, "attribute vec4 p; void main(){ gl_Position = p; gl_PointSize = 2.3; }", MaliError::Fp16Inexact),
        (VS, "attribute vec4 p; varying vec4 v; void main(){ gl_Position = p; v.xy = p.xy; }", MaliError::VaryingForm),
        /* a phi of uniforms alone (a run-time loop over a uniform bound):
         * Mesa interpolates the sum (deqp_varylink2_loop_uniform,
         * deqp_posvary_loop_phi_array: no `FMA x, 0, x`), not lowered */
        (VS, "attribute vec4 p; uniform int n; varying vec4 v; void main(){ gl_Position = p; float s = 0.0; for (int i = 0; i < n; i++) s += 1.0; v = vec4(s, 0.0, 0.0, 1.0); }", MaliError::VaryingNotFromAttribute),
        /* equal lanes of a join (a phi), which the link keeps apart; equal
         * lanes of one value (`v = p.xx`) the shader alone leaves out, as
         * its constant lanes (gm2_arithconst_3) */
        (VS, "attribute vec4 p; attribute vec4 a; attribute vec4 b; varying vec2 v; varying vec2 w; void main(){ gl_Position = p; if (p.x > 0.0) { v = a.xy; w = a.xy; } else { v = b.xy; w = b.xy; } }", MaliError::VaryingDuplicate),
        (FS, "precision mediump float; varying float f; varying vec4 v; void main(){ gl_FragColor = f + v; }", MaliError::FsOperandForm),
        /* `||` of a 16-bit compare's mask and a 32-bit integer compare's
         * (`Fs::mask_op`'s mix: no reference; the `&&` of the two is
         * lowered, deqp_intval5_mask1632) */
        (
            FS,
            "precision mediump float; varying vec4 v; void main(){ gl_FragColor = vec4(float((v.x > 0.0) || (int(v.y) < 1))); }",
            MaliError::IntValue,
        ),
        /* a lowp sampler's texels read by a mediump `max`: fp16 in Mesa,
         * and no fp16 arm but the product and the sum takes texels
         * (mali-vs-lookups.md §7) */
        (VS, "uniform sampler2D s; attribute vec4 p; varying vec4 v; void main(){ gl_Position = p; v = vec4(max(texture2DLod(s, p.xy, 0.0).x, 0.5)); }", MaliError::TexVertex),
        /* a biased look-up is lowered in a mediump shader, its bias computed
         * or constant (deqp_fmaloc_tk_rnd_bias, deqp_texbias_tk_rnd_*); a
         * highp shader's has no reference */
        (FS, "precision highp float; uniform sampler2D s; varying vec2 v; void main(){ gl_FragColor = texture2D(s, v, 1.0); }", MaliError::TexKind),
        /* a projection of a mediump shader's varying is lowered
         * (deqp_texlook_tf_proj_vec3); a highp shader's has no reference */
        (FS, "precision highp float; uniform sampler2D s; varying vec3 v; void main(){ gl_FragColor = texture2DProj(s, v); }", MaliError::TexKind),
        /* a cube at the implicit level is lowered in a mediump shader
         * (fstex_cube); a highp shader's has no reference */
        (FS, "precision highp float; uniform samplerCube s; varying vec3 v; void main(){ gl_FragColor = textureCube(s, v); }", MaliError::TexKind),
        /* a mediump computed coordinate (case 121's form) beside another
         * look-up: no reference draws it (texmore_2's two read a varying) */
        (FS, "precision mediump float; uniform sampler2D s; uniform sampler2D t; uniform vec4 u; varying vec2 v; void main(){ gl_FragColor = texture2D(s, v) + texture2D(t, vec2(u.w * 0.5)); }", MaliError::TexCount),
        /* a computed coordinate (a constant one is lowered: tex_coord_const;
         * `v * 2.0` too, the late rules' `v + v`: deqp_texcoord_rnd_2d_splat_mul,
         * `nir_fs::varying_coord_sum`; and `v.yx`, the load's two words
         * staged swapped: `nir_fs::coord_2d_raw`, fix-tex-2d-computed) */
        (FS, "precision mediump float; uniform sampler2D s; varying vec2 v; void main(){ gl_FragColor = texture2D(s, v * 3.0); }", MaliError::TexCoord),
        (FS, "precision mediump float; uniform sampler2D s; varying vec4 v; void main(){ gl_FragColor = texture2D(s, v.xy); }", MaliError::TexCoord),
        (FS, "precision mediump float; uniform sampler2D s; varying vec2 v; void main(){ gl_FragColor = vec4(texture2D(s, v).xy, v); }", MaliError::TexCoordShared),
        /* a texel pair neither in order nor swapped (`.yx` is lowered:
         * gm2_texswz_3) */
        (FS, "precision mediump float; uniform sampler2D s; varying vec2 v; void main(){ gl_FragColor = texture2D(s, v).xzyw; }", MaliError::TexLanes),
        /* a highp sampler's texels an operation of a mediump shader reads:
         * Mesa's `.32` look-up and fp32 arithmetic (stored as they are,
         * they are its 16-bit look-up: deqp_texhighp_uniform_value_sampler) */
        (FS, "precision mediump float; uniform highp sampler2D s; varying vec2 v; void main(){ gl_FragColor = texture2D(s, v) * 0.5; }", MaliError::TexHighp),
        /* the discard forms no reference draws: a highp shader's
         * unconditional one (a mediump shader's is lowered:
         * deqp_ctrlflow_disc_basic_always); in a block with another
         * statement; behind an integer compare of a computed value; a side
         * of nothing but a discard under another `if` (the GL front end
         * folds the two conditions into one `iand`) */
        (FS, "precision highp float; void main(){ discard; }", MaliError::DiscardForm),
        (FS, "precision highp float; varying vec4 v; void main(){ vec4 c = v; if (v.x < 0.5) { c = v.yyyy; discard; } gl_FragColor = c; }", MaliError::DiscardForm),
        (FS, "precision highp float; varying vec4 v; void main(){ if (int(v.x) < 2) discard; gl_FragColor = v; }", MaliError::DiscardForm),
        (FS, "precision highp float; varying vec4 v; uniform float u; void main(){ bool b = v.y < u; if (v.x < 0.5) { if (b) discard; } gl_FragColor = v; }", MaliError::DiscardForm),
        /* a loop whose break hides behind a run-time condition (femtovg's
         * filter_image: Mesa's complex_unroll); one of more than 32 passes
         * is kept as a do-while (nir_fs.rs `rotated_loop`,
         * deqp_loops3_fs_for_highp_40) */
        (FS, "precision highp float; varying vec4 v; uniform float u; void main(){ vec4 c = v; for (float i = 0.0; i < 8.0; i += 1.0) { if (i >= u) break; if (i >= v.x) break; c = c + v; } gl_FragColor = c; }", MaliError::LoopForm),
        /* gl_FragCoord's w; its lanes out of order in a mediump shader and
         * a product of the built-in itself in a highp one (both fp16 in
         * Mesa: gl_FragCoord is mediump in ES 1.00), forms no reference
         * draws */
        (FS, "precision highp float; void main(){ gl_FragColor = vec4(gl_FragCoord.zw, 0.0, 1.0); }", MaliError::SpecialInput),
        (FS, "precision mediump float; void main(){ gl_FragColor = vec4(gl_FragCoord.yx, 0.0, 1.0); }", MaliError::FragCoordMediump),
        (FS, "precision highp float; void main(){ gl_FragColor = vec4(gl_FragCoord.x * 0.5, 0.0, 0.0, 1.0); }", MaliError::FragCoordMediump),
        (FS, "precision mediump float; void main(){ }", MaliError::NoColour),
        /* 1e-6 is an fp16 subnormal: beside a lane it has no reference
         * (a word of two constants is Mesa's halves,
         * tests/mali_colour_rtne.rs) */
        (FS, "precision mediump float; varying vec4 v; void main(){ gl_FragColor = vec4(v.x, 1.0e-6, 0.0, 1.0); }", MaliError::Fp16Inexact),
        /* a colour word of two lanes of one load in two pairs is Mesa's
         * `MKVEC.v2i16` of the halves (`v.xzyw`, halfswap C1,
         * nir_fs/halfswap.rs); an operation on such lanes is not */
        (FS, "precision mediump float; varying vec4 v; void main(){ gl_FragColor = -v.yzwx; }", MaliError::ColourForm),
        /* a swapped pair as a colour word is Mesa's swapped conversion
         * (`v.yxzw`, deqp_fsopform_ho_rnd_expr89); the pair read swapped,
         * then in order, has no reference */
        (FS, "precision mediump float; varying vec4 v; void main(){ gl_FragColor = v.yxxy; }", MaliError::FsVaryingLoad),
        /* a constant then a lane as a word of a highp shader's colour
         * (`word_of`; a mediump one's is the `MKVEC`,
         * deqp_colourpair_ck_lane_highpcolour, and so is the pair as a
         * product's operand, deqp_colourpair_rnd_fs_ck_product) */
        (FS, "precision highp float; varying vec4 v; void main(){ gl_FragColor = vec4(0.5, v.y, v.z, v.w); }", MaliError::ColourPair),
        /* a sum with zeros of both signs, no identity at the link by the
         * source and no shape that tells its order (fsload_zeros.expect.json) */
        (
            FS,
            "precision mediump float; varying vec4 a; \
             void main(){ gl_FragColor = vec4(a.zx + vec2(0.0, -0.0), 0.5, 1.0); }",
            MaliError::FsVaryingLoad,
        ),
        /* a computed lane of a form `vec_tree` does not take and 0.0 (a
         * load's lane and 0.0 is the `U16_TO_U32`, sel_vc_zero, as a word
         * or an operand, deqp_mixcol_lz_scale; so is a uniform's sum,
         * deqp_colourpair_rnd_fs_uniform_tz_ck) */
        (FS, "precision mediump float; uniform sampler2D t; varying vec2 v; void main(){ gl_FragColor = vec4(texture2D(t, v).x * 0.5, 0.0, 0.0, 1.0); }", MaliError::ColourZeroHalf),
        /* the S4 rows no reference draws: `!=` on floats and on integers;
         * the clamp forms Mesa's late rules make; a negated float(bool) in
         * a product */
        (FS, "precision highp float; varying vec4 v; void main(){ float r = clamp(v.x, -1.0, 1.0); gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }", MaliError::AlgebraicForm),
        (FS, "precision highp float; varying vec4 v; void main(){ float r = -float(v.x > 0.5) * v.y; gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }", MaliError::AlgebraicForm),
        /* a chain of more than 8 operations that Mesa's link would move */
        (FS, "precision highp float; varying vec4 v; void main(){ float r = abs(((((v.x * 2.0 + 1.0) * 2.0 + 1.0) * 2.0 + 1.0) * 2.0 + 1.0) * 2.0 + 1.0); gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }", MaliError::MovedTooLarge),
    ]
    .into_iter()
    .map(|(st, src, e)| (st, src.to_string(), e))
    .collect();
    v.push((VS, format!("attribute vec4 p; void main(){{ {locals} gl_Position = a512; }}"), MaliError::TooManyLocals));
    v.push((
        VS,
        format!("attribute vec4 p; void main(){{ vec4 a = p; {} gl_Position = a; }}", "a = a; ".repeat(2400)),
        MaliError::TooManyValues,
    ));
    v.push((
        VS,
        format!("attribute vec4 p; attribute float q; {varyings} void main(){{ v16 = q; gl_Position = p; }}"),
        MaliError::VaryingLocation,
    ));
    /* more ifs than the graph holds (nir.rs MAX_IFS; three blocks each, bir.rs MAX_BLOCKS) */
    let ifs: String = (0..33).map(|i| format!("if (v.x > {i}.0) r = r * v.y; ")).collect();
    v.push((
        FS,
        format!("precision highp float; varying vec4 v; void main(){{ float r = v.z; {ifs} gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }}"),
        MaliError::BlockTableFull,
    ));
    /* as many as it holds, in one more: that one takes its entry after them */
    let ifs = "if (v.x > h) r = min(v.y, v.z); ".repeat(32);
    v.push((
        FS,
        format!("precision highp float; varying vec4 v; uniform float h; void main(){{ float r = v.z; if (v.w > h) {{ {ifs} }} gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }}"),
        MaliError::BlockTableFull,
    ));
    /* past the FAU's 128 words, a load Mesa keeps as other than whole fp32
     * words (fau.rs `keep_loads`) */
    v.push((VS, fp16_uniforms_past_the_fau(), MaliError::UboFallback));
    /* a mediump fragment shader's arrays, one block row an element, past
     * the layout's 256 rows (select.rs MAX_LAYOUT_ROWS) */
    v.push((
        FS,
        "precision mediump float; uniform vec4 a[200]; uniform vec4 b[100]; void main(){ gl_FragColor = a[199] + b[99]; }"
            .to_string(),
        MaliError::UboRowsFull,
    ));
    /* a chain GLSL rebalances with a sum do_tree_grafting grafts into it
     * (glsl.rs) */
    v.push((VS, REBALANCE_GRAFT.to_string(), MaliError::Rebalance));
    /* a mediump call's argument a full-width built-in reads that is not
     * known to vary: the front end records no class for it (lower.rs
     * `full_width_args`; docs/notes/mali-precision-frontend.md 2.2 S3) */
    v.push((
        VS,
        "attribute vec4 p; varying mediump vec4 v; void main(){ gl_Position = p; mediump float c = 0.1; \
         v = vec4(acos(c * 2.0)); }"
            .to_string(),
        MaliError::PrecisionUnknown,
    ));
    v.extend(stress_cases());
    v
}

/// Every reachable gap has its own ES 1.00 source in [`gap_cases`], and the
/// rest say why they cannot be (`unreachable_from_es100`). A new gap fails
/// here until it has a case or a reason, a case for a gap that has a reason
/// fails until the reason goes, and a case's gap is in `GAPS`. Each case's
/// source is compiled as [`refused_or_compiles`] does: refused by a gap or
/// compiled, never a defect or a panic. A case the back end lowers now, or
/// refuses at another gap, is printed: its gap wants a new case (or a
/// reason), which is the change that noticed it's to give, not a failure of
/// every other change.
#[test]
fn every_reachable_gap_is_reached_by_an_es100_source() {
    let mut reached = std::collections::BTreeSet::new();
    for (st, src, want) in gap_cases() {
        assert!(MaliError::GAPS.contains(&want), "{want:?} is not in MaliError::GAPS");
        match compile_alone(st, &src) {
            Err(CompileError::BackEnd(codegen::BackEndError::Mali(got))) if got == want => {}
            _ => {
                println!("the case of {want:?} does not reach it now:");
                refused_or_compiles(st, &src);
            }
        }
        reached.insert(want.message());
    }
    /* gaps reached through the entry points, not a source alone */
    reached.insert(a_blend_variant_is_refused_gap().message());
    reached.insert(seventeen_locations_without_the_link_s_gap().message());
    reached.insert(an_undef_control_flow_link_is_refused_gap().message());
    let reachable: Vec<_> = MaliError::GAPS.iter().filter(|e| unreachable_from_es100(**e).is_none()).collect();
    for e in &reachable {
        assert!(reached.contains(e.message()), "no case reaches {e:?}");
    }
    assert_eq!(reached.len(), reachable.len(), "a case reaches a gap classified unreachable");
}

/// The front end's verdict on gl_FragData[1] (the reason FragOutput is
/// unreachable from ES 1.00 source).
#[test]
fn gl_frag_data_past_0_is_the_front_end_s_verdict() {
    let e = compile_alone(SHC_STAGE_FRAGMENT, "precision mediump float; void main(){ gl_FragData[1] = vec4(1.0); }");
    match e {
        Err(CompileError::Rejected { msg, .. }) => {
            assert_eq!(msg, "OpenGL ES 2.0 has one draw buffer, so only gl_FragData[0] exists")
        }
        Err(e) => panic!("not the front end's verdict: {e:?}"),
        Ok(_) => panic!("gl_FragData[1] compiled"),
    }
}

/// A varying lane and 0.0 as a word of the colour is Mesa's U16_TO_U32,
/// measured: the shim's program for the pair (sel_vc_zero) has it where a
/// MKVEC.v2i16 stands for any other constant; the linked pair is the
/// shim's to the byte, and so is the vertex shader alone.
#[test]
fn a_varying_lane_paired_with_zero_is_mesa_s_u16_to_u32() {
    const VS_SRC: &str = include_str!("../../../../tools/mali/testdata/sel_vc_zero.vert");
    const FS_SRC: &str = include_str!("../../../../tools/mali/testdata/sel_vc_zero.frag");
    const JSON: &str = include_str!("../../../../tools/mali/testdata/sel_vc_zero.expect.json");
    let fs = region(JSON, "fs.fragment").expect("fs.fragment");
    let ops: Vec<_> = fs.words.iter().map(|w| isa::decode(*w).expect("decodes").op.info().mnemonic).collect();
    assert!(ops.contains(&"U16_TO_U32") && !ops.contains(&"MKVEC.v2i16"), "{ops:?}");
    check_linked(VS_SRC, FS_SRC, JSON);
    let v = compile_alone(SHC_STAGE_VERTEX, VS_SRC).expect("the vertex shader compiles");
    let (pos, var) = vs_regions(&v);
    assert_words("sel_vc_zero vs.position", &pos, &region(JSON, "vs.position").unwrap().words);
    assert_words("sel_vc_zero vs.varying", &var, &region(JSON, "vs.varying").unwrap().words);
}

/// The referenced programs' size against the back end's tables, measured
/// over the populations (the corpus, the selector's, the uniforms'): the
/// longest program and the most FAU words of a stage. sel_u_fau64 fills
/// FAU page 0; the tables' own limits are reached by the stress cases of
/// `stress_cases`.
#[test]
fn the_slice_s_programs_are_far_from_the_back_end_s_tables() {
    let mut srcs: Vec<(u32, &str)> = vec![
        (SHC_STAGE_VERTEX, TRI_VS),
        (SHC_STAGE_FRAGMENT, TRI_FS),
        (SHC_STAGE_VERTEX, TV_VS),
        (SHC_STAGE_FRAGMENT, TV_FS),
        (SHC_STAGE_VERTEX, SAMPLE_VS),
        (SHC_STAGE_FRAGMENT, SAMPLE_FS),
    ];
    for (_, vs, fs, _) in POPULATION.iter().chain(&UNIFORM_POPULATION) {
        srcs.push((SHC_STAGE_VERTEX, vs));
        srcs.push((SHC_STAGE_FRAGMENT, fs));
    }
    srcs.extend(VARYING_POPULATION.iter().map(|c| (SHC_STAGE_VERTEX, c.1)));
    srcs.extend(FRAGMENT_VARYING_POPULATION.iter().map(|c| (SHC_STAGE_FRAGMENT, c.2)));
    let (mut longest, mut fau) = ([0usize; 2], [0usize; 2]);
    for (st, src) in srcs {
        let s = compile_alone(st, src).expect("compiles");
        let k = (st == SHC_STAGE_FRAGMENT) as usize;
        let (a, b) = if k == 0 { vs_regions(&s) } else { (trim(&s.code), Vec::new()) };
        longest[k] = longest[k].max(a.len()).max(b.len());
        fau[k] = fau[k].max(s.info.fau.len());
    }
    assert_eq!((longest, fau), ([44, 17], [64, 7]), "(longest VS, FS program), (most VS, FS FAU words)");
    assert!(longest[0] < super::bir::MAX_INSTRS && fau[0] == super::fau::FAU_PAGE_WORDS);
}

/// An invalid shader gets the front end's verdict, not a gap.
#[test]
fn an_invalid_shader_gets_the_front_end_s_verdict() {
    let e = compile_alone(SHC_STAGE_VERTEX, "void main() { gl_Position = undeclared; }\n");
    assert!(matches!(e, Err(CompileError::Rejected { .. })), "{:?}", e.err());
}

/// A blend variant is refused: the Mali blends in its blend descriptor.
fn a_blend_variant_is_refused_gap() -> MaliError {
    let _k = store::test_keep();
    let r = store::with_scratch(|s| {
        codegen::compile_linked_blocks(SHC_STAGE_FRAGMENT, TRI_FS.as_bytes(), 1, &[], s, store::keep()).map(|_| ())
    })
    .unwrap();
    match r {
        Err(CompileError::BackEnd(codegen::BackEndError::Mali(e))) => e,
        r => panic!("not a Mali gap: {r:?}"),
    }
}

#[test]
fn a_blend_variant_is_refused() {
    assert_eq!(a_blend_variant_is_refused_gap(), MaliError::BlendVariantNotLowered);
}

/// 17 float attributes, each read under a uniform's condition: more active
/// locations than attribute records (#11388).
fn seventeen_attributes() -> String {
    let mut s = String::from("attribute vec4 a_pos;\nuniform float u_A;\n");
    for k in 0..16 {
        s += &format!("attribute float a_{k};\n");
    }
    s += "void main() {\n    vec4 c = a_pos;\n";
    for k in 0..16 {
        s += &format!("    if (u_A != 0.0) c.x += a_{k};\n");
    }
    s += "    gl_Position = c;\n}\n";
    s
}

/// Its program's vertex shader for a fragment shader's reads, without the
/// link's locations.
fn seventeen_locations_without_the_link_s_gap() -> MaliError {
    let _k = store::test_keep();
    let vs = seventeen_attributes();
    let r =
        store::with_scratch(|s| codegen::compile_vs_for_reads(vs.as_bytes(), &[], &[], s, store::keep()).map(|_| ()))
            .unwrap();
    match r {
        Err(CompileError::BackEnd(codegen::BackEndError::Mali(e))) => e,
        r => panic!("not a Mali gap: {r:?}"),
    }
}

/// glCompileShader of a vertex shader whose active attributes take more
/// than 16 locations gives a record with no code that waits for the link's
/// locations (it was `Defect(Encode)`: LD_ATTR_IMM's index is 4 bits), and
/// its program's vertex shader without them is refused by name.
#[test]
fn more_than_16_active_locations_wait_for_the_link() {
    {
        let _k = store::test_keep();
        let vs = seventeen_attributes();
        let sh = store::with_scratch(|s| {
            codegen::compile_linked_blocks(SHC_STAGE_VERTEX, vs.as_bytes(), 0, &[], s, store::keep()).map(|(sh, _)| sh)
        })
        .unwrap()
        .expect("the vertex shader compiles");
        assert_eq!(sh.layout_at_link, 1);
        assert_eq!(sh.usc_dw, 0, "no code before the link's locations");
        assert_eq!(sh.num_declared, 17);
        // SAFETY: the record's declared list, num_declared entries in keep.
        let declared = unsafe { core::slice::from_raw_parts(sh.declared, 17) };
        assert!(declared.iter().all(|d| d.active == 1 && d.location == crate::shaderc::SHC_ATTRIB_NO_LOCATION));
    }
    assert_eq!(seventeen_locations_without_the_link_s_gap(), MaliError::AttribLocationsAtLink);
}

/// deqp_varylink_unwritten's fragment shader: its colour select under a
/// boolean uniform is control flow, unless `var` is an undef.
const UNDEF_SELECT_FS: &str = "varying mediump float var; uniform bool u_false; \
    void main(){ if (u_false) gl_FragColor = vec4(var); else gl_FragColor = vec4(1.0); }";

/// The fragment shader of [`UNDEF_SELECT_FS`] compiles alone, its record
/// marked (`MaliShader::undef_inputs`), and its refusal waits for the link,
/// which refuses it beside a vertex shader that writes `var`. Its first
/// compile's `ControlFlow` is the test's own ([`InjectedRefusals`]), so the
/// route does not depend on whether that select is lowered.
fn an_undef_control_flow_link_is_refused_gap() -> MaliError {
    let writes = "attribute highp vec4 p; varying mediump float var; void main(){ gl_Position = p; var = p.x; }";
    let r = {
        let _r = InjectedRefusals::hold(&[], &[Some(MaliError::ControlFlow)]);
        linked(writes, UNDEF_SELECT_FS).err().expect("the link is refused")
    };
    assert_eq!(r.step, RouteStep::VsLinked, "{}", r.log);
    let e = MaliError::GAPS.iter().copied().find(|e| r.is(*e)).unwrap_or_else(|| panic!("not a Mali gap: {}", r.log));
    assert_ne!(e, MaliError::ControlFlow, "the fragment shader's own refusal waited for the link");
    e
}

#[test]
fn an_undef_control_flow_link_is_refused() {
    assert_eq!(an_undef_control_flow_link_is_refused_gap(), MaliError::ControlFlowAtLink);
}

/// The record of [`UNDEF_SELECT_FS`] alone is marked (its `ControlFlow`
/// injected, as in [`an_undef_control_flow_link_is_refused_gap`]), and the
/// program's fragment shader beside a vertex shader that declares `var` and
/// never writes it is not: the link compiled it again with the undef.
#[test]
fn an_undef_control_flow_fragment_shader_links_with_an_unwritten_varying() {
    let alone = {
        let _r = InjectedRefusals::hold(&[], &[Some(MaliError::ControlFlow)]);
        compile_alone(SHC_STAGE_FRAGMENT, UNDEF_SELECT_FS).expect("compiles alone")
    };
    assert!(alone.info.undef_inputs);
    let plain = "varying mediump float var; void main(){ gl_FragColor = vec4(var); }";
    let plain = compile_alone(SHC_STAGE_FRAGMENT, plain).expect("compiles alone");
    assert!(!plain.info.undef_inputs, "a shader that compiles keeps its code");
    let unwritten = "attribute highp vec4 p; varying mediump float var; void main(){ gl_Position = p; }";
    let l = linked(unwritten, UNDEF_SELECT_FS).unwrap_or_else(|r| panic!("{}", r.log));
    let undef = MaliShader::of(&l.records[1]).map(|r| r.undef_inputs);
    drop(l);
    assert_eq!(undef, Some(false), "the program's fragment shader is compiled again with the undef");
}

/// A fragment shader whose own graph the operand-form gate refuses: a lane
/// alone first in a sum with a varying's pair in order (`Splat@AddA`).
const FORM_AT_LINK_FS: &str =
    "precision mediump float; varying float f; varying vec4 v; void main(){ gl_FragColor = f + v; }";

/// The gate's refusal of [`FORM_AT_LINK_FS`] waits for the link: the shader
/// compiles alone, its record marked (`MaliShader::forms_at_link`), and the
/// link refuses it with the gate's own refusal beside a vertex shader that
/// stores no constant lane, where the program's graph is the shader's own.
/// That is the old path's route ([`OldPathAlone`]): the shader NIR path
/// takes the program whole.
#[test]
fn an_operand_form_refusal_waits_for_the_link() {
    let _old = OldPathAlone::hold();
    let alone = compile_alone(SHC_STAGE_FRAGMENT, FORM_AT_LINK_FS).expect("compiles alone");
    assert!(alone.info.forms_at_link);
    let plain = "precision mediump float; varying vec4 v; void main(){ gl_FragColor = v; }";
    let plain = compile_alone(SHC_STAGE_FRAGMENT, plain).expect("compiles alone");
    assert!(!plain.info.forms_at_link, "a shader the gate admits keeps its code");
    let writes = "attribute highp vec4 p; attribute float a; varying mediump float f; varying mediump vec4 v; \
        void main(){ gl_Position = p; f = a; v = p; }";
    let r = linked(writes, FORM_AT_LINK_FS).err().expect("the link is refused");
    assert_eq!(r.step, RouteStep::VsLinked, "{}", r.log);
    assert!(r.is(MaliError::FsOperandForm), "{}", r.log);
}

/// Beside a vertex shader that stores `f` as a constant, the link folds the
/// lane into [`FORM_AT_LINK_FS`]: the sum's first operand is a constant
/// pair, a form the gate admits, and the program's fragment shader is
/// compiled again under the gate, its record not marked.
#[test]
fn an_operand_form_the_link_folds_away_links() {
    let folds = "attribute highp vec4 p; varying mediump float f; varying mediump vec4 v; \
        void main(){ gl_Position = p; f = 0.5; v = p; }";
    let l = linked(folds, FORM_AT_LINK_FS).unwrap_or_else(|r| panic!("{}", r.log));
    let waits = MaliShader::of(&l.records[1]).map(|r| r.forms_at_link);
    drop(l);
    assert_eq!(waits, Some(false), "the program's fragment shader is compiled again with the lane");
}

/// A shader through the cache (`SHC_ONLINE.compile`, the GL core's path):
/// the cache's record, its only holder.
fn compile_cached(stage: u32, src: &str) -> crate::shaderc::ShcShader {
    let text = std::ffi::CString::new(src).unwrap();
    let mut out = crate::shaderc::ShcShader::ZERO;
    let mut log = [0 as core::ffi::c_char; 256];
    let compile = crate::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of that size.
    let rc = unsafe { compile(stage, text.as_ptr(), &mut out, log.as_mut_ptr(), log.len()) };
    // SAFETY: the writer NUL-terminated the log.
    let msg = unsafe { core::ffi::CStr::from_ptr(log.as_ptr()) }.to_string_lossy().into_owned();
    assert_eq!(rc, 0, "{msg}");
    out
}

/// `backend_priv` (online/backend.rs) by tier: a live cache record leads to
/// the Mali record the code generator made; a code generator's record that
/// never went through the cache is found by its tagged `priv_`; a freed
/// record leads to nothing, whatever now lies where its `priv_` points.
/// The last is the defect this pins: the in-keep fallback returned the dead
/// record's pointer and `MaliShader::of` trusted the magic it found there,
/// so a stale handle could resolve to a newer compile's record.
#[test]
fn a_freed_record_gives_no_mali_record_and_a_stale_handle_never_a_newer_one() {
    use crate::shaderc::online::backend::{backend_priv, release};
    let _serial = store::test_lock();
    /* a text no other test compiles, so this is the record's only holder */
    let a_src = format!("{TRI_VS}\n// backend_priv: the record that is freed\n");
    let a = compile_cached(SHC_STAGE_VERTEX, &a_src);
    assert!(store::in_keep(a.priv_ as *const u8) && a.priv_.align_offset(8) == 0, "a cache record");
    let live = MaliShader::of(&a).expect("a live cache record has a Mali record").stage;
    assert_eq!(live, SHC_STAGE_VERTEX);
    assert!(!backend_priv(&a).is_null());
    release(&a);
    assert!(!crate::shaderc::is_online(&a), "the only holder let go: the record is freed");
    assert!(backend_priv(&a).is_null(), "a freed record");
    assert!(MaliShader::of(&a).is_none());

    /* a newer compile's Mali record where the dead record was: the bytes a
     * stale handle would have resolved to (written into the freed extent,
     * which nothing holds while the lock is taken) */
    let fake = MaliShader {
        magic: super::MALI_RECORD_MAGIC,
        stage: SHC_STAGE_FRAGMENT,
        preload: 0,
        work_reg_count: 0,
        secondary: None,
        no_psiz_offset: None,
        fau: &[],
        attributes: &[],
        varyings: &[],
        colour_f16: true,
        colour_outputs: 1,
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
    };
    // SAFETY: an aligned address in the keep region's freed extent (checked
    // above), large enough for a cache record, which is larger than this.
    unsafe { (a.priv_ as *mut MaliShader<'static>).write(fake) };
    assert!(backend_priv(&a).is_null(), "a stale handle with a Mali record behind it");
    assert!(MaliShader::of(&a).is_none());

    /* and a real newer compile: it resolves, the stale handle does not */
    let b_src = format!("{TV_VS}\n// backend_priv: the newer record\n");
    let b = compile_cached(SHC_STAGE_VERTEX, &b_src);
    assert_eq!(MaliShader::of(&b).expect("the newer record").attributes, [(0, 0), (1, 1)]);
    assert!(MaliShader::of(&a).is_none());
    assert_ne!(backend_priv(&a), backend_priv(&b));
    release(&b);

    /* a code generator's own record (never through the cache): tagged */
    let _k = store::test_keep();
    let ok = store::with_scratch(|s| {
        codegen::compile_linked_blocks(SHC_STAGE_VERTEX, TRI_VS.as_bytes(), 0, &[], s, store::keep()).map(|(sh, _)| {
            assert_eq!(sh.priv_.addr() & 1, 1, "the code generator's record is tagged");
            MaliShader::of(&sh).map(|r| r.stage)
        })
    })
    .expect("the scratch arena is free")
    .expect("tri.vert compiles");
    assert_eq!(ok, Some(SHC_STAGE_VERTEX));
}

/* ---- issue #1176: a record outlives the compile that made it ---------- */

/// The record a test reads, as owned values (the same calls on any version
/// of the helper's `Stage`).
fn record_values(s: &Stage) -> (Vec<FauWord>, Vec<(u8, u8)>, Vec<VaryingSlot>) {
    (s.info.fau.to_vec(), s.info.attributes.to_vec(), s.info.varyings.to_vec())
}

/// Issue #1176, deterministic: a stage's record still holds its own words
/// after the next compiles. The sequence is atomic (`store::test_lock`), so
/// nothing else compiles in between. Before PR #1174's fix the record's
/// slices pointed into keep memory that the compile's transaction did not
/// keep, and the next compile wrote there: the words read afterwards were
/// that compile's bytes.
#[test]
fn a_stage_s_record_survives_the_next_compiles() {
    let _serial = store::test_lock();
    let a = compile_alone(SHC_STAGE_VERTEX, SAMPLE_VS).expect("the sample's vertex shader compiles");
    let want = record_values(&a);
    assert_sample_vs_fau(&want.0);
    for (stage, src) in [
        (SHC_STAGE_VERTEX, TRI_VS),
        (SHC_STAGE_FRAGMENT, TV_FS),
        (SHC_STAGE_VERTEX, TV_VS),
        (SHC_STAGE_FRAGMENT, SAMPLE_FS),
    ] {
        compile_alone(stage, src).expect("compiles");
    }
    assert_eq!(record_values(&a), want, "the record after four more compiles");
}

/// Issue #1176 with the compile that reuses the memory on another thread,
/// as under the gate's parallel test threads (where it was seen, in
/// the_triangle_sample_s_fau_words_are_named_by_a_draw_that_tells_them_apart):
/// this thread compiles a stage the way the byte-reference tests do (no
/// lock held between the compile and the read), a second thread compiles
/// another shader, then this thread reads the record. Lock-step through two
/// channels, so every round has that order and the run is bounded. Every
/// read must be the record's own words.
#[test]
fn a_stage_s_record_is_its_own_while_another_thread_compiles() {
    use std::sync::mpsc::channel;
    let want = record_values(&compile_alone(SHC_STAGE_VERTEX, SAMPLE_VS).expect("compiles"));
    let (go, go_rx) = channel::<(u32, &'static str)>();
    let (done_tx, done) = channel::<()>();
    let other = std::thread::spawn(move || {
        let mut n = 0u32;
        for (stage, src) in go_rx {
            compile_alone(stage, src).expect("compiles");
            n += 1;
            done_tx.send(()).expect("the reader waits");
        }
        n
    });
    let srcs = [(SHC_STAGE_VERTEX, TRI_VS), (SHC_STAGE_FRAGMENT, TV_FS), (SHC_STAGE_VERTEX, TV_VS)];
    let mut wrong = 0;
    for round in 0..20 {
        let s = compile_alone(SHC_STAGE_VERTEX, SAMPLE_VS).expect("compiles");
        go.send(srcs[round % srcs.len()]).expect("the other thread runs");
        done.recv().expect("the other thread compiled");
        if record_values(&s) != want {
            wrong += 1;
        }
    }
    drop(go);
    let compiles = other.join().expect("the other thread");
    assert_eq!(compiles, 20, "the other thread compiled once a round");
    assert_eq!(wrong, 0, "rounds of 20 whose read was not the record's own words");
}

/* ---- uniforms (L3): the shim references ------------------------------ */

macro_rules! td {
    ($f:literal) => {
        include_str!(concat!("../../../../tools/mali/testdata/", $f))
    };
}

/// The tests' refusals of `compile_module_on` (mod.rs), a queue per stage
/// (`[0]` the vertex stage's): each compile of the stage takes the first
/// entry, and refuses with it when it is Some; an empty queue compiles as
/// the back end does. Set by [`InjectedRefusals`] only.
type Injected = [std::collections::VecDeque<Option<MaliError>>; 2];
static INJECTED: std::sync::Mutex<Injected> =
    std::sync::Mutex::new([std::collections::VecDeque::new(), std::collections::VecDeque::new()]);

fn injected() -> std::sync::MutexGuard<'static, Injected> {
    INJECTED.lock().unwrap_or_else(|e| e.into_inner())
}

/// What `compile_module_on` returns before it compiles a module of
/// `stage`: the refusal a test set ([`INJECTED`]).
pub(super) fn injected_refusal(stage: u32) -> Option<MaliError> {
    injected()[(stage == SHC_STAGE_FRAGMENT) as usize].pop_front().flatten()
}

/// While set, the product's route is the old path alone: with the shader
/// NIR path in the product (feature `mali-shader-nir`) neither a stage
/// alone nor a program is that path's (mod.rs `shader_nir_held_off`). Set
/// by [`OldPathAlone`] only.
static OLD_PATH_ALONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether a test holds the route to the old path ([`OLD_PATH_ALONE`]).
#[cfg(any(feature = "host-test", mali_snir))]
pub(super) fn old_path_alone() -> bool {
    OLD_PATH_ALONE.load(std::sync::atomic::Ordering::SeqCst)
}

/// The route is the old path alone while this lives ([`OLD_PATH_ALONE`]),
/// under `store::test_lock` as [`InjectedRefusals`]. A test of the old
/// path's own route (a refusal it keeps for the link, a gap it reaches
/// there) holds one: with `mali-shader-nir` the shader NIR path would take
/// the program and that route would not run. Without the feature it
/// changes nothing.
struct OldPathAlone {
    _serial: store::Serial,
}

impl OldPathAlone {
    fn hold() -> Self {
        let _serial = store::test_lock();
        OLD_PATH_ALONE.store(true, std::sync::atomic::Ordering::SeqCst);
        Self { _serial }
    }
}

impl Drop for OldPathAlone {
    fn drop(&mut self) {
        /* before the lock: the fields drop after this body */
        OLD_PATH_ALONE.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// The compiles refuse as [`INJECTED`] says while this lives, under
/// `store::test_lock` (every compile of the tests takes it, so no other
/// test's compile meets the refusals); the queues are emptied on drop. A
/// test of what follows a refusal (a retry, the link's answer to a record)
/// holds one, so that whether the back end lowers its shader's shape does
/// not move its verdict. The refusals are the old path's, so the route is
/// that path alone meanwhile ([`OldPathAlone`]).
struct InjectedRefusals {
    _old: OldPathAlone,
    _serial: store::Serial,
}

impl InjectedRefusals {
    fn hold(vertex: &[Option<MaliError>], fragment: &[Option<MaliError>]) -> Self {
        let _serial = store::test_lock();
        *injected() = [vertex.iter().copied().collect(), fragment.iter().copied().collect()];
        Self { _old: OldPathAlone::hold(), _serial }
    }

    /// The entries no compile has taken, per stage.
    fn left(&self) -> [usize; 2] {
        let q = injected();
        [q[0].len(), q[1].len()]
    }
}

impl Drop for InjectedRefusals {
    fn drop(&mut self) {
        /* before the lock: the fields drop after this body */
        *injected() = Default::default();
    }
}

/// A vertex shader refused for control flow is compiled again with no
/// varying read (mod.rs `compile_lowered`); when that is refused too, its
/// own refusal is the shader's, not `ControlFlow`; when it compiles, its
/// record answers glCompileShader; any other first refusal is not retried.
/// The refusals are the test's own ([`InjectedRefusals`]): which shapes the
/// back end lowers does not move the verdict.
#[test]
fn a_refused_vertex_retry_reports_its_own_refusal() {
    use MaliError as E;
    {
        let r = InjectedRefusals::hold(&[Some(E::ControlFlow), Some(E::FusedMultiplyAdd)], &[]);
        assert_eq!(gap(SHC_STAGE_VERTEX, TRI_VS), E::FusedMultiplyAdd, "the retry's own refusal");
        assert_eq!(r.left(), [0, 0]);
    }
    {
        let r = InjectedRefusals::hold(&[Some(E::ControlFlow)], &[]);
        assert!(compile_alone(SHC_STAGE_VERTEX, TRI_VS).is_ok(), "the retry compiles: its record is the shader's");
        assert_eq!(r.left(), [0, 0]);
    }
    {
        let r = InjectedRefusals::hold(&[Some(E::Arithmetic), Some(E::FusedMultiplyAdd)], &[]);
        assert_eq!(gap(SHC_STAGE_VERTEX, TRI_VS), E::Arithmetic, "only ControlFlow is retried");
        assert_eq!(r.left(), [1, 0], "no second compile");
    }
    assert!(compile_alone(SHC_STAGE_VERTEX, TRI_VS).is_ok(), "the refusals end with the hold");
}

/* ---- gl_PointSize: pan_shc's references ------------------------------ */

/// One stage object of a pan_shc JSON (glsl2pan.py's stdout, its first line
/// the build line): the text from `"<stage>": {` to the next stage's.
fn pan_shc_stage<'a>(json: &'a str, stage: &str) -> &'a str {
    let at = json.find(&format!("\"{stage}\": {{")).expect("the stage");
    let rest = &json[at + 1..];
    &rest[..rest.find("\n  \"").unwrap_or(rest.len())]
}

fn pan_shc_num(s: &str, key: &str) -> u64 {
    let t = after(s, key).unwrap_or_else(|| panic!("{key}"));
    let t = t.trim_matches('"');
    let end = t.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(t.len());
    let t = &t[..end];
    match t.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).expect("hex"),
        None => t.parse().unwrap_or_else(|_| panic!("{key}: {t}")),
    }
}

/// The `fau.words` of a pan_shc stage, each as "sysval NAME c", "constant
/// 0x..." or "uniform d".
fn pan_shc_fau(s: &str) -> Vec<String> {
    let w = after(s, "words").expect("the FAU words");
    let w = &w[..w.find(']').expect("the end")];
    w.split('}')
        .filter(|x| x.contains("\"word\""))
        .map(|x| {
            let str_of = |k: &str| after(x, k).map(|t| t.split('"').nth(1).unwrap_or("").to_string());
            if let Some(c) = str_of("constant") {
                format!("constant {c}")
            } else if let Some(n) = str_of("sysval") {
                format!("sysval {n} {}", pan_shc_num(x, "component"))
            } else {
                format!("uniform {}", pan_shc_num(x, "uniform_dword"))
            }
        })
        .collect()
}

fn our_fau(f: &[FauWord]) -> Vec<String> {
    use super::bir::Sysval;
    f.iter()
        .map(|w| match *w {
            FauWord::Sysval(Sysval::ViewportScale, c) => format!("sysval VIEWPORT_SCALE {c}"),
            FauWord::Sysval(Sysval::ViewportOffset, c) => format!("sysval VIEWPORT_OFFSET {c}"),
            FauWord::BlendConstant(c) => format!("sysval BLEND_CONSTANTS {c}"),
            FauWord::Constant(c) => format!("constant 0x{c:08x}"),
            FauWord::Uniform { dword } => format!("uniform {dword}"),
            other => format!("{other:?}"),
        })
        .collect()
}

/// A vertex shader against pan_shc's record of it (Mesa 26.2.1, `--prim
/// points`; tools/mali/testdata/cases.txt finds pan_shc equal to the shim
/// driver for ctl_psiz.vert): the whole code (the position program, its
/// no_psiz copy and the varying program, each padded), the offsets, the
/// register counts, the preloads and the FAU words.
fn check_vs_pan_shc(vs: &str, json: &str) {
    check_vs_record_pan_shc(&compile_alone(SHC_STAGE_VERTEX, vs).expect("the vertex shader compiles"), json);
}

/// [`check_vs_pan_shc`] of a compiled stage, and the generic varyings'
/// bytes (`generic_size_B`).
fn check_vs_record_pan_shc(v: &Stage, json: &str) {
    let r = pan_shc_stage(json, "vs");
    let generic = v.info.varyings.iter().filter(|s| s.section == Section::Generic);
    let bytes = generic.map(|s| s.offset as u64 + 4 * s.comps as u64).max().unwrap_or(0);
    assert_eq!(bytes, pan_shc_num(r, "generic_size_B"), "generic_size_B");
    let code: Vec<u64> = after(r, "code")
        .and_then(|t| t.find(']').map(|e| &t[1..e]))
        .expect("the code")
        .split(',')
        .map(|x| u64::from_str_radix(x.trim().trim_matches('"').trim_start_matches("0x"), 16).expect("hex"))
        .collect();
    assert_words("vs (all regions)", &v.code, &code);
    /* pan_shc prints 0 for a shader that does not write gl_PointSize */
    let psiz = r.contains("\"writes_point_size\": true");
    assert_eq!(v.info.no_psiz_offset.is_some(), psiz, "writes_point_size");
    assert_eq!(v.info.no_psiz_offset.map_or(0, u64::from), pan_shc_num(r, "no_psiz_offset"), "no_psiz_offset");
    assert_eq!(v.info.work_reg_count as u64, pan_shc_num(r, "work_reg_count"), "work_reg_count");
    assert_eq!(v.info.preload, pan_shc_num(r, "preload"), "preload");
    match v.info.secondary {
        Some(sec) => {
            assert!(r.contains("\"secondary_enable\": true"), "secondary_enable");
            assert_eq!(sec.offset as u64, pan_shc_num(r, "secondary_offset"), "secondary_offset");
            assert_eq!(sec.work_reg_count as u64, pan_shc_num(r, "secondary_work_reg_count"));
            assert_eq!(sec.preload, pan_shc_num(r, "secondary_preload"), "secondary_preload");
        }
        None => assert!(r.contains("\"secondary_enable\": false"), "secondary_enable"),
    }
    assert_eq!(our_fau(&v.info.fau), pan_shc_fau(r), "FAU words");
}

/// Both stages of a program against pan_shc's record of it.
fn check_program_pan_shc(vs: &str, fs: &str, json: &str) {
    check_vs_pan_shc(vs, json);
    check_fs_pan_shc(fs, json);
}

/// A fragment shader against pan_shc's record of it: the code, the
/// register count, the preload and the FAU words.
fn check_fs_pan_shc(fs: &str, json: &str) {
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("the fragment shader compiles");
    let r = pan_shc_stage(json, "fs");
    let code: Vec<u64> = after(r, "code")
        .and_then(|t| t.find(']').map(|e| &t[1..e]))
        .expect("the code")
        .split(',')
        .map(|x| u64::from_str_radix(x.trim().trim_matches('"').trim_start_matches("0x"), 16).expect("hex"))
        .collect();
    assert_words("fs.fragment", &f.code, &code);
    assert_eq!(f.info.work_reg_count as u64, pan_shc_num(r, "work_reg_count"), "work_reg_count");
    assert_eq!(f.info.preload, pan_shc_num(r, "preload"), "preload");
    assert_eq!(our_fau(&f.info.fau), pan_shc_fau(r), "FAU words");
}

const PSIZ_POINTS: &str = td!("pan_shc-out/psiz_points.json");
const PSIZ_CONST: &str = td!("pan_shc-out/psiz_const.json");
const PSIZ_VARYING: &str = td!("pan_shc-out/psiz_varying.json");
const POINTS_VS: &str = include_str!("../../../../tools/shaders/gl_test_es100/points.vert");

/// A vertex shader's multiply by a constant, as Mesa's algebraic rules
/// leave it (pan_shc's references, tools/mali/testdata/cmul_*): the
/// constant second, `* -1.0` an fneg folded into its user or stored as
/// `FADD x.neg, -0.0`, `* 2.0` an `fadd(a, a)` after the fusion, other
/// constants an FMA with a table or pushed constant; gl_test's ioswap.vert
/// and immneg.vert themselves.
#[test]
fn the_constant_products_are_byte_equal_to_mesa_26_2_1() {
    for (vs, json) in [
        (td!("cmul_m075.vert"), td!("pan_shc-out/cmul_m075.json")),
        (td!("cmul_m2.vert"), td!("pan_shc-out/cmul_m2.json")),
        (td!("cmul_mneg.vert"), td!("pan_shc-out/cmul_mneg.json")),
        (td!("cmul_m05.vert"), td!("pan_shc-out/cmul_m05.json")),
        (td!("cmul_m2s1.vert"), td!("pan_shc-out/cmul_m2s1.json")),
        (td!("cmul_m3w.vert"), td!("pan_shc-out/cmul_m3w.json")),
        (td!("cmul_m3mix.vert"), td!("pan_shc-out/cmul_m3mix.json")),
        (td!("cmul_w2.vert"), td!("pan_shc-out/cmul_w2.json")),
        (td!("cmul_vneg.vert"), td!("pan_shc-out/cmul_vneg.json")),
        (td!("cmul_v075.vert"), td!("pan_shc-out/cmul_v075.json")),
        (include_str!("../../../../tools/shaders/es100/ioswap.vert"), td!("pan_shc-out/cmul_ioswap.json")),
        (include_str!("../../../../tools/shaders/es100/immneg.vert"), td!("pan_shc-out/cmul_immneg.json")),
        (td!("cmul_z05.vert"), td!("pan_shc-out/cmul_z05.json")),
        (td!("cmul_negprod.vert"), td!("pan_shc-out/cmul_negprod.json")),
        /* `x * 0.5 + 0.5` into a varying (cmul_tsf.frag reads it whole) */
        (include_str!("../../../../tools/shaders/gltest/tsf_vs.vert"), td!("pan_shc-out/cmul_tsf.json")),
    ] {
        let name = json.lines().nth(1).unwrap_or("");
        if let Err(e) = std::panic::catch_unwind(|| check_vs_pan_shc(vs, json)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_default();
            panic!("{}: {m}", vs.lines().next().unwrap_or(name));
        }
    }
}

/// A division, `a * rcp(b)` from the front end (pan_shc's references):
/// one by a uniform, and femtovg's position (`2.0 * x / u - 1.0` and `1.0 -
/// 2.0 * y / u`: the negated product's fusion, `ffma(fneg(a), b, c)`).
/// femtovg's main.vert compiles (its two vec2 varyings share one slot,
/// [`the_packed_varyings_are_byte_equal_to_mesa_26_2_1`]).
#[test]
fn the_divisions_are_byte_equal_to_mesa_26_2_1() {
    check_vs_pan_shc(td!("cdiv_d1.vert"), td!("pan_shc-out/cdiv_d1.json"));
    check_vs_pan_shc(td!("cdiv_d2.vert"), td!("pan_shc-out/cdiv_d2.json"));
    compile_alone(SHC_STAGE_VERTEX, include_str!("../../../../tools/shaders/femtovg/main.vert")).expect("compiles");
}

/// Two vec2 varyings in one slot: the second at byte 8, the fragment
/// shader's one four-lane load (pan_shc's cpack_p2; the shim's
/// sel_v_packed is [`two_varyings_in_one_slot_are_mesa_s_packed_varyings`]).
#[test]
fn the_packed_varyings_are_byte_equal_to_mesa_26_2_1() {
    check_program_pan_shc(td!("cpack_p2.vert"), td!("cpack_p2.frag"), td!("pan_shc-out/cpack_p2.json"));
}

/// femtovg's program, as pan_shc builds it, moves `ftcoord.x * 2.0 - 1.0`
/// out of fill_color.frag into the vertex shader (nir_opt_varyings'
/// inter-stage code motion): the varying program holds `FMA x, 2.0, -1.0`.
/// So the program's vertex shader depends on the fragment shader's code,
/// not only on its reads (motion.rs; the shim's words are
/// [`the_s4_population_is_byte_equal_to_mesa_26_2_1`]'s fill_color pair).
#[test]
fn femtovg_s_program_moves_fragment_code_into_the_vertex_shader() {
    let json = td!("pan_shc-out/cpack_femtovg.json");
    let r = pan_shc_stage(json, "vs");
    let code: Vec<u64> = after(r, "code")
        .and_then(|t| t.find(']').map(|e| &t[1..e]))
        .expect("the code")
        .split(',')
        .map(|x| u64::from_str_radix(x.trim().trim_matches('"').trim_start_matches("0x"), 16).expect("hex"))
        .collect();
    let secondary = pan_shc_num(r, "secondary_offset") as usize / 8;
    assert!(code[secondary..]
        .iter()
        .any(|w| text(*w).starts_with("FMA.f32") && text(*w).contains("0x40000000, 0x3F800000.neg")));
}

/// `0.75 * a_pos.xy`: Mesa's GLSL path keeps the constant first (`FMA
/// 0.75, x`, the board's Mesa 25.0.7, 0dce654a8:tools/mali/board-ref/
/// 2026-10-19-const-order), and so do we; pan_shc's SPIR-V path puts the
/// scalar after the vector (glslang's `OpVectorTimesScalar`). The program
/// equals pan_shc's but for those FMA words, whose first two sources are
/// swapped.
#[test]
fn a_constant_first_product_keeps_the_glsl_order() {
    let json = td!("pan_shc-out/cmul_c075x.json");
    let v = compile_alone(SHC_STAGE_VERTEX, td!("cmul_c075x.vert")).expect("compiles");
    let r = pan_shc_stage(json, "vs");
    let code: Vec<u64> = after(r, "code")
        .and_then(|t| t.find(']').map(|e| &t[1..e]))
        .expect("the code")
        .split(',')
        .map(|x| u64::from_str_radix(x.trim().trim_matches('"').trim_start_matches("0x"), 16).expect("hex"))
        .collect();
    assert_eq!(v.code.len(), code.len());
    let mut swapped = 0;
    for (k, (o, t)) in v.code.iter().zip(&code).enumerate() {
        if o == t {
            continue;
        }
        /* `FMA.f32 d, a, b, c` against `FMA.f32 d, b, a, c` (a last-use
         * `^` mark follows the register, not the operand's place) */
        let (ot, tt) = (text(*o), text(*t));
        let ops = |s: &str| s.split(", ").map(|x| x.trim_end_matches('^').to_string()).collect::<Vec<_>>();
        let (oo, to) = (ops(&ot), ops(&tt));
        assert!(ot.starts_with("FMA.f32") && oo.len() == 4 && to.len() == 4, "[{k}] ours {ot}, theirs {tt}");
        assert_eq!((&oo[0], &oo[1], &oo[2], &oo[3]), (&to[0], &to[2], &to[1], &to[3]), "[{k}] ours {ot}, theirs {tt}");
        swapped += 1;
    }
    assert_eq!(swapped, 2, "the two FMA words of the product, and nothing else");
}

/// gl_PointSize from a uniform, a constant and an attribute (with a
/// varying): the fp16 point size store and the no_psiz copy.
#[test]
fn the_point_size_programs_are_byte_equal_to_mesa_26_2_1() {
    check_vs_pan_shc(td!("ctl_psiz.vert"), PSIZ_POINTS);
    check_vs_pan_shc(td!("ctl_psiz_const.vert"), PSIZ_CONST);
    check_vs_pan_shc(POINTS_VS, PSIZ_VARYING);
}

/* ---- gl_PointSize: the shim's triangle draw and point draw ------------ */

/// Programs whose vertex shader writes gl_PointSize, each with two
/// references of the shim (vertex, fragment, the triangle draw's reference,
/// the point draw's): a constant and an attribute point size with a varying
/// program, and one without a varying program.
const PSIZ_COPIES: [(&str, &str, &str, &str); 3] = [
    (
        td!("psiz_copy_const.vert"),
        td!("psiz_copy_const.frag"),
        td!("psiz_copy_const.expect.json"),
        td!("psiz_copy_const_points.expect.json"),
    ),
    (
        td!("psiz_copy_attr.vert"),
        td!("psiz_copy_attr.frag"),
        td!("psiz_copy_attr.expect.json"),
        td!("psiz_copy_attr_points.expect.json"),
    ),
    (
        td!("psiz_copy_alone.vert"),
        td!("psiz_copy_alone.frag"),
        td!("psiz_copy_alone.expect.json"),
        td!("psiz_copy_alone_points.expect.json"),
    ),
];

/// Both position programs of a gl_PointSize vertex shader through the linked
/// checks: the triangle draw's reference holds the one without the point
/// size store, the point draw's the one with it.
#[test]
fn both_position_programs_of_a_point_size_shader_are_byte_equal_to_mesa_26_2_1() {
    for (vs, fs, tri, points) in PSIZ_COPIES {
        let (v, _) = check_linked(vs, fs, tri);
        check_linked(vs, fs, points);
        check_linked_for("psiz_copy", vs, fs, tri);
        check_linked_for("psiz_copy", vs, fs, points);
        let without_store = v.info.no_psiz_offset.expect("two position programs");
        assert_eq!((vs_ran(&v, tri).0, vs_ran(&v, points).0), (without_store, 0), "each reference holds its own");
    }
}

/// What the linked check refuses of a gl_PointSize vertex shader: a word
/// changed in either position program fails against the reference that
/// holds it and only against that one, and a reference whose varying
/// program is at neither program's distance fails by name.
#[test]
fn the_linked_check_compares_the_position_program_the_reference_draw_ran() {
    let fails = |v: &Stage, vs: &str, fs: &str, json: &str| {
        std::panic::catch_unwind(|| check_vs_stage(v, vs, fs, json, VIEWPORT_64X64))
            .err()
            .map(|e| e.downcast_ref::<String>().cloned().unwrap_or_default())
    };
    for (vs, fs, tri, points) in PSIZ_COPIES {
        let (v, _) = compile_linked(vs, fs);
        assert_eq!((fails(&v, vs, fs, tri), fails(&v, vs, fs, points)), (None, None));
        for (at, _) in vs_positions(&v) {
            let mut changed = Stage { code: v.code.clone(), info: v.info.clone(), uniforms: v.uniforms.clone() };
            changed.code[at as usize / 8] ^= 1;
            let (held, other) = if at == 0 { (points, tri) } else { (tri, points) };
            let why = fails(&changed, vs, fs, held).expect("the reference that holds the program fails");
            assert!(why.contains("vs.position"), "{why}");
            assert_eq!(fails(&changed, vs, fs, other), None, "the other reference does not reach it");
        }
        if let Some(distance) = secondary_offset(tri) {
            let key = format!("\"secondary_offset\": {distance}");
            assert_eq!(tri.matches(&key).count(), 1);
            let moved = tri.replace(&key, &format!("\"secondary_offset\": {}", distance + 128));
            let why = fails(&v, vs, fs, &moved).expect("a distance of neither program fails");
            assert!(why.contains("secondary_offset"), "{why}");
        }
    }
}

const POINTCOORD_FS: &str = include_str!("../../../../tools/shaders/es100/pointcoord.frag");
const POINTCOORDVARY_FS: &str = include_str!("../../../../tools/shaders/es100/pointcoordvary.frag");

/// gl_PointCoord (gl_test case 83's shader): `LD_VAR_SPECIAL.point` and
/// its conversion.
#[test]
fn the_point_coord_program_is_byte_equal_to_mesa_26_2_1() {
    check_fs_pan_shc(POINTCOORD_FS, td!("pan_shc-out/pointcoord.json"));
}

/// The fragment shaders that read part of a mediump varying, each linked
/// with its vertex shader: Mesa loads the varying at its declared width
/// and the vertex shader stores every lane (GLSL's `lower_precision`
/// converts the variable whole before the link, nir_fs.rs `layout`). Case
/// 105's (`v_color.b` beside gl_PointCoord), the compaction controls (one
/// vec4 read as .b, .xy, .xz, .w, .zw, .xyz; two vec4s read as `v_a.x,
/// v_b.y` and `v_a.xy, v_b.zw`, tools/mali/testdata/cmp_*) and the width
/// controls (fsload_*: one lane of a vec2, a vec3 and a vec4, a lane read
/// twice, two lanes, lowp, a discard's compare, lanes of two varyings),
/// against Mesa 26.2.1's driver on the drm-shim (`drm_shim_ref.sh run ...
/// --uniform-values`, case 105 with `--prim points`). Each fsload case has
/// its own vertex shader, which writes only the varyings it reads.
#[test]
fn a_mediump_varying_read_in_part_is_loaded_whole_as_mesa_26_2_1() {
    let cmp = |m: &str| match m {
        "axby" | "axybzw" => td!("cmp_vs2x4.vert"),
        _ => td!("cmp_vs4.vert"),
    };
    let cases = [
        ("cmp_b", cmp("b"), td!("cmp_b.frag"), td!("cmp_b.expect.json")),
        ("cmp_xy", cmp("xy"), td!("cmp_xy.frag"), td!("cmp_xy.expect.json")),
        ("cmp_xz", cmp("xz"), td!("cmp_xz.frag"), td!("cmp_xz.expect.json")),
        ("cmp_w", cmp("w"), td!("cmp_w.frag"), td!("cmp_w.expect.json")),
        ("cmp_zw", cmp("zw"), td!("cmp_zw.frag"), td!("cmp_zw.expect.json")),
        ("cmp_xyz", cmp("xyz"), td!("cmp_xyz.frag"), td!("cmp_xyz.expect.json")),
        ("cmp_axby", cmp("axby"), td!("cmp_axby.frag"), td!("cmp_axby.expect.json")),
        ("cmp_axybzw", cmp("axybzw"), td!("cmp_axybzw.frag"), td!("cmp_axybzw.expect.json")),
        ("fsload_v2_one", td!("fsload_v2_one.vert"), td!("fsload_v2_one.frag"), td!("fsload_v2_one.expect.json")),
        (
            "fsload_v2_twice",
            td!("fsload_v2_twice.vert"),
            td!("fsload_v2_twice.frag"),
            td!("fsload_v2_twice.expect.json"),
        ),
        ("fsload_v3_one", td!("fsload_v3_one.vert"), td!("fsload_v3_one.frag"), td!("fsload_v3_one.expect.json")),
        ("fsload_v4_one", td!("fsload_v4_one.vert"), td!("fsload_v4_one.frag"), td!("fsload_v4_one.expect.json")),
        ("fsload_v4_two", td!("fsload_v4_two.vert"), td!("fsload_v4_two.frag"), td!("fsload_v4_two.expect.json")),
        ("fsload_lowp", td!("fsload_lowp.vert"), td!("fsload_lowp.frag"), td!("fsload_lowp.expect.json")),
        ("fsload_discard", td!("fsload_discard.vert"), td!("fsload_discard.frag"), td!("fsload_discard.expect.json")),
        ("fsload_two", td!("fsload_two.vert"), td!("fsload_two.frag"), td!("fsload_two.expect.json")),
        ("fsload_second", td!("fsload_second.vert"), td!("fsload_second.frag"), td!("fsload_second.expect.json")),
    ];
    let failed: Vec<String> = cases
        .iter()
        .filter_map(|&(name, vs, fs, json)| {
            std::panic::catch_unwind(|| check_linked_for(name, vs, fs, json)).err().map(|e| {
                format!("{name}: {}", e.downcast_ref::<String>().map_or("", |s| s.lines().next().unwrap_or("")))
            })
        })
        .collect();
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), cases.len(), failed.join("\n"));
    /* case 105: the fragment program and the varying program (the position
     * program of a points draw is not this test's) */
    let json = td!("pointcoordvary.expect.json");
    let (v, f) = compile_linked(POINTS_VS, POINTCOORDVARY_FS);
    check_fs_stage(&f, POINTS_VS, POINTCOORDVARY_FS, json, VIEWPORT_64X64);
    assert_words(
        "pointcoordvary vs.varying",
        &vs_regions(&v).1,
        &region(json, "vs.varying").expect("vs.varying").words,
    );
}

/// A highp varying, and every varying of a highp shader, is loaded with
/// the lanes read and stored by the vertex shader at its compacted offset
/// (no `lower_precision` conversion: Mesa's link keeps the lanes read).
#[test]
fn a_highp_varying_read_in_part_is_compacted_as_mesa_26_2_1() {
    let (vs, fs, json) = (td!("fsload_highp.vert"), td!("fsload_highp.frag"), td!("fsload_highp.expect.json"));
    check_linked_for("fsload_highp", vs, fs, json);
    let (vs, fs) = (td!("fsload_highp_varying.vert"), td!("fsload_highp_varying.frag"));
    check_linked_for("fsload_highp_varying", vs, fs, td!("fsload_highp_varying.expect.json"));
}

/// Varyings that share a slot, and the layout and load rules of the link
/// (nir_fs.rs `layout`, `kept_whole`, `conversion_order`), each linked
/// with its vertex shader against Mesa 26.2.1's driver on the drm-shim
/// (`drm_shim_ref.sh run ... --uniform-values`; fsload_pcv with `--prim
/// points`): a slot is loaded when a lane of it is read, at the width the
/// link left it, in the order of the slots' first reads (fsload_v3x_v3z,
/// fsload_v3z_v3z: slot 1 first); a slot no one reads is stored and not
/// loaded (fsload_v3x_v3x); a vec2 is laid before a vec3 (fsload_v3z_v2x)
/// and a mat2 before a vec2 (fsload_mat2_v2); a matrix is kept per column
/// (fsload_mat2, fsload_mat3) and, in a highp shader, per lane read
/// (fsload_hp_mat2); a colour that holds a highp varying's lane keeps the
/// lanes read (fsload_hp_var2); the colour's own lanes are converted in
/// the colour's order (fsload_order, intloop_ifloop: the pair z,w first);
/// gl_PointCoord is loaded `.v2` where x alone is read (fsload_pcv).
#[test]
fn varyings_sharing_a_slot_are_loaded_per_slot_as_mesa_26_2_1() {
    let pair = |n: &'static str| match n {
        "fsload_v3x_v3z" | "fsload_v3z_v3z" | "fsload_v3x_v3x" => td!("fsload_v3x_v3z.vert"),
        "fsload_v3z_v2x" => td!("fsload_v3z_v2x.vert"),
        "fsload_mat2" | "fsload_hp_mat2" => td!("fsload_mat2.vert"),
        "fsload_mat3" => td!("fsload_mat3.vert"),
        "fsload_mat2_v2" => td!("fsload_mat2_v2.vert"),
        "fsload_hp_var2" => td!("fsload_hp_var2.vert"),
        "fsload_order" => td!("fsload_order.vert"),
        _ => td!("intloop_ifloop.vert"),
    };
    let cases = [
        ("fsload_v3x_v3z", td!("fsload_v3x_v3z.frag"), td!("fsload_v3x_v3z.expect.json")),
        ("fsload_v3z_v3z", td!("fsload_v3z_v3z.frag"), td!("fsload_v3z_v3z.expect.json")),
        ("fsload_v3x_v3x", td!("fsload_v3x_v3x.frag"), td!("fsload_v3x_v3x.expect.json")),
        ("fsload_v3z_v2x", td!("fsload_v3z_v2x.frag"), td!("fsload_v3z_v2x.expect.json")),
        ("fsload_mat2", td!("fsload_mat2.frag"), td!("fsload_mat2.expect.json")),
        ("fsload_hp_mat2", td!("fsload_hp_mat2.frag"), td!("fsload_hp_mat2.expect.json")),
        ("fsload_mat3", td!("fsload_mat3.frag"), td!("fsload_mat3.expect.json")),
        ("fsload_mat2_v2", td!("fsload_mat2_v2.frag"), td!("fsload_mat2_v2.expect.json")),
        ("fsload_hp_var2", td!("fsload_hp_var2.frag"), td!("fsload_hp_var2.expect.json")),
        ("fsload_order", td!("fsload_order.frag"), td!("fsload_order.expect.json")),
        ("intloop_ifloop", td!("intloop_ifloop.frag"), td!("intloop_ifloop.expect.json")),
    ];
    let failed: Vec<String> = cases
        .iter()
        .filter_map(|&(name, fs, json)| {
            std::panic::catch_unwind(|| check_linked_for(name, pair(name), fs, json)).err().map(|e| {
                format!("{name}: {}", e.downcast_ref::<String>().map_or("", |s| s.lines().next().unwrap_or("")))
            })
        })
        .collect();
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), cases.len(), failed.join("\n"));
    /* a points draw: the fragment program and the varying program (case
     * 105's test) */
    let (fs, json) = (td!("fsload_pcv.frag"), td!("fsload_pcv.expect.json"));
    let (v, f) = compile_linked(POINTS_VS, fs);
    check_fs_stage(&f, POINTS_VS, fs, json, VIEWPORT_64X64);
    assert_words("fsload_pcv vs.varying", &vs_regions(&v).1, &region(json, "vs.varying").expect("vs.varying").words);
}

/// A mat2 varying built from ONE vector, `m = mat2(a_a)` with a `vec4 a_a`,
/// is the vector's four components (GLSL ES 1.00 section 5.4.2): Mesa
/// 26.2.1 makes the program of `mat2(a_a.x, a_a.y, a_a.z, a_a.w)` for it,
/// byte for byte. The fragment shader reads both columns. With the vector
/// taken for a scalar (`a_a.x` on the diagonal) the pair was refused: the
/// colour then held zeros beside the varying's lanes.
#[test]
fn a_matrix_varying_from_one_vector_is_its_four_components_as_mesa_26_2_1() {
    check_linked_for("matvec_mat2", td!("matvec_mat2.vert"), td!("matvec_mat2.frag"), td!("matvec_mat2.expect.json"));
}

/// Shapes whose load or conversions Mesa makes in a form the selection has
/// no reference for, each refused by name; each reference holds the load:
/// a sum with zeros of both signs (no identity at the link by the source,
/// nir_search.c:282-285, and no shape that tells its order), and
/// dFdy of a vec2's second lane (Mesa converts that lane alone, `FADD.f32
/// r0.h0, r1^`).
#[test]
fn a_load_or_conversion_with_no_reference_is_refused() {
    let cases = [
        ("fsload_zeros", td!("fsload_zeros.vert"), td!("fsload_zeros.frag"), td!("fsload_zeros.expect.json"), ".v4"),
        (
            "fsload_deriv2",
            td!("fsload_deriv2.vert"),
            td!("fsload_deriv2.frag"),
            td!("fsload_deriv2.expect.json"),
            ".v2",
        ),
    ];
    for (name, vs, fs, json, width) in cases {
        let r = region(json, "fs.fragment").expect("fs.fragment");
        assert!(text(r.words[0]).starts_with(&format!("LD_VAR_BUF_IMM.f32.slot0{width}")), "{}", text(r.words[0]));
        refused_or_compared(name, vs, fs, json);
    }
}

/// A pair Mesa makes of a tree's lane read first and a lone colour lane,
/// its odd lane low (nir_fs.rs `conversion_order`): fsload_disc_col's
/// discard compares `a.y`, the colour takes `a.x`, and Mesa converts the two
/// as one `V2F32_TO_V2F16 r0, r1^, r0^` at the load, y low, x the high half
/// (the shape of deqp_varyload2_rnd46's `vec4(0, c * b, a, 0)`).
#[test]
fn a_tree_lane_and_a_colour_lane_pair_odd_low_as_mesa_26_2_1() {
    check_linked_for(
        "fsload_disc_col",
        td!("fsload_disc_col.vert"),
        td!("fsload_disc_col.frag"),
        td!("fsload_disc_col.expect.json"),
    );
}

/// The colour's own lanes are converted at the colour's store, after
/// everything before it (a discard included), in the colour's lane order
/// across the loads, and each load stands before its first conversion
/// (nir_fs.rs `select`, `conversion_order`): drm-shim references of the
/// second review's shapes. fsconv_cpq converts q.y, c.z, p.x (two loads);
/// fsconv_slot loads slot 1 first (d.y); fsconv_disc2, fsconv_discw,
/// fsconv_disch, fsconv_discv and fsconv_discpc convert the colour after
/// the DISCARD; fsconv_alpha2, fsconv_alpha3 and fsconv_alpha4 take a lane
/// alone as the alpha (`ATEST ... r2.h0`); fsload_mk_pair converts the
/// colour's aligned pair (z, w) once, beside constants (`V2F32_TO_V2F16 r0,
/// r2^, r3^`, then `MKVEC r0.h1, 0.75h`).
#[test]
fn colour_lanes_are_converted_at_the_store_as_mesa_26_2_1() {
    let cases = [
        ("fsconv_cpq", td!("fsconv_cpq.vert"), td!("fsconv_cpq.frag"), td!("fsconv_cpq.expect.json")),
        ("fsconv_slot", td!("fsconv_slot.vert"), td!("fsconv_slot.frag"), td!("fsconv_slot.expect.json")),
        ("fsconv_disc2", td!("fsconv_disc2.vert"), td!("fsconv_disc2.frag"), td!("fsconv_disc2.expect.json")),
        ("fsconv_discw", td!("fsconv_discw.vert"), td!("fsconv_discw.frag"), td!("fsconv_discw.expect.json")),
        ("fsconv_disch", td!("fsconv_disch.vert"), td!("fsconv_disch.frag"), td!("fsconv_disch.expect.json")),
        ("fsconv_discv", td!("fsconv_discv.vert"), td!("fsconv_discv.frag"), td!("fsconv_discv.expect.json")),
        ("fsconv_discpc", td!("fsconv_discpc.vert"), td!("fsconv_discpc.frag"), td!("fsconv_discpc.expect.json")),
        ("fsconv_alpha2", td!("fsconv_alpha2.vert"), td!("fsconv_alpha2.frag"), td!("fsconv_alpha2.expect.json")),
        ("fsconv_alpha3", td!("fsconv_alpha3.vert"), td!("fsconv_alpha3.frag"), td!("fsconv_alpha3.expect.json")),
        ("fsconv_alpha4", td!("fsconv_alpha4.vert"), td!("fsconv_alpha4.frag"), td!("fsconv_alpha4.expect.json")),
        ("fsload_mk_pair", td!("fsload_mk_pair.vert"), td!("fsload_mk_pair.frag"), td!("fsload_mk_pair.expect.json")),
    ];
    let failed: Vec<String> = cases
        .iter()
        .filter_map(|&(name, vs, fs, json)| {
            std::panic::catch_unwind(|| check_linked_for(name, vs, fs, json)).err().map(|e| {
                format!("{name}: {}", e.downcast_ref::<String>().map_or("", |s| s.lines().next().unwrap_or("")))
            })
        })
        .collect();
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), cases.len(), failed.join("\n"));
}

/// An identity constant on every lane of an fp16 operation (`a.x * 1.0`,
/// `p.x + 0.0`, `(p * 1.0).x`) is folded by the link's nir_opt_algebraic,
/// so its operand is the colour's own lane, converted at the store in the
/// colour's order (fsconv_fold1-3); an identity on some lanes only keeps the
/// operation an fp16 one, whose operands the tree converts (fsconv_fold4:
/// `a * vec4(2.0, 2.0, 1.0, 1.0)` converts z,w with x,y). nir_fs.rs
/// [`Fs::folded`].
#[test]
fn an_identity_on_every_lane_is_the_colour_s_own_lane_as_mesa_26_2_1() {
    let cases = [
        ("fsconv_fold1", td!("fsconv_fold1.vert"), td!("fsconv_fold1.frag"), td!("fsconv_fold1.expect.json")),
        ("fsconv_fold2", td!("fsconv_fold2.vert"), td!("fsconv_fold2.frag"), td!("fsconv_fold2.expect.json")),
        ("fsconv_fold3", td!("fsconv_fold3.vert"), td!("fsconv_fold3.frag"), td!("fsconv_fold3.expect.json")),
        ("fsconv_fold4", td!("fsconv_fold4.vert"), td!("fsconv_fold4.frag"), td!("fsconv_fold4.expect.json")),
    ];
    let failed: Vec<String> = cases
        .iter()
        .filter_map(|&(name, vs, fs, json)| {
            std::panic::catch_unwind(|| check_linked_for(name, vs, fs, json)).err().map(|e| {
                format!("{name}: {}", e.downcast_ref::<String>().map_or("", |s| s.lines().next().unwrap_or("")))
            })
        })
        .collect();
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), cases.len(), failed.join("\n"));
}

/// A colour lane assigned to the colour itself (`gl_FragColor.xy =
/// a.xy`) is in no tree lower_precision lowers, so the link keeps the
/// lanes read; a constructor's lane is (nir_fs.rs `kept_whole`).
/// fsload_bare1-3 keep the lanes read; fsload_bare4 keeps p whole (its
/// constructor) and c.y alone.
#[test]
fn a_lane_assigned_to_the_colour_keeps_the_lanes_read_as_mesa_26_2_1() {
    let cases = [
        ("fsload_bare1", td!("fsload_bare1.vert"), td!("fsload_bare1.frag"), td!("fsload_bare1.expect.json")),
        ("fsload_bare2", td!("fsload_bare2.vert"), td!("fsload_bare2.frag"), td!("fsload_bare2.expect.json")),
        ("fsload_bare3", td!("fsload_bare3.vert"), td!("fsload_bare3.frag"), td!("fsload_bare3.expect.json")),
        ("fsload_bare4", td!("fsload_bare4.vert"), td!("fsload_bare4.frag"), td!("fsload_bare4.expect.json")),
    ];
    let failed: Vec<String> = cases
        .iter()
        .filter_map(|&(name, vs, fs, json)| {
            std::panic::catch_unwind(|| check_linked_for(name, vs, fs, json)).err().map(|e| {
                format!("{name}: {}", e.downcast_ref::<String>().map_or("", |s| s.lines().next().unwrap_or("")))
            })
        })
        .collect();
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), cases.len(), failed.join("\n"));
}

/// Equal lanes are merged within one interpolation qualifier only
/// (`get_input_qualifier`'s tables, nir_opt_varyings.c:3042-3136,
/// 3298-3305): two flat varyings of one value are one flat load
/// (fsload_qual4); a smooth and a flat one stay apart in Mesa's program
/// (each reference holds a `.src_flat32` load), a layout refused here
/// (flat beside smooth), never q read from p's smooth slot.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn equal_lanes_of_two_qualifiers_are_not_merged() {
    check_linked_for(
        "fsload_qual4",
        td!("fsload_qual4.vert"),
        td!("fsload_qual4.frag"),
        td!("fsload_qual4.expect.json"),
    );
    for (vs, fs, json) in [
        (td!("fsload_qual1.vert"), td!("fsload_qual1.frag"), td!("fsload_qual1.expect.json")),
        (td!("fsload_qual2.vert"), td!("fsload_qual2.frag"), td!("fsload_qual2.expect.json")),
        (td!("fsload_qual3.vert"), td!("fsload_qual3.frag"), td!("fsload_qual3.expect.json")),
    ] {
        let r = region(json, "fs.fragment").expect("fs.fragment");
        assert!(r.words.iter().any(|w| text(*w).contains(".src_flat32")), "{fs}");
        refused_or_compared(fs, vs, fs, json);
    }
}

/// A colour lane whose `f2fmp` the link undoes keeps the lanes read: a
/// local read back bare, a whole identity, a dead tree; gl_nir_opts makes
/// `f2f32(f2fmp(a))` `a` (nir_opt_algebraic.py:1991) after vars_to_ssa,
/// the identity folds and DCE, before nir_opt_varyings (nir_fs.rs
/// `kept_whole`). fsload_cancel1-9 are byte-equal on main; fsload_cancel10
/// and 11 are a constructor of the varying's lanes alone (`.v2`).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn a_conversion_the_link_undoes_keeps_the_lanes_read_as_mesa_26_2_1() {
    let cases = [
        ("fsload_cancel1", td!("fsload_cancel1.vert"), td!("fsload_cancel1.frag"), td!("fsload_cancel1.expect.json")),
        ("fsload_cancel2", td!("fsload_cancel2.vert"), td!("fsload_cancel2.frag"), td!("fsload_cancel2.expect.json")),
        ("fsload_cancel3", td!("fsload_cancel3.vert"), td!("fsload_cancel3.frag"), td!("fsload_cancel3.expect.json")),
        ("fsload_cancel4", td!("fsload_cancel4.vert"), td!("fsload_cancel4.frag"), td!("fsload_cancel4.expect.json")),
        ("fsload_cancel5", td!("fsload_cancel5.vert"), td!("fsload_cancel5.frag"), td!("fsload_cancel5.expect.json")),
        ("fsload_cancel6", td!("fsload_cancel6.vert"), td!("fsload_cancel6.frag"), td!("fsload_cancel6.expect.json")),
        ("fsload_cancel7", td!("fsload_cancel7.vert"), td!("fsload_cancel7.frag"), td!("fsload_cancel7.expect.json")),
        ("fsload_cancel8", td!("fsload_cancel8.vert"), td!("fsload_cancel8.frag"), td!("fsload_cancel8.expect.json")),
        ("fsload_cancel9", td!("fsload_cancel9.vert"), td!("fsload_cancel9.frag"), td!("fsload_cancel9.expect.json")),
        (
            "fsload_cancel10",
            td!("fsload_cancel10.vert"),
            td!("fsload_cancel10.frag"),
            td!("fsload_cancel10.expect.json"),
        ),
        (
            "fsload_cancel11",
            td!("fsload_cancel11.vert"),
            td!("fsload_cancel11.frag"),
            td!("fsload_cancel11.expect.json"),
        ),
    ];
    let failed: Vec<String> = cases
        .iter()
        .filter_map(|&(name, vs, fs, json)| {
            std::panic::catch_unwind(|| check_linked_for(name, vs, fs, json)).err().map(|e| {
                format!("{name}: {}", e.downcast_ref::<String>().map_or("", |s| s.lines().next().unwrap_or("")))
            })
        })
        .collect();
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), cases.len(), failed.join("\n"));
}

/// A colour store keeps a varying whole only when the lanes it writes
/// hold the varying beside another value (a constant, another varying, an
/// fp16 operation's lane): `f2f32` then reads a vector, not the `f2fmp`.
/// Lanes of the varying alone, through a constructor, are one swizzle of
/// its `f2fmp`, which the link cancels (nir_fs.rs `colour_keeps_whole`):
/// fsload_ctor1 keeps the lanes read; fsload_ctor3 (the constructor
/// stored whole), fsload_ctor4 (`t.xz`, a lane beside a constant) and
/// fsload_ctor5 (two varyings) keep them whole.
#[test]
fn a_colour_store_keeps_a_varying_whole_by_the_lanes_it_writes_as_mesa_26_2_1() {
    let cases = [
        ("fsload_ctor1", td!("fsload_ctor1.vert"), td!("fsload_ctor1.frag"), td!("fsload_ctor1.expect.json")),
        ("fsload_ctor3", td!("fsload_ctor3.vert"), td!("fsload_ctor3.frag"), td!("fsload_ctor3.expect.json")),
        ("fsload_ctor4", td!("fsload_ctor4.vert"), td!("fsload_ctor4.frag"), td!("fsload_ctor4.expect.json")),
        ("fsload_ctor5", td!("fsload_ctor5.vert"), td!("fsload_ctor5.frag"), td!("fsload_ctor5.expect.json")),
    ];
    let failed: Vec<String> = cases
        .iter()
        .filter_map(|&(name, vs, fs, json)| {
            std::panic::catch_unwind(|| check_linked_for(name, vs, fs, json)).err().map(|e| {
                format!("{name}: {}", e.downcast_ref::<String>().map_or("", |s| s.lines().next().unwrap_or("")))
            })
        })
        .collect();
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), cases.len(), failed.join("\n"));
}

/// Two lanes of equal value: Mesa's link keeps the first in the layout's
/// order and reads the other from it (`deduplicate_outputs`,
/// nir_opt_varyings.c:3253-3420). fsload_dup's `a.z` is `a.x` (`.v2`, two
/// stores); fsload_dup_swz's q is p swizzled, so q.x is read from p.y
/// (`.v2`, one `V2F32_TO_V2F16`).
#[test]
fn equal_varying_lanes_are_merged_as_mesa_26_2_1() {
    check_linked_for("fsload_dup", td!("fsload_dup.vert"), td!("fsload_dup.frag"), td!("fsload_dup.expect.json"));
    let (vs, fs, json) = (td!("fsload_dup_swz.vert"), td!("fsload_dup_swz.frag"), td!("fsload_dup_swz.expect.json"));
    check_linked_for("fsload_dup_swz", vs, fs, json);
    /* equal on both sides of a vertex `if` (Mesa compares the stores
     * block by block, nir_opt_varyings.c:3150-3160) */
    let (vs, fs, json) = (td!("fsload_dup_if.vert"), td!("fsload_dup_if.frag"), td!("fsload_dup_if.expect.json"));
    check_linked_for("fsload_dup_if", vs, fs, json);
    /* a lane written before or after the `if`, equal to one it writes
     * alike (the outputs are stored at the shader's end) */
    for (name, vs, fs, json) in [
        ("fsload_dup_if2", td!("fsload_dup_if2.vert"), td!("fsload_dup_if2.frag"), td!("fsload_dup_if2.expect.json")),
        ("fsload_dup_if3", td!("fsload_dup_if3.vert"), td!("fsload_dup_if3.frag"), td!("fsload_dup_if3.expect.json")),
        ("fsload_dup_if4", td!("fsload_dup_if4.vert"), td!("fsload_dup_if4.frag"), td!("fsload_dup_if4.expect.json")),
    ] {
        check_linked_for(name, vs, fs, json);
    }
    /* a join of two values in both: refused, not merged (its vertex
     * words are not this back end's) */
    let (vs, fs, json) = (td!("fsload_dup_phi.vert"), td!("fsload_dup_phi.frag"), td!("fsload_dup_phi.expect.json"));
    refused_or_compared("fsload_dup_phi", vs, fs, json);
}

/// dEQP's result check over lanes the link merged (nir_fs.rs
/// `convert_inputs16`). A varying whose lanes read are all one lane is one
/// conversion (deqp_varylink_swz_xx, byte-equal in
/// tests/mali_deqp_e/mali_deqp_varylink.rs). Equal lanes beside another lane read
/// (`in0.xxy`) are the distinct lanes' conversions, the merged lane read
/// from its first one's (deqp_varylink2_swz_mixed, mediump_vec4_abba, byte-equal in
/// tests/mali_deqp_e/mali_deqp_varylink2.rs): the fragment shader compiles. Equal lanes
/// of two varyings have no reference: the fragment shader is refused by
/// name, and compiles where the vertex shader stores no equal lanes.
#[test]
fn merged_lanes_of_a_result_check_without_a_reference_are_refused() {
    const VS_XYZ: &str = "attribute highp vec4 p; attribute mediump vec3 in0; varying mediump vec3 out0; void main(){ out0 = in0; gl_Position = p; }";
    const VS_XXY: &str = "attribute highp vec4 p; attribute mediump vec3 in0; varying mediump vec3 out0; void main(){ out0 = in0.xxy; gl_Position = p; }";
    const FS_ONE: &str = "precision mediump float; bool isOk (vec3 a, vec3 b, float eps) { return all(lessThanEqual(abs(a-b), (eps*abs(b) + eps))); } varying vec3 out0; uniform vec3 ref_out0; void main(){ bool RES = isOk(out0, ref_out0, 0.05); gl_FragColor = vec4(RES, RES, RES, 1.0); }";
    const VS_APART: &str = "attribute highp vec4 p; attribute mediump vec4 in0; varying mediump vec2 out0; varying mediump vec2 out1; void main(){ out0 = in0.xy; out1 = in0.zw; gl_Position = p; }";
    const VS_SAME: &str = "attribute highp vec4 p; attribute mediump vec4 in0; varying mediump vec2 out0; varying mediump vec2 out1; void main(){ out0 = in0.xy; out1 = in0.xy; gl_Position = p; }";
    const FS_TWO: &str = "precision mediump float; bool isOk (vec4 a, vec4 b, float eps) { return all(lessThanEqual(abs(a-b), (eps*abs(b) + eps))); } varying vec2 out0; varying vec2 out1; uniform vec4 ref_out0; void main(){ bool RES = isOk(vec4(out0, out1), ref_out0, 0.05); gl_FragColor = vec4(RES, RES, RES, 1.0); }";
    let _k = store::test_keep();
    let compile = |vs: &str, fs: &str| {
        let consts = store::with_scratch(|s| super::fs_constants(vs.as_bytes(), fs.as_bytes(), s))
            .expect("the scratch arena is free")
            .expect("the vertex shader's constant lanes")
            .unwrap_or_default();
        store::with_scratch(|s| super::compile_fs_for_vs(fs.as_bytes(), consts, s, store::keep()).map(|_| ()))
            .expect("the scratch arena is free")
    };
    compile(VS_XYZ, FS_ONE).unwrap_or_else(|e| panic!("xyz: the fragment shader is refused: {e:?}"));
    compile(VS_XXY, FS_ONE).unwrap_or_else(|e| panic!("xxy: the fragment shader of merged lanes is refused: {e:?}"));
    compile(VS_APART, FS_TWO)
        .unwrap_or_else(|e| panic!("two varyings: the fragment shader of lanes apart is refused: {e:?}"));
    match compile(VS_SAME, FS_TWO) {
        Err(CompileError::BackEnd(codegen::BackEndError::Mali(e))) => {
            assert!(MaliError::GAPS.contains(&e), "two varyings: refused by {e:?}, not a gap")
        }
        Err(e) => panic!("two varyings: neither compiled nor refused by a gap: {e:?}"),
        Ok(()) => println!("two varyings: the fragment shader of merged lanes compiles"),
    }
}

const SEL_U_FAU65: &str = td!("sel_u_fau65.vert");
const SEL_U_FAU130: &str = td!("sel_u_fau130.vert");
const SEL_U_REBALANCE: &str = td!("sel_u_rebalance.vert");
/// sel_u_rebalance's shape with a leaf from a local assigned once and read
/// once, which do_tree_grafting puts into the tree: a sum, so the grafted
/// right-hand side is part of the reduction GLSL rebuilds (glsl.rs `dsw`).
const REBALANCE_GRAFT: &str =
    "attribute vec4 p; void main(){ float t = p.x + p.y; gl_Position = vec4(t + p.z + p.w, p.yzw); }";
const PASSTHROUGH_VS: &str = SAMPLE_VS;
const INTERP_FS: &str = SAMPLE_FS;

/// The uniform population: every case drawn on the shim with
/// `drm_shim_ref.sh run ... --uniform-values` (Mesa 26.2.1 on drm-shim,
/// the work3 build of 2026-10-19), its programs extracted by
/// `pan_ref_diff.py extract --draw` (name, VS, FS, expect.json).
const UNIFORM_POPULATION: [(&str, &str, &str, &str); 25] = [
    ("sel_u_ctl", td!("ctl_uniforms.vert"), TRI_FS, td!("sel_u_ctl.expect.json")),
    ("sel_u_mat4", td!("ctl_mat4.vert"), TRI_FS, td!("sel_u_mat4.expect.json")),
    ("sel_u_vecmat", td!("sel_u_vecmat.vert"), TRI_FS, td!("sel_u_vecmat.expect.json")),
    ("sel_u_offset", td!("sel_u_offset.vert"), TRI_FS, td!("sel_u_offset.expect.json")),
    ("sel_u_color", TRI_VS, td!("sel_u_color.frag"), td!("sel_u_color.expect.json")),
    ("sel_u_mix", PASSTHROUGH_VS, td!("sel_u_mix.frag"), td!("sel_u_mix.expect.json")),
    ("sel_u_cse", td!("sel_u_cse.vert"), TRI_FS, td!("sel_u_cse.expect.json")),
    ("sel_u_float_vec4", td!("sel_u_float_vec4.vert"), TRI_FS, td!("sel_u_float_vec4.expect.json")),
    ("sel_u_vec3_float", td!("sel_u_vec3_float.vert"), TRI_FS, td!("sel_u_vec3_float.expect.json")),
    ("sel_u_float_mat4", td!("sel_u_float_mat4.vert"), TRI_FS, td!("sel_u_float_mat4.expect.json")),
    ("sel_u_zw", td!("sel_u_zw.vert"), TRI_FS, td!("sel_u_zw.expect.json")),
    ("sel_u_yz", td!("sel_u_yz.vert"), TRI_FS, td!("sel_u_yz.expect.json")),
    ("sel_u_hole", td!("sel_u_hole.vert"), TRI_FS, td!("sel_u_hole.expect.json")),
    ("sel_u_vec2", td!("sel_u_vec2.vert"), TRI_FS, td!("sel_u_vec2.expect.json")),
    ("sel_u_two_attr", td!("sel_u_two_attr.vert"), TRI_FS, td!("sel_u_two_attr.expect.json")),
    ("sel_u_attr_fma", td!("sel_u_attr_fma.vert"), TRI_FS, td!("sel_u_attr_fma.expect.json")),
    ("sel_u_whole", td!("sel_u_whole.vert"), TRI_FS, td!("sel_u_whole.expect.json")),
    ("sel_u_w", td!("sel_u_w.vert"), TRI_FS, td!("sel_u_w.expect.json")),
    ("sel_u_unused", td!("sel_u_unused.vert"), TRI_FS, td!("sel_u_unused.expect.json")),
    ("sel_u_repair_alpha", TRI_VS, td!("sel_u_repair_alpha.frag"), td!("sel_u_repair_alpha.expect.json")),
    ("sel_u_mvp_varying", td!("sel_u_mvp_varying.vert"), INTERP_FS, td!("sel_u_mvp_varying.expect.json")),
    ("sel_u_fma_const", td!("sel_u_fma_const.vert"), TRI_FS, td!("sel_u_fma_const.expect.json")),
    ("sel_u_cse_alu", td!("sel_u_cse_alu.vert"), TRI_FS, td!("sel_u_cse_alu.expect.json")),
    ("sel_u_fold", td!("sel_u_fold.vert"), TRI_FS, td!("sel_u_fold.expect.json")),
    ("sel_u_fau64", td!("sel_u_fau64.vert"), TRI_FS, td!("sel_u_fau64.expect.json")),
];

#[test]
fn the_uniform_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    let mut regions = 0;
    for (name, vs, fs, json) in UNIFORM_POPULATION {
        regions += 2 + region(json, "vs.varying").is_some() as usize;
        if let Err(e) = std::panic::catch_unwind(|| check_program(vs, fs, json)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), UNIFORM_POPULATION.len(), failed.join("\n"));
    /* the population: 25 programs, 52 regions (sel_u_mix and
     * sel_u_mvp_varying have a varying program) */
    assert_eq!((UNIFORM_POPULATION.len(), regions), (25, 52), "(programs, regions) compared");
}

/// The productions the vertex program builder's code can make
/// ([`super::nir::Prod`]), each referenced by a case of the populations: a
/// new production fails here until a shim case draws it.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn the_uniform_population_is_referenced() {
    let mut seen = 0u32;
    for src in vs_reference_sources() {
        seen |= prods(src);
    }
    /* the compaction controls, built for their programs (cmp_*.expect.json) */
    for (vs, fs) in [(td!("cmp_vs4.vert"), td!("cmp_b.frag")), (td!("cmp_vs2x4.vert"), td!("cmp_axby.frag"))] {
        let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("the fragment shader compiles");
        let pr = super::fragment_reads(&f.info.shader()).expect("the record's moved expressions encode");
        seen |= module_facts_for(SHC_STAGE_VERTEX, vs, Some(pr.reads())).0;
    }
    let missing: Vec<_> = super::nir::Prod::ALL.iter().filter(|p| seen & (1 << **p as u32) == 0).collect();
    assert!(missing.is_empty(), "no reference draws {missing:?}");
}

/// The selection's rows (emit.rs `ROWS`, `bi_emit_alu`'s cases) are exactly
/// the ones the references draw, the vertex stage's and the fragment
/// graph's: a row no reference has fails here.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn the_selection_rows_are_the_references() {
    let mut seen: Vec<super::emit::Row> = Vec::new();
    for src in vs_reference_sources() {
        let _k = store::test_keep();
        store::with_scratch(|s| {
            let l = codegen::lower_source(SHC_STAGE_VERTEX, src.as_bytes(), &[], s).expect("the front end takes it");
            let vs = super::nir::build(&l.module, s, None, &[], &|_| false).expect("the vertex program");
            for &id in &vs.order[..vs.len] {
                let nd = vs.nodes[id as usize];
                if let super::nir::Kind::Alu(op) = nd.kind {
                    let row = super::emit::Row { op, bits: nd.bits, width: nd.width };
                    if !seen.contains(&row) {
                        seen.push(row);
                    }
                }
            }
        })
        .expect("the scratch arena is free");
    }
    /* the fragment populations, through the graph (nir_fs.rs) */
    let mut fs_rows = 0u128;
    for src in fs_reference_sources() {
        let _k = store::test_keep();
        fs_rows |= store::with_scratch(|s| {
            let l = codegen::lower_source(SHC_STAGE_FRAGMENT, src.as_bytes(), &[], s).expect("the front end takes it");
            let text = s.alloc_str(src).expect("room");
            let st = crate::shaderc::online::sema::Stage::Fragment;
            let decls = crate::shaderc::online::reflect::interface(s, st, text).expect("the interface");
            let fs = super::FsPrecision::of(&l.module, text, s).expect("the precision");
            super::compile_module_on(&l.module, decls.uniforms, fs, None, &[], None, s).expect("compiles").rows
        })
        .expect("the scratch arena is free");
    }
    for (i, r) in super::emit::ROWS.iter().enumerate() {
        if fs_rows & (1u128 << i) != 0 && !seen.contains(&r.0) {
            seen.push(r.0);
        }
    }
    let rows: Vec<_> = super::emit::ROWS.iter().map(|r| r.0).collect();
    let unknown: Vec<_> = seen.iter().filter(|r| !rows.contains(r)).collect();
    let undrawn: Vec<_> = rows.iter().filter(|r| !seen.contains(r)).collect();
    assert!(
        unknown.is_empty() && undrawn.is_empty(),
        "drawn but not a row: {unknown:?}; a row nothing draws: {undrawn:?}"
    );
}

/// The fragment shaders of the references: the samples and the fragment
/// populations.
#[cfg(not(feature = "report-es2"))]
fn fs_reference_sources() -> Vec<&'static str> {
    let mut srcs: Vec<&str> = vec![TRI_FS, TV_FS, SAMPLE_FS];
    srcs.extend(POPULATION.iter().map(|c| c.2));
    srcs.extend(UNIFORM_POPULATION.iter().map(|c| c.2));
    srcs.extend(FRAGMENT_VARYING_POPULATION.iter().map(|c| c.2));
    srcs.extend(FS_CONST_POPULATION.iter().map(|c| c.2));
    srcs.extend(FS_NEG_POPULATION.iter().map(|c| c.2));
    srcs.extend(FS_ABS_POPULATION.iter().map(|c| c.2));
    srcs.extend(HIGHP_POPULATION.iter().map(|c| c.2));
    srcs.extend(S4_POPULATION.iter().map(|c| c.2));
    srcs.extend(S5_POPULATION.iter().map(|c| c.2));
    /* a highp `!=` of floats and of an int (the 32-bit `fneu_pan` and
     * `ine_pan` rows, [`the_highp_not_equal_compares_are_byte_equal_to_mesa_26_2_1`]) */
    srcs.extend([td!("deqp_misc_cmp_fne_hp.frag"), td!("deqp_misc_cmp_ine0_hp.frag")]);
    /* the constant coordinate and the run-time index (#32 (b)) */
    srcs.extend([td!("tex_coord_const.frag"), td!("vtl_fs.frag"), td!("uniidx_d.frag"), td!("uniidx_i.frag")]);
    /* a mediump computed coordinate (plan #153 texcoord) */
    srcs.push(td!("case121.frag"));
    /* two look-ups, the blue lane alone (case 2's texture2) */
    srcs.push(td!("texmore_2.frag"));
    /* varying lanes from no attribute, the colour's lane shapes (#33) */
    srcs.extend(VARYCONST_POPULATION.iter().map(|c| c.2));
    srcs.extend(UNIARRAY_POPULATION.iter().map(|c| c.2));
    srcs.extend(ALU_POPULATION.iter().map(|c| c.2));
    srcs.extend(DERIV_POPULATION.iter().map(|c| c.2));
    srcs.extend(FSVEC_POPULATION.iter().map(|c| c.2));
    /* locals at a run-time index, case 80 (the store tree's `inot`) */
    srcs.extend(INDEXLOCAL_POPULATION.iter().map(|c| c.2));
    /* gl_FragCoord by precision class, case 192's uniform twin and the
     * rounded mediump constant (plan #153 frame-cull) */
    srcs.extend(FRAG_COORD_POPULATION.iter().map(|c| c.1));
    srcs.extend([td!("algfold_192_predlive.frag"), td!("mixprec_hello.frag")]);
    /* integer and boolean values, run-time vec4 array reads (#33) */
    srcs.extend(INTBOOL_POPULATION.iter().map(|c| c.2));
    /* `!bvec4(v)` of mediump lanes, the 16-bit `inot` of two lanes (plan
     * #402 proto-fsint3b) */
    srcs.push(td!("deqp_fsint3_fn_arr_local_bool.frag"));
    srcs.extend(UNITYPE_POPULATION.iter().map(|c| c.2));
    /* the loops Mesa keeps (#33) */
    srcs.extend(LOOP_POPULATION.iter().map(|c| c.2));
    /* a 2D array's size, look-up and fetch (case 42, #33) */
    srcs.push(include_str!("../../../../tools/shaders/es300/array.frag"));
    /* the sizes of a 2D texture and an array with no look-up (case 46), a
     * 3D texture's size, look-ups and fetch (cases 48 and 206, #33) */
    srcs.extend([td!("texmore_46.frag"), td!("texmore_48.frag")]);
    /* the `if`s Mesa flattens into selects, and the ones it keeps (#33) */
    srcs.extend(CFLOW_FLATTEN.iter().map(|c| c.2));
    srcs.extend(CFLOW_BRANCH.iter().map(|c| c.2));
    /* glmark2's fragment arithmetic (plan #367; tests/mali_fs_arith.rs) */
    srcs.extend(GM2_FS_ARITH);
    srcs.push(td!("gm2_fsarith_2.frag"));
    /* dEQP's integer and boolean fragment shapes (plan #377 lower-intval-1;
     * tests/mali_deqp_c/mali_deqp_intval.rs): `^^` of two compares draws the 16-bit
     * `ixor` row, `all(bvec == bvec)` and `int(bool)` the 16-bit equality
     * and the widened `b2i32` */
    srcs.extend([td!("deqp_intval_opfs_logical_xor.frag"), td!("deqp_intval_reslib_mixed_fs.frag")]);
    /* `vec2(bvec2(v))`: the two-lane fp16 `b2f` (plan #402 fix-irindex;
     * tests/mali_deqp_c/mali_deqp_irindex.rs) */
    srcs.push(td!("deqp_irindex_b2f16_pair.frag"));
    /* `ceil(v.yzwx)`: the two-lane fp16 `fceil` (plan #494
     * fix-c1-fbuiltinpair; tests/mali_c1_fbuiltinpair.rs) */
    srcs.push(td!("deqp_fclres_ceil_vec4_mp.frag"));
    srcs
}

/// The mediump glmark2 fragment arithmetic references (docs/notes/
/// mali-fs-arith.md; byte-compared by tests/mali_fs_arith.rs): their rows
/// and productions, with the highp gm2_fsarith_2's rows.
const GM2_FS_ARITH: [&str; 9] = [
    td!("gm2_fsmisc_1.frag"),
    td!("gm2_fsmisc_2.frag"),
    td!("gm2_fsmisc_3.frag"),
    td!("gm2_fsmisc_4.frag"),
    td!("gm2_fsmisc_5.frag"),
    td!("gm2_fsmisc_6.frag"),
    td!("gm2_fsmisc_7.frag"),
    td!("gm2_fsmisc_8.frag"),
    td!("gm2_fsarith_1.frag"),
];

/// The vertex shaders of the references: the populations, the samples, the
/// point size and the constant product cases.
#[cfg(not(feature = "report-es2"))]
fn vs_reference_sources() -> Vec<&'static str> {
    let mut srcs: Vec<&str> = UNIFORM_POPULATION.iter().map(|c| c.1).collect();
    srcs.extend(POPULATION.iter().map(|c| c.1));
    srcs.extend(VARYING_POPULATION.iter().map(|c| c.1));
    srcs.extend([TRI_VS, TV_VS, SAMPLE_VS]);
    /* the point size cases (pan_shc's references) */
    srcs.extend([td!("ctl_psiz.vert"), td!("ctl_psiz_const.vert"), POINTS_VS]);
    /* the constant products (pan_shc's references) */
    srcs.extend([
        td!("cmul_m075.vert"),
        td!("cmul_mneg.vert"),
        td!("cmul_m2.vert"),
        td!("cdiv_d2.vert"),
        td!("cmul_negprod.vert"),
    ]);
    /* the vertex look-ups (the shim's, #32), the cube's among them */
    srcs.extend([td!("tex_vs_lod.vert"), td!("tex_vs_zero.vert"), td!("cube_vs.vert")]);
    srcs.extend([td!("case149_vstexconst.vert"), td!("case149_vstexconst_s.vert")]);
    /* the constant cube direction (case 101), several look-ups (case 149) */
    srcs.extend([td!("vslookup_101_cubelod.vert"), td!("case149_vsunits.vert"), td!("vslookup_149_rank.vert")]);
    srcs.extend(UNITYPE_POPULATION.iter().map(|c| c.1));
    /* the vertex compares, reductions and clamps (cases 86 and 182) */
    srcs.extend([td!("vsarith_86_anyall.vert"), td!("vsarith_182_fsat.vert"), td!("vsarith_182_fsatfolded.vert")]);
    /* vertex abs/floor and the flattened if (cases 181 and 188) */
    srcs.extend([td!("vsarith_181_fmactrl.vert"), td!("vsarith_188_predif.vert")]);
    /* an ivec3 uniform's compare against zero, the `umax` chain (plan #387
     * intval-vs16, vs16-2) */
    srcs.push(td!("deqp_vs16ref_uapi_ivec3.vert"));
    srcs
}

/* ---- vertex compares, any/all and clamps (#33, cases 86 and 182) ---- */

/// gl_test case 86 (tools/shaders/es100/anyall.vert): `all(equal(a_uv,
/// vec2(0.0)))` is one `FCMP_OR.f32.eq.f1` of `|y| + |x|` against 0, and
/// `any(greaterThan(a_n, vec3(0.5)))` one `FCMP_OR.f32.lt.f1` of 0.5
/// against `max(max(z, x), y)` (nir_opt_algebraic.py:1213, :1178, :1150;
/// docs/notes/mali-vs-compare-clamp.md section 2): both IDVS programs and
/// the fragment's the shim's to the byte (vsarith_86_anyall.expect.json,
/// the `.v2` and `.v3` attribute loads among them).
#[test]
fn a_vertex_any_and_all_over_vectors_is_byte_equal_to_mesa_26_2_1() {
    check_linked(td!("vsarith_86_anyall.vert"), td!("vsarith_86_anyall.frag"), td!("vsarith_86_anyall.expect.json"));
}

/// gl_test case 182's control (tools/shaders/gltest/fsat_vs_ctrl.vert):
/// `min(max(q, 0), 1)` is `FADD.clamp_0_1` of the uniform, `max(q, 0)`'s
/// other use `FADD.clamp_0_inf`, and the bounds 0.8 and 0.2 `FMIN`/`FMAX`
/// carrying the `.clamp_0_1` of the 0/1 side, the bound a `MOV` of its FAU
/// word: every lane flat, the program pair the shim's to the byte
/// (vsarith_182_fsat.expect.json, traced with every uniform 0; section 3
/// of the note).
#[test]
fn a_vertex_saturate_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs) = (td!("vsarith_182_fsat.vert"), td!("vsarith_182_fsat.frag"));
    check_linked_for("182 fsat", vs, fs, td!("vsarith_182_fsat.expect.json"));
    let (v, _) = compile_linked(vs, fs);
    assert!(v.info.fau.contains(&FauWord::Constant(0x3f4c_cccd)), "the bound 0.8: {:?}", v.info.fau);
    assert!(v.info.fau.contains(&FauWord::Constant(0x3e4c_cccd)), "the bound 0.2: {:?}", v.info.fau);
}

/// Case 182's folded form (fsat_vs_folded.vert): the four spellings of a
/// saturate, `clamp(x, 0, 1)`, `min(max(q, 0), 1)`, `max(min(a, 1), 0)`
/// and `min(1, max(0, a - 1.1))`, each one `FADD.f32.clamp_0_1`, the last
/// the clamp folded into the sum's own `FADD` (vsarith_182_fsatfolded.expect.json).
#[test]
fn a_vertex_folded_saturate_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs) = (td!("vsarith_182_fsatfolded.vert"), td!("vsarith_182_fsatfolded.frag"));
    check_linked_for("182 fsatfolded", vs, fs, td!("vsarith_182_fsatfolded.expect.json"));
    let (v, _) = compile_linked(vs, fs);
    assert!(v.info.fau.contains(&FauWord::Constant(0xbf8c_cccd)), "the addend -1.1: {:?}", v.info.fau);
}

/// The reductions no reference draws stay refused, at the arithmetic
/// gap, rather than guessed: `any` of a four-lane compare, `all` over
/// three lanes, `any` read in another lane order than the reference's. (A
/// mediump `max` or `min` of two computed operands is compiled now:
/// tests/mali_c1_vminmax.rs.)
#[test]
fn vertex_reductions_and_bounds_no_reference_draws_are_refused() {
    for src in [
        "attribute vec4 p; varying vec4 v; void main(){ gl_Position = p; v = vec4(any(greaterThan(p, vec4(0.5))) ? 1.0 : 0.0); }",
        "attribute vec4 p; attribute vec3 n; varying vec4 v; void main(){ gl_Position = p; v = vec4(all(equal(n, vec3(0.0))) ? 1.0 : 0.0); }",
        "attribute vec4 p; attribute vec3 n; varying vec4 v; void main(){ gl_Position = p; v = vec4(any(greaterThan(n.zyx, vec3(0.5))) ? 1.0 : 0.0); }",
        "attribute vec4 p; attribute vec2 n; varying vec4 v; void main(){ gl_Position = p; v = vec4(any(greaterThan(n, vec2(0.5))) ? 1.0 : 0.0); }",
    ] {
        refused_or_compiles(SHC_STAGE_VERTEX, src);
    }
}

/* ---- vertex abs/floor and the if-converted vertex if (#33, cases 181
 * and 188) ---------------------------------------------------------- */

/// gl_test case 181's control (tools/shaders/gltest/fma_vs_ctrl.vert):
/// the shared product `u_a*u_b` one `FMA` with `-0`, `u_x - abs(p)` one
/// `FADD` with the `.neg.abs` modifier, `floor(p*4.0)` one
/// `FROUND.f32.rtn`; every lane flat (docs/notes/mali-vs-abs-if.md,
/// vsarith_181_fmactrl.expect.json, traced with every uniform 0).
#[test]
fn a_vertex_abs_and_floor_are_byte_equal_to_mesa_26_2_1() {
    let (vs, fs) = (td!("vsarith_181_fmactrl.vert"), td!("vsarith_181_fmactrl.frag"));
    check_linked_for("181 fmactrl", vs, fs, td!("vsarith_181_fmactrl.expect.json"));
}

/// gl_test case 221 (instmix, driver/tools/pvrlab/gl_test_instmix.inc):
/// `mod(id, 2.0) - 0.5` of `id = float(gl_InstanceID)` and `floor(id *
/// 0.5) - 0.5`, scaled into `pos.xy * 0.5 + cell`
/// (vsfma_221_instmix.expect.json, `--instances 4 --divisors 0,1,3`).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn case_221_instmix_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs) = (td!("vsfma_221_instmix.vert"), td!("vsfma_221_instmix.frag"));
    check_linked_for("221 instmix", vs, fs, td!("vsfma_221_instmix.expect.json"));
}

/* ---- the vertex matrix term by 1.0 (glmark2's `M * vec4(p, 1.0)`,
 * docs/notes/mali-vs-constant-products.md) ------------------------- */

/// S1: `M * vec4(p, 1.0)`'s last term is `fadd(acc, c3)`, the sum first
/// and the column second, four `FADD.f32 r, r^, u.w` (vsfold_one,
/// glmark2's bump-51d0), in the varying program too (vsfold_normal's
/// `vec3(NormalMatrix * vec4(normal, 1.0))`), and through a struct of
/// matrices (vsfold_mvstruct, the corpus's es100/mvstruct.vert, traced
/// with every uniform 0).
#[test]
fn a_vertex_matrix_product_with_a_w_of_one_is_byte_equal_to_mesa_26_2_1() {
    check_linked(td!("vsfold_one.vert"), td!("vsfold_one.frag"), td!("vsfold_one.expect.json"));
    let (vs, fs) = (td!("vsfold_normal.vert"), td!("vsfold_normal.frag"));
    check_linked(vs, fs, td!("vsfold_normal.expect.json"));
    let (vs, fs) = (td!("vsfold_mvstruct.vert"), td!("vsfold_mvstruct.frag"));
    check_linked_for("mvstruct", vs, fs, td!("vsfold_mvstruct.expect.json"));
}

/* ---- vertex fract, inversesqrt and sqrt (glmark2's `fract`,
 * `normalize` and `length`) ------------------------------------------ */

/// `fract(a)` is `fadd(a, fneg(ffloor(a)))` (nir_opt_algebraic.py's
/// `lower_ffract`, then `lower_fsub`), lowered on the vector before it is
/// scalarised: the four `FROUND.f32.rtn` made first, each `FADD.f32 a,
/// r.neg` after, which the pressure schedule interleaves with the stores
/// (vsarith_fract); `inversesqrt` one `FRSQ.f32` (vsarith_vrcp, beside
/// `1.0 / x`'s `FRCP.f32`).
#[test]
fn a_vertex_fract_and_inversesqrt_are_byte_equal_to_mesa_26_2_1() {
    check_linked(td!("vsarith_fract.vert"), td!("vsarith_fract.frag"), td!("vsarith_fract.expect.json"));
    check_linked(td!("vsarith_vrcp.vert"), td!("vsarith_vrcp.frag"), td!("vsarith_vrcp.expect.json"));
}

/// `sqrt` is `frcp(frsq(a))` (`lower_fsqrt`): vsarith_length's vertex
/// programs, `FRSQ.f32` then `FRCP.f32` and the four equal varying lanes
/// of `vec4(length(a.xyz))` one stored lane, are Mesa's. Its fragment
/// program, which reads that one lane for all four, is not compared: its
/// `ATEST` reads `r0.h1` where the reference reads `r0.h0`.
#[test]
fn a_vertex_sqrt_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs) = (td!("vsarith_length.vert"), td!("vsarith_length.frag"));
    let (v, _) = compile_linked(vs, fs);
    check_vs_stage(&v, vs, fs, td!("vsarith_length.expect.json"), VIEWPORT_64X64);
}

/* ---- the vertex fused multiply-add outside a uniform matrix's term
 * (glmark2's `cross` and `P * M * v`, docs/notes/mali-vs-fma.md) ---- */

/// `cross(n, t)`: the front end's `ffma(n.yzx, t.zxy, fneg(fmul(n.zxy,
/// t.yzx)))` is what Mesa's late fusion makes of GLSL's `a.yzx * b.zxy -
/// a.zxy * b.yzx`, one `FMA.f32 .., 0x0.neg` and one `FMA.f32 .., r^.neg`
/// a lane (vsfma_cross, glmark2's bump-normals-tangent shape).
#[test]
fn a_vertex_cross_product_is_byte_equal_to_mesa_26_2_1() {
    check_linked(td!("vsfma_cross.vert"), td!("vsfma_cross.frag"), td!("vsfma_cross.expect.json"));
}

/// `projection * modelview * v`, `v` a local `vec4(p, 1.0)`: Mesa
/// computes `modelview * v` first (its `w` term an `FADD` of column 3,
/// as `M * vec4(p, 1.0)`), then `projection` times that, 32 `FMA.f32` and
/// 4 `FADD.f32` (vsfma_chain, glmark2's ideas shape). The shared product
/// of case 181's control stays one unfused `FMA` with its users apart
/// (vsfma_fma_vs_ctrl, the program of vsarith_181_fmactrl drawn with
/// gl_ref.py's uniform values).
#[test]
fn a_vertex_matrix_times_matrix_times_vector_is_byte_equal_to_mesa_26_2_1() {
    check_linked(td!("vsfma_chain.vert"), td!("vsfma_chain.frag"), td!("vsfma_chain.expect.json"));
    let (vs, fs) = (td!("vsfma_fma_vs_ctrl.vert"), td!("vsfma_fma_vs_ctrl.frag"));
    check_linked(vs, fs, td!("vsfma_fma_vs_ctrl.expect.json"));
}

/// The matrix terms by 1.0 or -1.0 no reference of this walk draws stay
/// refused: a `w` of -1.0, a `z` of 1.0. (`vec4(p.xy, 0.0, 1.0)`, S2, is
/// tests/mali_arith_const.rs's gm2_arithconst_1 and _2.)
#[test]
fn vertex_matrix_terms_no_reference_draws_are_refused() {
    for src in [
        "attribute vec3 p; uniform mat4 m; void main(){ gl_Position = m * vec4(p, -1.0); }",
        "attribute vec2 p; uniform mat4 m; void main(){ gl_Position = m * vec4(p, 0.0, -1.0); }",
        "attribute vec2 p; attribute float q; uniform mat4 m; void main(){ gl_Position = m * vec4(p, 1.0, q); }",
    ] {
        refused_or_compiles(SHC_STAGE_VERTEX, src);
    }
}

/// gl_test case 188 (tools/shaders/gltest/predif_vs_uni.vert): the vertex
/// `if` over `u_x > 0.0` flattened, both sides computed, the compare one
/// `FCMP_OR.f32.lt.m1` with the 0 on the left, one `CSEL.u32.eq` per lane
/// the sides differ in, the 1.0 both store kept a stored flat lane
/// (vsarith_188_predif.expect.json, the 26 words of alu_predif).
#[test]
fn a_vertex_if_over_uniforms_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs) = (td!("vsarith_188_predif.vert"), td!("vsarith_188_predif.frag"));
    check_linked_for("188 predif", vs, fs, td!("vsarith_188_predif.expect.json"));
}

/// The vertex `if`s no reference of this walk draws stay refused at the
/// control-flow gap: a point size set apart by the sides (es100/psiz_if.vert,
/// vsarith_psiz_if's other load and store order), a look-up under the `if`,
/// a nested `if`. A varying lane one side leaves undefined
/// (es100/partial_varying.vert) is the unwritten lane's gap.
///
/// An `if` that only a varying's store keeps is refused where Mesa compiles
/// the vertex shader, for its program: alone it is the vertex shader of a
/// fragment shader that reads no varying, whose link removes the store and
/// with it the `if` (cfdead.rs; mod.rs `compile_lowered`), and the link
/// with a fragment shader that reads the varying refuses it.
#[test]
fn vertex_ifs_no_reference_draws_are_refused() {
    for (name, vs, fs, json) in [
        (
            "vsarith_partial_varying",
            td!("vsarith_partial_varying.vert"),
            td!("vsarith_partial_varying.frag"),
            td!("vsarith_partial_varying.expect.json"),
        ),
        (
            "vsarith_psiz_if",
            td!("vsarith_psiz_if.vert"),
            td!("vsarith_psiz_if.frag"),
            td!("vsarith_psiz_if.expect.json"),
        ),
    ] {
        refused_or_compared(name, vs, fs, json);
    }
    let reads_v = "precision mediump float; varying vec4 v; void main(){ gl_FragColor = v; }";
    /* 65 operations on a side, past bifrost's peephole limit of 64 (a side
     * past the GL front end's 8 is flattened: deqp_ctrlres_vs_side_over_limit) */
    let long = (2..=33).fold(String::from("float a = u + 1.0;"), |s, k| s + &format!(" a = a * u + {k}.0;"));
    let over = format!(
        "attribute vec4 p; uniform float u; varying vec4 v; void main(){{ gl_Position = p; v = p; if (u > 0.0) {{ {long} v = vec4(a); }} }}"
    );
    for src in [
        "attribute vec4 p; uniform sampler2D s; uniform float u; varying vec4 v; void main(){ gl_Position = p; if (u > 0.0) v = texture2DLod(s, p.xy, 0.0); else v = p; }",
        "attribute vec4 p; uniform float u; varying vec4 v; void main(){ gl_Position = p; v = p; if (u > 0.0) { if (u > 1.0) v = p * 2.0; } }",
        &over,
    ] {
        assert!(compile_alone(SHC_STAGE_VERTEX, src).is_ok(), "{src}: alone, the refusal waits for the link");
        linked_refused_or_compiles(src, reads_v);
    }
}

/* ---- vertex-stage look-ups (#32 (a)) ------------------------------ */

/// Case 197's vertex shader (gl_test `vtxgrid`), `texture2DLod` at a
/// uniform level: the varying program holds the look-up (only `v_color`
/// reads it), EXPLICIT with the 8.8 level computed first, the shim's
/// program to the byte (tools/mali/testdata/tex_vs_lod.expect.json,
/// `drm_shim_ref.sh run ... --uniform-values`: u_lod is 32).
#[test]
fn a_vertex_look_up_at_a_uniform_level_is_byte_equal_to_mesa_26_2_1() {
    let vs = td!("tex_vs_lod.vert");
    let (v, _) = check_program(vs, td!("tex_vs_color.frag"), td!("tex_vs_lod.expect.json"));
    assert_eq!(v.info.sampler, Some(0), "the look-up's sampler binding");
    /* the level's FAU words after the position's: u_lod, 1/16, 4096 and
     * the handle (the trace's words 8-11) */
    assert_eq!(
        v.info.fau[8..],
        [
            FauWord::Uniform { dword: 0 },
            FauWord::Constant(0x3d80_0000),
            FauWord::Constant(0x4580_0000),
            FauWord::Constant(super::nir_fs::TEX_HANDLE)
        ]
    );
}

/// The same look-up at the constant level 0.0 (`vtl_vs_grid.vert`):
/// ZERO_LOD, no level word.
#[test]
fn a_vertex_look_up_at_level_zero_is_byte_equal_to_mesa_26_2_1() {
    let (v, _) = check_program(td!("tex_vs_zero.vert"), td!("tex_vs_color.frag"), td!("tex_vs_zero.expect.json"));
    assert_eq!(v.info.sampler, Some(0));
}

/// A look-up at level 0.0 whose coordinate has one constant lane beside an
/// attribute's (case 149 step A, docs/notes/mali-vs-texture-lanes.md): the
/// constant is its FAU word moved into the staging register, the other lane
/// the attribute's in place, both IDVS programs the shim's to the byte
/// (tools/mali/testdata/case149_vstexconst.expect.json, t = 0.5, and
/// case149_vstexconst_s.expect.json, s = 0.5).
#[test]
fn a_vertex_look_up_at_a_constant_lane_is_byte_equal_to_mesa_26_2_1() {
    for (vs, fs, json) in [
        (td!("case149_vstexconst.vert"), td!("case149_vstexconst.frag"), td!("case149_vstexconst.expect.json")),
        (td!("case149_vstexconst_s.vert"), td!("case149_vstexconst_s.frag"), td!("case149_vstexconst_s.expect.json")),
    ] {
        let (v, _) = check_program(vs, fs, json);
        assert_eq!(v.info.sampler, Some(0));
        /* 0.5 and the handle after the sysvals (the reference's words 11
         * and 12; its word 13 is the pair's padding, the sampler word the
         * immediate 0x0) */
        assert_eq!(v.info.fau[11..], [FauWord::Constant(0x3f00_0000), FauWord::Constant(super::nir_fs::TEX_HANDLE)]);
    }
}

/// gl_test case 149's vertex shader (`vsunits_vs_src(16)`, tools/mali/
/// testdata/case149_vsunits.vert): sixteen `texture2DLod(u_sK, vec2(0.5),
/// 0.0)` weighted by `u_w[K/4]`. Each look-up reads its sampler's
/// descriptor index (handle `0x20001800 + K * 0x10001`, FAU words 28..43),
/// so the store offsets stay FAU words as Mesa's (fau.rs's histogram);
/// every region the shim's to the byte (docs/notes/mali-vs-lookups.md §3).
#[test]
fn sixteen_vertex_look_ups_are_byte_equal_to_mesa_26_2_1() {
    let (v, _) =
        check_linked(td!("case149_vsunits.vert"), td!("case149_vsunits.frag"), td!("case149_vsunits.expect.json"));
    assert_eq!(v.info.samplers, (0..16).collect::<Vec<u8>>());
    assert_eq!(v.info.sampler, Some(0));
    let mut tail = vec![FauWord::Constant(0x3f00_0000)];
    tail.extend((0..16).map(|k| FauWord::Constant(super::nir_fs::tex_handle(k))));
    assert_eq!(v.info.fau[27..], tail[..], "0.5, then the sixteen handles");
}

/// Two vertex look-ups of `u_s2` then `u_s0` out of three samplers
/// declared: each descriptor index is its sampler's rank by binding among
/// the samplers the program reads, the fragment's rule (handles
/// 0x20011801 then 0x20001800, tools/mali/testdata/
/// vslookup_149_rank.expect.json).
#[test]
fn vertex_samplers_are_ranked_by_binding_is_byte_equal_to_mesa_26_2_1() {
    let (v, _) = check_linked(
        td!("vslookup_149_rank.vert"),
        td!("vslookup_149_rank.frag"),
        td!("vslookup_149_rank.expect.json"),
    );
    assert_eq!(v.info.samplers, [0, 2], "the bindings at descriptor indices 0 and 1");
    let handles: Vec<_> = v.info.fau.iter().filter(|w| matches!(w, FauWord::Constant(c) if c >> 27 == 4)).collect();
    assert_eq!(handles, [&FauWord::Constant(0x2001_1801), &FauWord::Constant(0x2000_1800)]);
}

/// gl_test case 101's second program (tools/shaders/es100/cubelod.{vert,frag}
/// as tools/mali/testdata/vslookup_101_cubelod.*): `textureCubeLod(u_s,
/// vec3(1.0, 0.0, 0.0), u_lod)`, a direction of constants. Every lane is an
/// operand of the cube ops, an immediate (`CUBEFACE1 r0, 0x3F800000, 0x0,
/// 0x0`); the texels are a flat varying. Both IDVS programs and the
/// fragment program the shim's to the byte (docs/notes/mali-vs-lookups.md §2).
#[test]
fn a_cube_direction_of_constants_is_byte_equal_to_mesa_26_2_1() {
    let _cube = VertexCubeLookUp::hold();
    assert_eq!(include_str!("../../../../tools/shaders/es100/cubelod.vert"), td!("vslookup_101_cubelod.vert"));
    assert_eq!(include_str!("../../../../tools/shaders/es100/cubelod.frag"), td!("vslookup_101_cubelod.frag"));
    let (v, _) = check_linked(
        td!("vslookup_101_cubelod.vert"),
        td!("vslookup_101_cubelod.frag"),
        td!("vslookup_101_cubelod.expect.json"),
    );
    assert_eq!(v.info.sampler, Some(0));
    assert_eq!(
        v.info.fau[11..],
        [
            FauWord::Uniform { dword: 0 },
            FauWord::Constant(0x1fff_ffff),
            FauWord::Constant(0x3d80_0000),
            FauWord::Constant(0x4580_0000),
            FauWord::Constant(0x2000_1800)
        ]
    );
}

/* ---- the cube-map look-up (#32 (c), case 113) ---------------------- */

/// gl_test case 113's vertex shader (tools/shaders/es100/cubemap.vert as
/// tools/mali/testdata/cube_vs.vert): `textureCubeLod(u_s, u_dir, u_lod)`
/// at a uniform direction and level. The varying program holds Mesa's cube
/// descriptor sequence (`build_cube_desc`: CUBEFACE1, CUBEFACE2_V9,
/// CUBE_SSEL, CUBE_TSEL, FRCP, `FMA 0.5, r`, two `FMA.clamp_0_1` with the
/// saturates folded in, MUX.i32.bit with the mask 0x1fffffff), the 8.8
/// level, `TEX_SINGLE.cube.explicit` and, since the look-up reads no
/// attribute, the convergent varying's `FMA.f32 x, 0x0, x` per lane that
/// Mesa's link stores when it promotes the varying to flat: both IDVS
/// programs the shim's to the byte (tools/mali/testdata/cube_vs.expect.json,
/// `drm_shim_ref.sh run ... --uniform-values`: u_dir is (32, 33, 34),
/// u_lod 48).
///
/// The fragment shader is case 113's pass-through (cubelod.frag). Mesa's
/// link reads the promoted varying flat (`LD_VAR_BUF_IMM.f32 ...
/// .src_flat32 ..., 0x0` where ours interpolates, `.src_f32 ..., r61`;
/// nir_opt_varyings.c:4964-4985), a link-side promotion this back end does
/// not make yet: that one word is pinned here and every other word and
/// fact of the fragment program is equal. The picture is the same (the
/// interpolation of one value is that value).
#[test]
fn a_vertex_cube_look_up_is_byte_equal_to_mesa_26_2_1() {
    let _cube = VertexCubeLookUp::hold();
    const VS: &str = td!("cube_vs.vert");
    const FS: &str = td!("cube_vs_color.frag");
    const JSON: &str = td!("cube_vs.expect.json");
    let v = check_vs_in(VS, FS, JSON, VIEWPORT_64X64);
    assert_eq!(v.info.sampler, Some(0), "the look-up's sampler binding");
    /* the FAU words after the position's eight and the store offsets: the
     * direction and the level (words 11-14), the mask, 1/16, 4096, the
     * handle (words 15-18; the trace's) */
    assert_eq!(
        v.info.fau[11..],
        [
            FauWord::Uniform { dword: 0 },
            FauWord::Uniform { dword: 1 },
            FauWord::Uniform { dword: 2 },
            FauWord::Uniform { dword: 3 },
            FauWord::Constant(0x1fff_ffff),
            FauWord::Constant(0x3d80_0000),
            FauWord::Constant(0x4580_0000),
            FauWord::Constant(super::nir_fs::TEX_HANDLE)
        ]
    );
    let (_, var) = vs_regions(&v);
    let cube = var.iter().map(|w| text(*w)).filter(|t| t.starts_with("TEX_SINGLE")).count();
    assert_eq!(cube, 1);
    assert!(var.iter().any(|w| text(*w).starts_with("TEX_SINGLE") && text(*w).contains(".cube.explicit")));
    assert_eq!(var.iter().filter(|w| text(**w).starts_with("FMA.f32 r") && text(**w).contains(", 0x0, r")).count(), 4);
    /* the fragment program: the flat load alone */
    let f = compile_alone(SHC_STAGE_FRAGMENT, FS).expect("the fragment shader compiles");
    let rf = region(JSON, "fs.fragment").expect("fs.fragment");
    let ours = trim(&f.code);
    assert_eq!(ours.len(), rf.words.len(), "the fragment program's length");
    let differ: Vec<usize> = (0..ours.len()).filter(|&k| ours[k] != rf.words[k]).collect();
    assert_eq!(differ, [0], "only the varying load differs:\n{}", {
        let mut s = String::new();
        for k in &differ {
            s += &format!("  {k}: ours {}  mesa {}\n", text(ours[*k]), text(rf.words[*k]));
        }
        s
    });
    assert!(text(ours[0]).contains(".src_f32.") && text(ours[0]).contains(", r61^,"), "{}", text(ours[0]));
    assert!(
        text(rf.words[0]).contains(".src_flat32.") && text(rf.words[0]).contains(", 0x0,"),
        "{}",
        text(rf.words[0])
    );
    assert_facts("fs.fragment", &rf, f.info.work_reg_count, f.info.preload, &f.info.fau, VIEWPORT_64X64, &|_| 0);
}

/// The cube look-up beside the reference: a direction from an attribute
/// is divergent, so its varying is stored as it is (no
/// `FMA x, 0, x`; the shape of the reference without the level and the
/// promotion); a uniform alone stays refused (Mesa rewrites it in an order
/// this back end has no reference for, `varyings_mesa_s_link_moves_or_merges_are_refused`).
#[test]
fn a_cube_direction_from_an_attribute_is_divergent() {
    let _cube = VertexCubeLookUp::hold();
    let src = "uniform samplerCube s; attribute vec4 p; varying vec4 v; void main(){ gl_Position = p; v = textureCubeLod(s, p.xyz, 0.0); }";
    let v = compile_alone(SHC_STAGE_VERTEX, src).expect("compiles");
    let (_, var) = vs_regions(&v);
    let texts: Vec<String> = var.iter().map(|w| text(*w)).collect();
    assert!(texts.iter().any(|t| t.starts_with("TEX_SINGLE") && t.contains(".cube.zero")), "{texts:?}");
    assert!(!texts.iter().any(|t| t.starts_with("FMA.f32 r") && t.contains(", 0x0, r")), "{texts:?}");
    for op in ["CUBEFACE1", "CUBEFACE2_V9", "CUBE_SSEL", "CUBE_TSEL", "MUX.i32.bit"] {
        assert_eq!(texts.iter().filter(|t| t.starts_with(op)).count(), 1, "{op}");
    }
}

/// gl_test case 114's vertex stage (`cubelod`, prog[0]: tools/shaders/
/// es300/cubelodv.vert as tools/mali/testdata/case114_v.vert):
/// `textureLod(u_s, vec3(1.0, a_pos.y * 0.95, a_pos.x * 0.95), u_lod)`. The
/// constant lane is an operand of the cube ops, an immediate of the ISA's
/// table (`CUBEFACE1 r2, 0x3F800000, r1, r0`). Its fragment shader stores
/// the varying whole as a highp ES 3.00 colour, at fp32 (`ATEST ... r3`,
/// `BLEND.v4.f32`, no conversion). All three programs the shim's to the
/// byte (case114_v.expect.json, `--uniform-values`).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn a_vertex_cube_look_up_at_a_constant_lane_is_byte_equal_to_mesa_26_2_1() {
    let (v, f) = check_program(td!("case114_v.vert"), td!("case114_v.frag"), td!("case114_v.expect.json"));
    assert!(!f.info.colour_f16, "a highp ES 3.00 colour is stored at fp32");
    assert_eq!(v.info.sampler, Some(0));
    let (_, var) = vs_regions(&v);
    let texts: Vec<String> = var.iter().map(|w| text(*w)).collect();
    for op in ["CUBEFACE1", "CUBEFACE2_V9", "CUBE_SSEL"] {
        assert!(texts.iter().any(|t| t.starts_with(op) && t.contains("0x3F800000")), "{op}: {texts:?}");
    }
    assert!(texts.iter().any(|t| t.starts_with("TEX_SINGLE") && t.contains(".cube.explicit")), "{texts:?}");
}

/* ---- the per-source table against Mesa's valhall.c (#4574) ---------- */

/// The `valhall_opcodes[]` entry Mesa selects for `op` (`BI_OPCODE_<name>`
/// in valhall.c), or None for a pseudo-op Mesa's table has no entry for
/// (its `va_src_info` reads a zeroed entry; ours are lowered or fused before
/// the passes that read [`bir::src_info`]). The match has no wildcard: a new
/// op names its entry here, and [`ALL_OPS`] lists it.
fn mesa_opcode(op: bir::Op) -> Option<&'static str> {
    use bir::Op as O;
    Some(match op {
        O::Nop => "NOP",
        O::MovI32 => "MOV_I32",
        O::IaddImmI32(_) => "IADD_IMM_I32",
        O::FaddImmF32(_) => "FADD_IMM_F32",
        O::FaddImmV2f16(_) => "FADD_IMM_V2F16",
        O::FmaF32 => "FMA_F32",
        O::FmaV2f16 => "FMA_V2F16",
        O::FaddV2f16 => "FADD_V2F16",
        O::FaddF32 => "FADD_F32",
        O::FrcpF32 => "FRCP_F32",
        O::FrcpF16 => "FRCP_F16",
        O::FmaxF32 => "FMAX_F32",
        O::FmaxV2f16 => "FMAX_V2F16",
        O::FminF32 => "FMIN_F32",
        O::FminV2f16 => "FMIN_V2F16",
        O::FabsnegF32 | O::FabsnegV2f16 | O::FclampF32 | O::FclampV2f16 => return None,
        O::FcmpOrF32 { .. } => "FCMP_OR_F32",
        O::FcmpAndF32 { .. } => "FCMP_AND_F32",
        O::FcmpOrV2f16 { .. } => "FCMP_OR_V2F16",
        O::IcmpOrS32 { .. } => "ICMP_OR_S32",
        O::IcmpOrU32 { .. } => "ICMP_OR_U32",
        O::IcmpAndS32 { .. } => "ICMP_AND_S32",
        O::IcmpAndU32 { .. } => "ICMP_AND_U32",
        O::IcmpOrV2u16 { .. } => "ICMP_OR_V2U16",
        /* `BI_MUX_BIT` is a mode of MUX.i32 */
        O::MuxI32 | O::MuxBitI32 => "MUX_I32",
        O::Cubeface1 => "CUBEFACE1",
        O::Cubeface2 => "CUBEFACE2_V9",
        O::CubeSsel => "CUBE_SSEL",
        O::CubeTsel => "CUBE_TSEL",
        O::MuxV2i16 => "MUX_V2I16",
        O::CselU32 { .. } => "CSEL_U32",
        O::CselS32 { .. } => "CSEL_S32",
        O::CselV2u16 { .. } => "CSEL_V2U16",
        O::V2u8ToV2u16 => "V2U8_TO_V2U16",
        O::LshiftOrV4i8 => "LSHIFT_OR_V4I8",
        O::IabsS32 => "IABS_S32",
        O::ImulI32 => "IMUL_I32",
        O::IsubS32 => "ISUB_S32",
        O::U32ToF32 => "U32_TO_F32",
        O::F32ToU32 => "F32_TO_U32",
        O::LshiftXorI32 => "LSHIFT_XOR_I32",
        O::Clper => "CLPER_I32",
        O::FroundF32 { .. } => "FROUND_F32",
        O::FroundV2f16 { .. } => "FROUND_V2F16",
        O::FrsqF32 => "FRSQ_F32",
        O::FrsqF16 => "FRSQ_F16",
        O::FsinTableU6 => "FSIN_TABLE_U6",
        O::FcosTableU6 => "FCOS_TABLE_U6",
        O::FmaRscaleF32 => "FMA_RSCALE_F32",
        O::LdexpF32 => "LDEXP_F32",
        O::FrexpeF32 { .. } => "FREXPE_F32",
        O::FaddLscaleF32 => "FADD_LSCALE_F32",
        O::FlogdF32 => "FLOGD_F32",
        O::FexpF32 => "FEXP_F32",
        O::F32ToS32 | O::F32ToS32Rte => "F32_TO_S32",
        O::S32ToF32 => "S32_TO_F32",
        O::IaddS32 => "IADD_S32",
        O::IaddU32Sat => "IADD_U32",
        O::S16ToS32 => "S16_TO_S32",
        O::U16ToU32 => "U16_TO_U32",
        O::U16ToF32 => "U16_TO_F32",
        O::F16ToF32 => "F16_TO_F32",
        O::F16ToS32 => "F16_TO_S32",
        O::U8ToF32 => "U8_TO_F32",
        O::U8ToU32 => "U8_TO_U32",
        O::V2f32ToV2f16 => "V2F32_TO_V2F16",
        O::MkvecV2i16 => "MKVEC_V2I16",
        O::IaddV2u16 => "IADD_V2U16",
        O::MkvecV2i8 => "MKVEC_V2I8",
        O::ShaddxS64 => "SHADDX_S64",
        O::LdAttrImm { .. } => "LD_ATTR_IMM",
        O::LeaBufImm { .. } => "LEA_BUF_IMM",
        O::StoreI32 { .. } => "STORE_I32",
        O::StoreI16 { .. } => "STORE_I16",
        O::IaddU32 => "IADD_U32",
        O::StoreTls { bits: 16, .. } => "STORE_I16",
        O::StoreTls { bits: 32, .. } => "STORE_I32",
        O::StoreTls { bits: 48, .. } => "STORE_I48",
        O::StoreTls { bits: 64, .. } => "STORE_I64",
        O::StoreTls { bits: 96, .. } => "STORE_I96",
        O::StoreTls { .. } => "STORE_I128",
        O::LoadTls { bits: 16, .. } => "LOAD_I16",
        O::LoadTls { bits: 32, .. } => "LOAD_I32",
        O::LoadTls { bits: 48, .. } => "LOAD_I48",
        O::LoadTls { bits: 64, .. } => "LOAD_I64",
        O::LoadTls { bits: 96, .. } => "LOAD_I96",
        O::LoadTls { .. } => "LOAD_I128",
        O::LdVarBufImmF32 { .. } => "LD_VAR_BUF_IMM_F32",
        O::LdVarSpecialF32 { .. } => "LD_VAR_SPECIAL",
        O::LdVarImmF32 { .. } => "LD_VAR_IMM",
        O::Atest => "ATEST",
        O::ZsEmit { .. } => "ZS_EMIT",
        O::Blend { .. } => "BLEND",
        O::BranchzI { .. } => "BRANCHZI",
        O::LshiftAndI32 => "LSHIFT_AND_I32",
        O::LshiftOrI32 => "LSHIFT_OR_I32",
        O::LshiftAndV2i16 => "LSHIFT_AND_V2I16",
        O::LshiftOrV2i16 => "LSHIFT_OR_V2I16",
        O::LshiftXorV2i16 => "LSHIFT_XOR_V2I16",
        O::RshiftAndI32 => "RSHIFT_AND_I32",
        O::RshiftOrI32 => "RSHIFT_OR_I32",
        /* the compiler's ARSHIFT is RSHIFT with the arithmetic bit
         * (valhall.c.py SKIP: "Disassembly aliases") */
        O::ArshiftOrI32 => "RSHIFT_OR_I32",
        O::LdPka { words: 1, half: true } => "LD_PKA_I16",
        O::LdPka { words: 1, .. } => "LD_PKA_I32",
        O::LdPka { words: 2, .. } => "LD_PKA_I64",
        O::LdPka { words: 3, .. } => "LD_PKA_I96",
        O::LdPka { .. } => "LD_PKA_I128",
        O::LdTile { .. } => "LD_TILE",
        O::Branchz { .. } => "BRANCHZ_I16",
        O::Phi | O::Collect | O::Split | O::DiscardB32 | O::SwzV2i16 | O::SwzV4i8 | O::MkvecV4i8 => return None,
        O::DiscardF32 { .. } => "DISCARD_F32",
        O::TexSingle { .. } => "TEX_SINGLE",
    })
}

/// Every op of [`bir::Op`], one value per variant (each width of LD_PKA and
/// of the thread-local STORE and LOAD);
/// [`all_ops_holds_every_variant_of_op`] fails while a variant is missing.
const ALL_OPS: [bir::Op; 123] = {
    use bir::{Access, Cmpf, LodMode, Op as O, ResultType, Round, TexDim, VaryingName};
    let (cmpf, result) = (Cmpf::Eq, ResultType::M1);
    [
        O::Nop,
        O::MovI32,
        O::IaddImmI32(0),
        O::FaddImmF32(0),
        O::FaddImmV2f16(0),
        O::FmaF32,
        O::FmaV2f16,
        O::FaddV2f16,
        O::FaddF32,
        O::FrcpF32,
        O::FrcpF16,
        O::FmaxF32,
        O::FmaxV2f16,
        O::FminF32,
        O::FminV2f16,
        O::FabsnegF32,
        O::FabsnegV2f16,
        O::FclampF32,
        O::FclampV2f16,
        O::FcmpOrF32 { cmpf, result },
        O::FcmpAndF32 { cmpf, result },
        O::FcmpOrV2f16 { cmpf, result },
        O::IcmpOrS32 { cmpf, result },
        O::IcmpOrU32 { cmpf, result },
        O::IcmpAndS32 { cmpf, result },
        O::IcmpAndU32 { cmpf, result },
        O::IcmpOrV2u16 { cmpf, result },
        O::MuxI32,
        O::MuxBitI32,
        O::Cubeface1,
        O::Cubeface2,
        O::CubeSsel,
        O::CubeTsel,
        O::MuxV2i16,
        O::CselU32 { cmpf },
        O::CselS32 { cmpf },
        O::CselV2u16 { cmpf },
        O::V2u8ToV2u16,
        O::LshiftOrV4i8,
        O::IabsS32,
        O::ImulI32,
        O::IsubS32,
        O::U32ToF32,
        O::F32ToU32,
        O::LshiftXorI32,
        O::Clper,
        O::FroundF32 { round: Round::Rtn },
        O::FroundV2f16 { round: Round::Rtn },
        O::FrsqF32,
        O::FrsqF16,
        O::FsinTableU6,
        O::FcosTableU6,
        O::FmaRscaleF32,
        O::LdexpF32,
        O::FrexpeF32 { log: false },
        O::FaddLscaleF32,
        O::FlogdF32,
        O::FexpF32,
        O::F32ToS32,
        O::F32ToS32Rte,
        O::S32ToF32,
        O::IaddS32,
        O::IaddU32Sat,
        O::S16ToS32,
        O::U16ToU32,
        O::U16ToF32,
        O::F16ToF32,
        O::F16ToS32,
        O::U8ToF32,
        O::U8ToU32,
        O::V2f32ToV2f16,
        O::MkvecV2i16,
        O::IaddV2u16,
        O::MkvecV2i8,
        O::ShaddxS64,
        O::LdAttrImm { index: 0, vecsize: 4 },
        O::LeaBufImm { table: 0, index: 0 },
        O::StoreI32 { access: Access::Istream },
        O::StoreI16 { access: Access::Istream },
        O::IaddU32,
        O::StoreTls { bits: 16, offset: 0 },
        O::StoreTls { bits: 32, offset: 0 },
        O::StoreTls { bits: 48, offset: 0 },
        O::StoreTls { bits: 64, offset: 0 },
        O::StoreTls { bits: 96, offset: 0 },
        O::StoreTls { bits: 128, offset: 0 },
        O::LoadTls { bits: 16, offset: 0 },
        O::LoadTls { bits: 32, offset: 0 },
        O::LoadTls { bits: 48, offset: 0 },
        O::LoadTls { bits: 64, offset: 0 },
        O::LoadTls { bits: 96, offset: 0 },
        O::LoadTls { bits: 128, offset: 0 },
        O::LdVarBufImmF32 { index: 0, vecsize: 4, flat: false },
        O::LdVarSpecialF32 { name: VaryingName::Point, vecsize: 2 },
        O::LdVarImmF32 { table: 0, index: 0, vecsize: 4 },
        O::Atest,
        O::ZsEmit { z: true, s: true },
        O::Blend { sr_count: 4, fmt: super::bir::RegFmt::F16 },
        O::BranchzI { eq: true },
        O::LshiftAndI32,
        O::LshiftOrI32,
        O::LshiftAndV2i16,
        O::LshiftOrV2i16,
        O::LshiftXorV2i16,
        O::RshiftAndI32,
        O::RshiftOrI32,
        O::ArshiftOrI32,
        O::LdPka { words: 1, half: true },
        O::LdPka { words: 1, half: false },
        O::LdPka { words: 2, half: false },
        O::LdPka { words: 3, half: false },
        O::LdPka { words: 4, half: false },
        O::LdTile { vecsize: 4, f16: true },
        O::Branchz { target: 0, eq: true },
        O::Phi,
        O::DiscardF32 { cmpf },
        O::DiscardB32,
        O::TexSingle {
            sr_count: 2,
            mask: 0xf,
            f16: true,
            skip: false,
            lod: LodMode::Computed,
            dim: TexDim::D2,
            shadow: false,
        },
        O::Collect,
        O::Split,
        O::SwzV2i16,
        O::SwzV4i8,
        O::MkvecV4i8,
    ]
};

/// Each variant of [`bir::Op`] by number. The match is exhaustive, so a
/// variant added to bir.rs does not compile here until it is numbered.
fn op_number(op: &bir::Op) -> usize {
    use bir::Op as O;
    match op {
        O::Nop => 0,
        O::MovI32 => 1,
        O::IaddImmI32 { .. } => 2,
        O::FaddImmF32 { .. } => 3,
        O::FaddImmV2f16 { .. } => 4,
        O::FmaF32 => 5,
        O::FmaV2f16 => 6,
        O::FaddV2f16 => 7,
        O::FaddF32 => 8,
        O::FrcpF32 => 9,
        O::FrcpF16 => 10,
        O::FmaxF32 => 11,
        O::FmaxV2f16 => 12,
        O::FminF32 => 13,
        O::FminV2f16 => 14,
        O::FabsnegF32 => 15,
        O::FabsnegV2f16 => 16,
        O::FclampF32 => 17,
        O::FclampV2f16 => 18,
        O::FcmpOrF32 { .. } => 19,
        O::FcmpAndF32 { .. } => 20,
        O::FcmpOrV2f16 { .. } => 21,
        O::IcmpOrS32 { .. } => 22,
        O::IcmpOrU32 { .. } => 23,
        O::IcmpAndS32 { .. } => 24,
        O::IcmpAndU32 { .. } => 25,
        O::IcmpOrV2u16 { .. } => 26,
        O::MuxI32 => 27,
        O::MuxBitI32 => 28,
        O::Cubeface1 => 29,
        O::Cubeface2 => 30,
        O::CubeSsel => 31,
        O::CubeTsel => 32,
        O::MuxV2i16 => 33,
        O::CselU32 { .. } => 34,
        O::CselS32 { .. } => 35,
        O::IabsS32 => 36,
        O::ImulI32 => 37,
        O::IsubS32 => 38,
        O::U32ToF32 => 39,
        O::F32ToU32 => 40,
        O::LshiftXorI32 => 41,
        O::Clper => 42,
        O::FroundF32 { .. } => 43,
        O::FroundV2f16 { .. } => 44,
        O::FrsqF32 => 45,
        O::FrsqF16 => 46,
        O::FsinTableU6 => 47,
        O::FcosTableU6 => 48,
        O::FmaRscaleF32 => 49,
        O::LdexpF32 => 50,
        O::FrexpeF32 { .. } => 51,
        O::FaddLscaleF32 => 52,
        O::FlogdF32 => 53,
        O::FexpF32 => 54,
        O::F32ToS32 => 55,
        O::F32ToS32Rte => 56,
        O::S32ToF32 => 57,
        O::IaddS32 => 58,
        O::IaddU32Sat => 59,
        O::S16ToS32 => 60,
        O::U16ToU32 => 61,
        O::U16ToF32 => 62,
        O::F16ToF32 => 63,
        O::F16ToS32 => 64,
        O::U8ToF32 => 65,
        O::U8ToU32 => 66,
        O::V2f32ToV2f16 => 67,
        O::MkvecV2i16 => 68,
        O::IaddV2u16 => 69,
        O::MkvecV2i8 => 70,
        O::ShaddxS64 => 71,
        O::LdAttrImm { .. } => 72,
        O::LeaBufImm { .. } => 73,
        O::StoreI32 { .. } => 74,
        O::StoreI16 { .. } => 75,
        O::LdVarBufImmF32 { .. } => 76,
        O::LdVarSpecialF32 { .. } => 77,
        O::LdVarImmF32 { .. } => 78,
        O::Atest => 79,
        O::ZsEmit { .. } => 80,
        O::Blend { .. } => 81,
        O::BranchzI { .. } => 82,
        O::LshiftAndI32 => 83,
        O::LshiftOrI32 => 84,
        O::LshiftAndV2i16 => 85,
        O::LshiftOrV2i16 => 86,
        O::LshiftXorV2i16 => 87,
        O::RshiftAndI32 => 88,
        O::RshiftOrI32 => 89,
        O::ArshiftOrI32 => 90,
        O::LdPka { .. } => 91,
        O::LdTile { .. } => 92,
        O::Branchz { .. } => 93,
        O::Phi => 94,
        O::DiscardF32 { .. } => 95,
        O::DiscardB32 => 96,
        O::TexSingle { .. } => 97,
        O::Collect => 98,
        O::Split => 99,
        O::SwzV2i16 => 100,
        O::SwzV4i8 => 101,
        O::MkvecV4i8 => 102,
        O::IaddU32 => 103,
        O::StoreTls { .. } => 104,
        O::LoadTls { .. } => 105,
        O::CselV2u16 { .. } => 106,
        O::V2u8ToV2u16 => 107,
        O::LshiftOrV4i8 => 108,
    }
}

/// The variants [`op_number`] numbers.
const OP_VARIANTS: usize = 109;

/// [`ALL_OPS`] holds every variant of [`bir::Op`], so
/// [`the_source_table_equals_mesa_26_2_1_valhall_c`] compares every op: a
/// variant added to bir.rs does not compile until [`op_number`] numbers it,
/// then fails here until it is listed (and [`mesa_opcode`], whose match is
/// exhaustive, does not compile until it names the variant's entry).
#[test]
fn all_ops_holds_every_variant_of_op() {
    let listed: std::collections::BTreeSet<usize> = ALL_OPS.iter().map(op_number).collect();
    let missing: Vec<usize> = (0..OP_VARIANTS).filter(|n| !listed.contains(n)).collect();
    assert!(missing.is_empty(), "op_number's variants {missing:?} are not in ALL_OPS");
}

/// `va_swap_12` (valhall.h): the ops whose BIR sources 1 and 2 are the
/// entry's 2 and 1.
fn va_swap_12(name: &str) -> bool {
    name == "BLEND" || ["LSHIFT_", "RSHIFT_"].iter().any(|p| name.starts_with(p))
}

/// [`bir::src_info`], [`bir::nr_srcs`], [`bir::nr_staging_srcs`] and
/// [`bir::is_signed`] of every op equal the facts of Mesa 26.2.1's
/// generated valhall.c (tools/mali/testdata/valhall_src_info.txt, made by
/// tools/mali/valhall_src_info.py): `va_src_info(op, s)` of each source,
/// `va_swap_12` applied, every field this back end reads. A wrong flag
/// picks another constant encoding in `va_lookup_constant` (fau.rs
/// `lookup`): the cube ops' `swizzle` made 0.5 an fp16 half of the table
/// where Mesa pushes the word (#4574).
#[test]
fn the_source_table_equals_mesa_26_2_1_valhall_c() {
    let mesa: Vec<Vec<&str>> = include_str!("../../../../tools/mali/testdata/valhall_src_info.txt")
        .lines()
        .map(|l| l.split(' ').collect())
        .collect();
    let mut differ = Vec::new();
    for op in ALL_OPS {
        let Some(name) = mesa_opcode(op) else { continue };
        let e = mesa.iter().find(|e| e[0] == name).unwrap_or_else(|| panic!("{name} is not in valhall.c"));
        let (signed, staging, srcs) = (e[1] == "1", e[2].parse::<usize>().unwrap(), e[3].parse::<usize>().unwrap());
        if bir::is_signed(op) != signed {
            differ.push(format!("{op:?} ({name}): is_signed {} / Mesa {signed}", bir::is_signed(op)));
        }
        if bir::nr_staging_srcs(op) != staging || bir::nr_srcs(op) != srcs {
            differ.push(format!(
                "{op:?} ({name}): sources {}+{} / Mesa {staging}+{srcs}",
                bir::nr_staging_srcs(op),
                bir::nr_srcs(op)
            ));
        }
        for s in 0..staging + srcs {
            let k = if va_swap_12(name) && (s == 1 || s == 2) { 3 - s } else { s };
            let (flags, bits) = e[4 + k].split_once('/').unwrap();
            let flags: Vec<&str> = flags.split(',').collect();
            let has = |f: &str| flags.contains(&f);
            let m = bir::SrcInfo {
                absneg: has("absneg"),
                swizzle: has("swizzle"),
                notted: has("notted"),
                widen: has("widen"),
                lanes: has("lanes"),
                halfswizzle: has("halfswizzle"),
                lane: has("lane"),
                combine: has("combine"),
                bits: bits.parse().unwrap(),
            };
            let ours = bir::src_info(op, s);
            if ours != m {
                differ.push(format!("{op:?} ({name}) source {s}:\n  ours {ours:?}\n  Mesa {m:?}"));
            }
        }
    }
    assert!(differ.is_empty(), "{} differences:\n{}", differ.len(), differ.join("\n"));
}

/* ---- a cube direction lane that is not in the ISA's table (#4574) ---- */

/// A constant lane of a cube direction that the ISA's 32-bit table does not
/// hold (0.5): the cube ops' sources have no swizzle (valhall.c CUBEFACE1,
/// CUBEFACE2_V9, CUBE_SSEL, CUBE_TSEL: `.swizzle = 0`), so Mesa's
/// `va_lookup_constant` does not demote it to an fp16 half of the table
/// (`0x38000000.h1`) and `va_lower_constants` pushes the word 0x3F000000 as
/// a FAU constant. `stage` names the program that holds the cube ops; every
/// program of the pair is the shim's to the byte (`--uniform-values`).
fn check_cube_direction_lane_from_fau(name: &str, vs: &str, fs: &str, json: &str, stage: u32) {
    let (v, f) = check_linked(vs, fs, json);
    let (s, code) = if stage == SHC_STAGE_VERTEX { (&v, vs_regions(&v).1) } else { (&f, trim(&f.code)) };
    assert!(s.info.fau.contains(&FauWord::Constant(0x3f00_0000)), "{name}: 0.5 is a FAU word: {:?}", s.info.fau);
    let texts: Vec<String> = code.iter().map(|w| text(*w)).collect();
    assert!(!texts.iter().any(|t| t.starts_with("CUBE") && t.contains("0x38000000")), "{name}: {texts:?}");
}

/// `textureCube(s, vec3(1.0, b1, 0.5), u)` in a mediump fragment shader:
/// the cube look-up with a bias. The four cube ops are Mesa's words (0.5
/// the FAU word `u2.w1`) and the FAU the shim's; the program as a whole is
/// not yet: the bias arm orders the cube ops and the bias's conversion
/// otherwise and its texel registers differ (#4547).
#[test]
fn a_cube_direction_lane_of_one_half_with_a_bias_reads_mesa_26_2_1_fau_word() {
    let (vs, fs, json) = (td!("cube_fau_bias.vert"), td!("cube_fau_bias.frag"), td!("cube_fau_bias.expect.json"));
    let (_, f) = compile_linked(vs, fs);
    let rf = region(json, "fs.fragment").expect("fs.fragment");
    let cube = |words: &[u64]| -> Vec<u64> {
        let mut c: Vec<u64> = words.iter().copied().filter(|w| text(*w).starts_with("CUBE")).collect();
        c.sort_unstable();
        c
    };
    let ours = cube(&trim(&f.code));
    assert_eq!(ours.len(), 4, "{:?}", ours.iter().map(|w| text(*w)).collect::<Vec<_>>());
    assert_eq!(ours, cube(&rf.words), "the cube ops' words");
    let names = uniform_names(vs, fs);
    let uv = |d: u16| uniform_value(&names, &f.uniforms, d);
    assert_facts("fs.fragment", &rf, f.info.work_reg_count, f.info.preload, &f.info.fau, VIEWPORT_64X64, &uv);
}

/// `textureLod(s, vec3(a2, 0.5), 0.0)` in a mediump ES 3.00 fragment shader.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn a_cube_direction_lane_of_one_half_at_mediump_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs, json) = (td!("cube_fau_es3lod.vert"), td!("cube_fau_es3lod.frag"), td!("cube_fau_es3lod.expect.json"));
    check_cube_direction_lane_from_fau("es3lod", vs, fs, json, SHC_STAGE_FRAGMENT);
}

/// `textureLod(s, vec3(1.0, b1, 0.5), 0.0)` in a highp ES 3.00 fragment
/// shader.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn a_cube_direction_lane_of_one_half_at_highp_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs) = (td!("cube_fau_es3highp.vert"), td!("cube_fau_es3highp.frag"));
    check_cube_direction_lane_from_fau("es3highp", vs, fs, td!("cube_fau_es3highp.expect.json"), SHC_STAGE_FRAGMENT);
}

/// `textureCubeLod(s, vec3(1.0, a_b.x, 0.5), 0.0)` in a vertex shader (its
/// varying program).
#[test]
fn a_vertex_cube_direction_lane_of_one_half_is_byte_equal_to_mesa_26_2_1() {
    let _cube = VertexCubeLookUp::hold();
    let (vs, fs, json) = (td!("cube_fau_vslod.vert"), td!("cube_fau_vslod.frag"), td!("cube_fau_vslod.expect.json"));
    check_cube_direction_lane_from_fau("vslod", vs, fs, json, SHC_STAGE_VERTEX);
}

/// gl_test case 41 (`es3cube`, tools/shaders/es300/cube.{vert,frag} as
/// tools/mali/testdata/case41.*): `textureLod(cube, axis + vec3(v_xy, 0.0)
/// * 0.8, 0.0)` in a mediump fragment shader. The direction is computed in
/// fp16 (`FMA.v2f16` of the pair x, y with 0.8 rounded to fp16 as
/// lower_precision does, 0x3a66; z the uniform's half), each lane converted
/// (`F16_TO_F32`) for the fp32 cube ops, `build_cube_desc`'s sequence, then
/// `TEX_SINGLE.16.cube.zero` at the two staging words; the texel's collect
/// stands before ATEST. Both programs the shim's to the byte
/// (case41.expect.json, `--uniform-values`).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn a_fragment_cube_look_up_is_byte_equal_to_mesa_26_2_1() {
    let (_, f) = check_program(td!("case41.vert"), td!("case41.frag"), td!("case41.expect.json"));
    assert_eq!(f.info.sampler, Some(0));
    assert!(!f.info.helper_threads, "a look-up at level 0 needs no helper invocation");
    assert!(f.info.fau.contains(&FauWord::Constant(0x3a66_3a66)), "0.8 rounded to fp16: {:?}", f.info.fau);
    let texts: Vec<String> = trim(&f.code).iter().map(|w| text(*w)).collect();
    assert_eq!(texts.iter().filter(|t| t.starts_with("F16_TO_F32")).count(), 3, "{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with("TEX_SINGLE") && t.contains(".16.cube.zero")), "{texts:?}");
    /* the gap beside it: a mediump explicit level has no reference */
    let fs = |lod: &str| {
        format!(
            "#version 300 es\nprecision mediump float; uniform samplerCube c; uniform float l; in vec2 v; out vec4 o; void main(){{ o = {lod}; }}"
        )
    };
    refused_or_compiles(SHC_STAGE_FRAGMENT, &fs("textureLod(c, vec3(v, 1.0), l)"));
}

/// dEQP-GLES2's mediump `textureCube` (glsTextureTestUtil.cpp
/// ProgramLibrary, PROGRAM_CUBE_FLOAT; tools/mali/testdata/fstex_cube.*):
/// `textureCube(u_sampler, v_texCoord) * u_colorScale + u_colorBias`, the
/// texture.{filtering,size,completeness,format} cube cases. The direction
/// is the varying's three fp32 words (`src_f32`: read by the fp32 cube ops
/// alone), `build_cube_desc`'s sequence, then `TEX_SINGLE.16.cube.computed`
/// at two staging words: the level from the derivatives, so the helper
/// invocations run to the look-up. Both programs the shim's to the byte
/// (fstex_cube.expect.json, `--uniform-values`), and so are gl_test's
/// texcube pair, whose colour is the texel whole (fstex_cube_whole).
#[test]
fn a_mediump_texture_cube_at_the_implicit_level_is_byte_equal_to_mesa_26_2_1() {
    let (_, f) = check_linked(td!("fstex_cube.vert"), td!("fstex_cube.frag"), td!("fstex_cube.expect.json"));
    assert_eq!(f.info.sampler, Some(0));
    assert!(f.info.helper_threads, "a computed level needs the helper invocations");
    let texts: Vec<String> = trim(&f.code).iter().map(|w| text(*w)).collect();
    assert!(!texts.iter().any(|t| t.starts_with("F16_TO_F32")), "{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with("TEX_SINGLE") && t.contains(".16.cube.computed.")), "{texts:?}");
    /* the texel stored whole (gl_test 115, 133 and 134's texcube_fs.frag):
     * gl_FragColor's store copies it after ATEST ([`nir_fs::Fs`]'s
     * `fragcolor`), so RA writes the texels into r0:r1 at once and the
     * copy's moves vanish (fstex_cube_whole.expect.json) */
    let (vs, fs) = (td!("fstex_cube_whole.vert"), td!("fstex_cube_whole.frag"));
    assert_eq!(include_str!("../../../../tools/shaders/gltest/texcube_vs.vert"), vs);
    assert_eq!(include_str!("../../../../tools/shaders/gltest/texcube_fs.frag"), fs);
    let (_, f) = check_linked(vs, fs, td!("fstex_cube_whole.expect.json"));
    let texts: Vec<String> = trim(&f.code).iter().map(|w| text(*w)).collect();
    assert!(!texts.iter().any(|t| t.starts_with("MOV.i32") && t.contains(", r")), "{texts:?}");
    /* the gap beside it: a highp shader's implicit level has no reference */
    let highp = "precision highp float; uniform samplerCube s; varying vec3 d; void main(){ gl_FragColor = textureCube(s, d); }";
    refused_or_compiles(SHC_STAGE_FRAGMENT, highp);
}

/// dEQP-GLES2's texture.specification cube cases draw each face with
/// TexCubeShader (tools/mali/testdata/fstex_cubeface*): a direction
/// computed from `x = v_coord.x*2.0 - 1.0` and `y` in fp16, a constant
/// lane +-1. Face 4's `vec3(-x, -y, -1)` is case 41's form at the computed
/// level: the pair `FMA.v2f16` then `FADD.v2f16 .neg`, each lane
/// `F16_TO_F32`, the constant `0x3F800000.neg` an operand of the cube ops,
/// `TEX_SINGLE.16.cube.computed`. The other five (plan #387 mali-train-5c,
/// step TC-TC1, `nir_fs::cube_face`): the constant in x or y with the two
/// sums paired in the direction's order (faces 0-3, `FMA.v2f16 r0,
/// r0^.h10` for `(c, y, x)`), and one lane negated as the negation of its
/// half alone (faces 0, 2 and 5, `FADD.v2f16 r1, r0.neg.h00, 0x0.neg`).
/// All six programs are the shim's to the byte.
#[test]
fn deqp_cube_faces_are_byte_equal_to_mesa_26_2_1() {
    let vs = td!("fstex_cubeface.vert");
    let (_, f) = check_linked(vs, td!("fstex_cubeface4.frag"), td!("fstex_cubeface4.expect.json"));
    assert!(f.info.helper_threads, "a computed level needs the helper invocations");
    for (fs, json) in [
        (td!("fstex_cubeface0.frag"), td!("fstex_cubeface0.expect.json")),
        (td!("fstex_cubeface1.frag"), td!("fstex_cubeface1.expect.json")),
        (td!("fstex_cubeface2.frag"), td!("fstex_cubeface2.expect.json")),
        (td!("fstex_cubeface3.frag"), td!("fstex_cubeface3.expect.json")),
        (td!("fstex_cubeface5.frag"), td!("fstex_cubeface5.expect.json")),
    ] {
        check_linked(vs, fs, json);
    }
}

/// A highp `!=` of two varyings and of an int uniform against 0: the
/// 32-bit compares `FCMP_OR.f32.ne.m1` and `ICMP_OR.u32.ne.m1` (emit.rs
/// rows `fneu_pan` and `ine_pan`), both programs the Mesa 26.2.1
/// drm-shim's to the byte.
#[test]
fn the_highp_not_equal_compares_are_byte_equal_to_mesa_26_2_1() {
    let (vs, fs) = (td!("deqp_misc_cmp_fne_hp.vert"), td!("deqp_misc_cmp_fne_hp.frag"));
    check_linked(vs, fs, td!("deqp_misc_cmp_fne_hp.expect.json"));
    /* its int uniform is gl_ref.py's integer 16 ([`check_deqp_loop`]'s values) */
    let (vs, fs) = (td!("deqp_misc_cmp_ine0_hp.vert"), td!("deqp_misc_cmp_ine0_hp.frag"));
    check_deqp_loop(vs, fs, td!("deqp_misc_cmp_ine0_hp.expect.json"), &[]);
}

/// A negated pair of a varying's lanes in the other order, `-a2.yx`: the
/// swapped halves under the fneg (`FADD.v2f16 r0, r0^.neg.h10, 0x0.neg`
/// in both). As the colour (tools/mali/testdata/fsneg_swapped) and as a
/// cube direction's pair (fstex_cubedir_negyx), both programs the Mesa
/// 26.2.1 drm-shim's to the byte.
#[test]
fn a_negated_swapped_varying_pair_is_byte_equal_to_mesa_26_2_1() {
    check_linked(td!("fsneg_swapped.vert"), td!("fsneg_swapped.frag"), td!("fsneg_swapped.expect.json"));
    let (vs, fs) = (td!("fstex_cubedir_negyx.vert"), td!("fstex_cubedir_negyx.frag"));
    check_linked(vs, fs, td!("fstex_cubedir_negyx.expect.json"));
}

/// The references of tools/mali/testdata named `<prefix>*`
/// (the directory read, so a reference added there is checked with no
/// list to edit): each name with its sources and expect.json, sorted. A
/// name with a .vert or a .frag but not all three files fails here.
fn testdata_references(prefix: &str) -> Vec<(String, String, String, String)> {
    let root = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(&root)
        .expect("a readable directory")
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_str()?.to_string();
            n.strip_suffix(".frag").or_else(|| n.strip_suffix(".vert")).map(String::from)
        })
        .filter(|n| n.starts_with(prefix))
        .collect();
    names.sort();
    names.dedup();
    let read = |n: &str, ext: &str| {
        std::fs::read_to_string(root.join(format!("{n}.{ext}")))
            .unwrap_or_else(|e| panic!("{n}.{ext}: the reference's file: {e}"))
    };
    names
        .into_iter()
        .map(|n| (read(&n, "vert"), read(&n, "frag"), read(&n, "expect.json"), n))
        .map(|(v, f, j, n)| (n, v, f, j))
        .collect()
}

/// The direction shapes the cube arms take (`nir_fs::cube_dir_measured`),
/// each drawn on the Mesa 26.2.1 drm-shim with `--uniform-values` (one
/// attribute per varying; tools/mali/testdata/fstex_cubedir_*): raw lanes
/// of whole varyings and constants fp16 holds, an fp16 pair beside a
/// constant or uniform z, scaled, fused, negated, a uniform lane in the
/// second word of a vec4 (Mesa pushes the uniform from its first word, as
/// main does), a plain sampler after a sampler array and a sampler beside a
/// non-sampler uniform array (neither an array element,
/// `nir_fs::sampler_desc_index`). Both programs the shim's to the byte
/// along the draw's linked path.
#[test]
fn mediump_texture_cube_directions_of_the_measured_shapes_are_byte_equal_to_mesa_26_2_1() {
    let refs = testdata_references("fstex_cubedir_");
    assert!(!refs.is_empty());
    for (name, vs, fs, json) in &refs {
        let r = std::panic::catch_unwind(|| check_linked(vs, fs, json));
        assert!(r.is_ok(), "{name}: not the shim's words");
    }
}

/// The cube look-ups Mesa 26.2.1 compiles to other words than ours
/// (tools/mali/testdata/fstex_cubeno_<refusal>_*, each with the drm-shim
/// reference of Mesa's words): refused by a gap, alone and along the draw's
/// linked path, or compiled and compared with the reference
/// ([`refused_or_compared`]). The file names the gap that refused it when
/// it was drawn. Among them:
/// - a raw lane of a varying read in part (`vec3(a2.x, 1.0, 1.0)`,
///   `vec3(a3.xy, 1.0)`, `vec3(a2, b2.x)`, `vec3(a2.x, b2.y, 1.0)`, and
///   with a bias): in these Mesa loads the varying's whole width (`.v2`
///   for `a2.x`), ours the lanes read (docs/notes/mali-cube-textures.md
///   (h), "The raw load's width");
/// - a varying z beside the pair, a sum of two products one of which is
///   `* 2.0` (which one Mesa fuses is not measured).
///
/// The all-constant direction (`fstex_cubeno_texcoord_allconst`,
/// `vec3(1.0, 0.0, 0.0)`) compiles to the shim's words
/// (`nir_fs::cube_dir_measured`'s three constants). An element of a sampler
/// array other than the first (`fstex_cubeno_texarrayelement_implicit`,
/// `_bias`) does too since plan #494 fix-tex-arrayelem, and is held to them
/// here: Mesa numbers the array's elements together (`sa[1]` is index 1),
/// and so does `nir_fs::sampler_desc_index`.
#[test]
fn cube_look_ups_mesa_compiles_otherwise_are_refused_by_the_name_of_their_reference() {
    let refs = testdata_references("fstex_cubeno_");
    assert!(!refs.is_empty());
    for (name, vs, fs, json) in &refs {
        if name.starts_with("fstex_cubeno_texarrayelement_") {
            let r = std::panic::catch_unwind(|| check_linked(vs, fs, json));
            assert!(r.is_ok(), "{name}: not the shim's words");
            continue;
        }
        refused_or_compared(name, vs, fs, json);
    }
}

/// Directions Mesa 26.2.1 compiles to other words than the cube arm's
/// (measured on its drm-shim): refused by name, not drawn with our words.
/// - `vec3(a2, u)`: Mesa reads the varying fp32 (`src_f32`); a pair would
///   narrow it to fp16 and back.
/// - `vec3(a2 * 2.0, -1.0)`: Mesa's late rule makes the lone product
///   `FADD.v2f16 r0, r0^, r0^`.
/// - `vec3(gl_FragCoord.xy, 1.0)`, `vec3(gl_PointCoord, 1.0)`: Mesa reads
///   them fp32.
#[test]
fn mediump_texture_cube_directions_mesa_compiles_otherwise_are_refused_by_name() {
    let fs = |decl: &str, dir: &str| {
        format!("precision mediump float; uniform samplerCube s; {decl} void main() {{ gl_FragColor = textureCube(s, {dir}); }}")
    };
    for src in [
        fs("uniform float u; varying vec2 a2;", "vec3(a2, u)"),
        fs("varying vec2 a2;", "vec3(a2 * 2.0, -1.0)"),
        fs("", "vec3(gl_FragCoord.xy, 1.0)"),
        fs("", "vec3(gl_PointCoord, 1.0)"),
    ] {
        refused_or_compiles(SHC_STAGE_FRAGMENT, &src);
    }
}

/// A matrix varying's column read in parts is refused (`TexCoord`): the
/// raw arm's whole-varying test takes vector varyings only, and no matrix
/// reference is committed (docs/notes/mali-cube-textures.md (h)). With
/// that test widened to matrices, the drm-shim measured a mat2 column and
/// mat3 columns 0 and 2 read whole in parts equal to Mesa 26.2.1, and a
/// mat3 column 1 read alone not equal (the vertex program's attribute
/// index of the unread columns' attribute): a widening needs a reference
/// for each form it takes.
#[test]
fn a_matrix_varying_column_read_in_parts_is_refused_as_a_cube_direction() {
    let fs = |ty: &str, dir: &str| {
        format!(
            "precision mediump float; uniform samplerCube s; varying mediump {ty} m; \
             void main() {{ gl_FragColor = textureCube(s, {dir}); }}"
        )
    };
    for src in [
        fs("mat2", "vec3(m[0].x, m[0].y, 1.0)"),
        fs("mat2", "vec3(m[1], 1.0)"),
        fs("mat3", "vec3(m[1].x, m[1].y, m[1].z)"),
        fs("mat3", "vec3(m[2].z, m[2].y, m[2].x)"),
    ] {
        refused_or_compiles(SHC_STAGE_FRAGMENT, &src);
    }
}

/// The direction's fp16 pair takes the colour's productions
/// ([`nir_fs::ADMITTED`]): a form in a place no reference draws is
/// refused as it is in the colour. `a2 * -3.0 + 0.25` is the fused
/// `FMA.v2f16` with the constant first; Mesa 26.2.1 reads it as `u2.w0`
/// (-3.0 in the FAU word), ours as `u2.w0.neg` (the review's probes s01,
/// s11; tools/mali/testdata/fstex_cubeno_operandform_fmanegk.expect.json). The same
/// sum as a colour is refused on main by this rule (FsOperandForm).
#[test]
fn a_cube_direction_pair_with_a_form_the_colour_refuses_is_refused_by_name() {
    refused_or_compared(
        "fstex_cubeno_operandform_fmanegk",
        td!("fstex_cubeno_operandform_fmanegk.vert"),
        td!("fstex_cubeno_operandform_fmanegk.frag"),
        td!("fstex_cubeno_operandform_fmanegk.expect.json"),
    );
    let colour = "precision mediump float; varying mediump vec2 a2; \
                  void main() { gl_FragColor = vec4(a2 * -3.0 + 0.25, 0.0, 1.0); }";
    refused_or_compiles(SHC_STAGE_FRAGMENT, colour);
    let src = "precision mediump float; uniform samplerCube s; varying mediump vec2 a2; \
               void main() { gl_FragColor = textureCube(s, vec3(a2 * -3.0 - 1.0, -1.0)); }";
    refused_or_compiles(SHC_STAGE_FRAGMENT, src);
}

/// A mediump `textureCube(s, v3, u)` with a uniform bias and a vec3
/// varying (tools/mali/testdata/fstex_cubebias_uni, the review's probe
/// c18b, drm-shim `--uniform-values`): Mesa widens the uniform before the
/// cube descriptor, so the pressure scheduler's order is taken and
/// `CUBEFACE2_V9` comes first. Both programs the shim's to the byte.
#[test]
fn a_mediump_texture_cube_with_a_uniform_bias_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs) = (td!("fstex_cubebias_uni.vert"), td!("fstex_cubebias_uni.frag"));
    let (_, f) = check_linked(vs, fs, td!("fstex_cubebias_uni.expect.json"));
    let texts: Vec<String> = trim(&f.code).iter().map(|w| text(*w)).collect();
    assert!(texts[1].starts_with("CUBEFACE2_V9"), "{texts:?}");
}

/// The bias arm takes the implicit arm's directions
/// (`nir_fs::cube_dir_measured`): a direction Mesa 26.2.1 compiles to
/// other words is refused by name with a bias too. `vec3(a2, w)` (raw
/// lanes beside a uniform; tools/mali/testdata/fstex_cubeno_texcoord_biasunilane,
/// the second review's b06), gl_FragCoord's lanes (b07) and a lone
/// product with 2.0 (b11) each differ from the drm-shim's words.
#[test]
fn a_cube_bias_direction_mesa_compiles_otherwise_is_refused_by_name() {
    let fs = |decl: &str, dir: &str| {
        format!(
            "precision mediump float; uniform samplerCube s; uniform float u; {decl} \
             void main() {{ gl_FragColor = textureCube(s, {dir}, u); }}"
        )
    };
    for src in [
        td!("fstex_cubeno_texcoord_biasunilane.frag").to_string(),
        fs("", "vec3(gl_FragCoord.xy, 1.0)"),
        fs("varying vec2 a2;", "vec3(a2 * 2.0, -1.0)"),
    ] {
        refused_or_compiles(SHC_STAGE_FRAGMENT, &src);
    }
}

/// gl_test case 114's fragment stage (`cubelod`, prog[1]: tools/shaders/
/// es300/cubelodf.{vert,frag} as tools/mali/testdata/case114_f.*):
/// `textureLod(u_s, v_dir, u_lod)` in a highp shader with a highp sampler,
/// `v_dir = vec3(1.0, a_pos.y * 0.95, a_pos.x * 0.95)`. Mesa's link
/// propagates the constant lane into the fragment shader (nir_opt_varyings)
/// and stores the two others, which the link step does too (mod.rs
/// `fs_constants`, `compile_fs_for_vs`, then the vertex shader for the
/// reads): `build_cube_desc` at fp32 with the constant an operand
/// (`CUBEFACE1.discard r2, 0x3F800000, r0, r1`), the 8.8 level,
/// `TEX_SINGLE.32.cube.explicit` at three staging words (the sampler's
/// highp keeps the texel 32-bit), and the colour stored at fp32 (`ATEST
/// ... r3`, `BLEND.v4.f32`). All three programs the shim's to the byte
/// (case114_f.expect.json, `--uniform-values`). The vertex shader alone
/// stays refused: it stores the constant, which no program of Mesa's does.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn a_highp_fragment_cube_look_up_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs) = (td!("case114_f.vert"), td!("case114_f.frag"));
    let (v, f) = check_linked(vs, fs, td!("case114_f.expect.json"));
    assert!(!f.info.colour_f16, "a highp ES 3.00 colour is stored at fp32");
    assert!(!f.info.helper_threads, "a look-up at a given level needs no helper invocation");
    assert_eq!(f.info.sampler, Some(0));
    /* v_dir's two computed lanes, compacted at offset 0 */
    let generic = |s: &Stage| s.info.varyings.iter().filter(|x| x.section == Section::Generic).count();
    assert_eq!((generic(&v), generic(&f)), (1, 1));
    /* the shader NIR path names the words Mesa's link leaves, the old one
     * the lanes of v_dir they came from */
    let lanes = if cfg!(mali_snir) { 0b11 } else { 0b110 };
    assert!(f.info.varyings.iter().any(|x| x.offset == 0 && x.mask == lanes), "{:?}", f.info.varyings);
    let texts: Vec<String> = trim(&f.code).iter().map(|w| text(*w)).collect();
    assert!(texts.iter().any(|t| t.starts_with("TEX_SINGLE") && t.contains(".32.cube.explicit")), "{texts:?}");
    /* the shader alone: the vertex shader is built without its constant
     * lane, the layout the link's fragment shader reads (its two lanes at
     * offset 0); the fragment shader reads the three lanes */
    let va = compile_alone(SHC_STAGE_VERTEX, vs).expect("case114_f.vert compiles alone");
    assert!(va.info.varyings.iter().any(|x| x.offset == 0 && x.mask == 0b110), "{:?}", va.info.varyings);
    let alone = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("case114_f.frag compiles alone");
    assert!(alone.info.varyings.iter().any(|x| x.mask == 0b111), "{:?}", alone.info.varyings);
}

/// The link step on a mediump pair (sel_v_const: `v_c = vec4(a_t, 0.0,
/// 1.0)`, `gl_FragColor = v_c`): the two constant lanes are the colour's
/// constant word (`MOV.i32 r1, 0x3C000000`, ATEST at `0x3F800000`), the
/// two lanes left one `.v2` load; the vertex shader stores two words.
/// Every program the shim's to the byte (sel_v_const.expect.json).
#[test]
fn a_constant_varying_lane_is_propagated_into_the_fragment_shader() {
    let (v, f) = check_linked(td!("sel_v_const.vert"), td!("sel_v_const.frag"), td!("sel_v_const.expect.json"));
    assert!(f.info.colour_f16, "gl_FragColor is mediump");
    assert!(v.info.varyings.iter().any(|x| x.section == Section::Generic && x.mask == 0b11), "{:?}", v.info.varyings);
    /* a vertex shader with no constant lane: the link step changes nothing */
    let (vs, fs) = (td!("tri_varying.vert"), td!("tri_varying.frag"));
    let (lv, lf) = compile_linked(vs, fs);
    let (av, af) =
        (compile_alone(SHC_STAGE_VERTEX, vs).expect("vs"), compile_alone(SHC_STAGE_FRAGMENT, fs).expect("fs"));
    assert_eq!((lv.code, lf.code), (av.code, af.code));
}

/* ---- the constant coordinate and the run-time index (#32 (b)) ------ */

/// A fragment look-up at the constant coordinate `vec2(0.5)` alone
/// (tools/mali/testdata/tex_coord_const.expect.json): the two constants
/// are FAU words moved into the staging registers (`MOV.i32 r0, u2.w0`,
/// `MOV.i32 r1, u2.w0`), the look-up as a varying coordinate's.
#[test]
fn a_look_up_at_a_constant_coordinate_is_byte_equal_to_mesa_26_2_1() {
    let (_, f) = check_program(td!("tri.vert"), td!("tex_coord_const.frag"), td!("tex_coord_const.expect.json"));
    assert_eq!(f.info.sampler, Some(0));
    assert!(f.info.helper_threads, "an implicit-LOD look-up");
    assert!(f.info.ubo.is_empty(), "no block is loaded");
    assert_eq!(&f.info.fau[4..], [FauWord::Constant(0x3f00_0000), FauWord::Constant(super::nir_fs::TEX_HANDLE)]);
}

/// Case 197's fragment shader (gl_test `vtxgrid`, tools/shaders/gltest/
/// vtl_fs.frag) with its vertex shader: `mix(v_color, texture2D(u_ftex,
/// vec2(0.5, 0.5)), u_pick)`, the varying loaded first, the look-up at the
/// constants, then `FADD.v2f16 t, v.neg` and `FMA.v2f16 u_pick.h00, d, v`
/// (tools/mali/testdata/vtl_fs.expect.json, `--uniform-values`: u_lod 32,
/// u_pick 64). `u_pick` is the fp16 block's one pushed word.
#[test]
fn case_197_s_fragment_shader_is_byte_equal_to_mesa_26_2_1() {
    let (v, f) = check_program(td!("tex_vs_lod.vert"), td!("vtl_fs.frag"), td!("vtl_fs.expect.json"));
    assert_eq!((v.info.sampler, f.info.sampler), (Some(0), Some(0)));
    assert!(f.info.ubo.is_empty(), "every uniform read is pushed");
    assert_eq!(
        &f.info.fau[4..],
        [
            FauWord::UniformHalves { lo: 0, hi: None },
            FauWord::Constant(0x3f00_0000),
            FauWord::Constant(super::nir_fs::TEX_HANDLE)
        ]
    );
}

/// gl_test case 108 D's fragment shader (tools/shaders/es100/uniidx_d.frag):
/// a mediump `vec4 fcols[4]` read at the int uniform `fidx`, the colour.
/// Mesa's `LD_PKA.i64` of UBO 0 at `fidx << 3` (the pushed int word
/// shifted by the table's byte `0x3020100.b3`, moved to a register as the
/// instruction's third FAU word), its two words the colour
/// (tools/mali/testdata/uniidx_d.expect.json; the passthrough vertex
/// shader's varying is unread, so the program has no varying stage). The
/// record carries the block the frame uploads: the four elements at words
/// 0-7 as fp16 pairs, `fidx` at word 8, 36 bytes.
#[test]
fn a_vec4_array_read_at_a_run_time_index_is_byte_equal_to_mesa_26_2_1() {
    check_program_for("uniidx_d", td!("uniidx_i.vert"), td!("uniidx_d.frag"), td!("uniidx_d.expect.json"), false);
    let f = compile_alone(SHC_STAGE_FRAGMENT, td!("uniidx_d.frag")).expect("compiles");
    assert_eq!(&f.info.fau[4..], [FauWord::Uniform { dword: 16 }]);
    assert_eq!(f.info.ubo, ubo_rows_of_fcols_and_fidx());
    assert!(f.info.sampler.is_none() && !f.info.helper_threads);
}

/// gl_test case 121 `uniidxh` (tools/shaders/es100/uniidx_h.frag, as
/// tools/mali/testdata/case121.frag): `0.5 * (c + texture2D(ftex,
/// vec2(c.w * 0.5)))` with `c = fcols[fidx]`, a look-up at a computed
/// coordinate in a mediump shader (plan #153 texcoord). Mesa's `LD_PKA.i64` of the element,
/// then the coordinate as one fp16 lane (`FMA.v2f16 r2, r1.h11,
/// 0x38000000.h11, 0x0.neg`), converted once (`F16_TO_F32 r2, r2^.h0`) and
/// moved into the second staging word (`MOV.i32 r3, r2`), the look-up
/// `.16` (tools/mali/testdata/case121.expect.json,
/// docs/notes/mali-texture-refusals.md section (d)).
#[test]
fn a_mediump_computed_texture_coordinate_is_byte_equal_to_mesa_26_2_1() {
    check_program_for("case121", td!("case121.vert"), td!("case121.frag"), td!("case121.expect.json"), false);
    let f = compile_alone(SHC_STAGE_FRAGMENT, td!("case121.frag")).expect("compiles");
    assert_eq!(f.info.ubo, ubo_rows_of_fcols_and_fidx());
    assert!(f.info.sampler == Some(0) && f.info.helper_threads);
}

/// The float uniform array population (#32, plan #153 uniarray): gl_test
/// case 108 A (tools/shaders/es100/uniidx_a.frag, dEQP-GLES2
/// float_dynamic_read: four reads of a mediump `float u_arr[4]` at four int
/// uniforms, summed). Mesa's NIR loads the ints in one vec4 `load_ubo`,
/// pushed as `u2.w0 .. u3.w1`; each read is `ishl idx, 2` and `iadd 0x10`
/// (`LSHIFT_OR.i32 .., 0x3020100.b22`, `IADD_IMM.i32 #0x10`), then a
/// 16-bit `load_ubo` (`LD_PKA.i16`) moved down to its first reader, the sum
/// one lane (`FADD.v2f16 a.h00, b.h00`), the red and green word `U16_TO_U32`
/// (docs/notes/mali-uniform-arrays.md). Programs B and C (uniarray_b,
/// uniarray_c: one read beside 0.0; C's other arithmetic folds away, so
/// Mesa's program is B's): the offset, ATEST, then the load sunk to the
/// colour's word. uniarray_vsconst: a vertex shader's vec4 array at
/// constant indices (cases 149 and 150's shape), each element one vec4
/// load pushed to the FAU as a vec4 uniform's is. Each byte-equal to the
/// shim in both stages.
const UNIARRAY_POPULATION: [(&str, &str, &str, &str, bool); 4] = [
    (
        "uniarray_vsconst",
        td!("uniarray_vsconst.vert"),
        td!("uniarray_vs.frag"),
        td!("uniarray_vsconst.expect.json"),
        false,
    ),
    (
        "case108_uniidx",
        td!("case108_uniidx.vert"),
        td!("case108_uniidx.frag"),
        td!("case108_uniidx.expect.json"),
        false,
    ),
    ("uniarray_b", td!("case108_uniidx.vert"), td!("uniarray_b.frag"), td!("uniarray_b.expect.json"), false),
    ("uniarray_c", td!("case108_uniidx.vert"), td!("uniarray_c.frag"), td!("uniarray_c.expect.json"), false),
];

#[test]
fn the_uniform_array_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json, values) in UNIARRAY_POPULATION {
        if let Err(e) = std::panic::catch_unwind(|| check_program_for(name, vs, fs, json, values)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), UNIARRAY_POPULATION.len(), failed.join("\n"));
}

/// Case 108 B's read moved to the vertex stage (uniarray_vs: `v_color =
/// vec4(u_arr[ui_two], 0.0, 0.0, 1.0)`, plan #153 uniarray-int): Mesa's
/// link propagates the three constant lanes into the fragment shader, so
/// the program's vertex shader stores `v_color.x` alone, a convergent lane
/// promoted to flat (`FMA.f32 r0, r0^, 0x0, r0^`). The read is the 32-bit
/// `load_ubo(0, 4 + (ui_two << 2))`: `LSHIFT_OR.i32 r0, u5.w1,
/// 0x3020100.b22, 0x0`, `IADD_IMM.i32 #0x4`, `LD_PKA.i32` of UBO 0 (`ui_two`
/// word 0 of the block, the array words 1-4), `ui_two` the pushed word
/// after the store offsets. Both IDVS programs the shim's to the byte
/// (uniarray_vs.expect.json; no `--uniform-values`: gl_ref.py sets no int
/// uniform, so every pushed uniform word is 0). The vertex shader is built
/// for the fragment shader's read as the link leaves it (`v_color.x`):
/// the linked fragment shader's colour pair of that lane and 0.0 is
/// `U16_TO_U32`, the lane read flat (`LD_VAR_BUF_IMM.f32 ... .src_flat32
/// ..., 0x0`, the promotion
/// `a_vertex_cube_look_up_is_byte_equal_to_mesa_26_2_1` pins): the shim's
/// fragment program to the byte.
#[test]
fn a_vertex_float_array_read_at_an_int_uniform_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs, json) = (td!("uniarray_vs.vert"), td!("uniarray_vs.frag"), td!("uniarray_vs.expect.json"));
    let (v, f) = compile_linked(vs, fs);
    let (pos, var) = vs_regions(&v);
    let vp = VIEWPORT_64X64;
    let rp = region(json, "vs.position").expect("vs.position");
    assert_words("vs.position", &pos, &rp.words);
    assert_facts("vs.position", &rp, v.info.work_reg_count, v.info.preload, &v.info.fau, vp, &|_| 0);
    let rv = region(json, "vs.varying").expect("vs.varying");
    assert_words("vs.varying", &var, &rv.words);
    let sec = v.info.secondary.expect("a varying program");
    assert_facts("vs.varying", &rv, sec.work_reg_count, sec.preload, &v.info.fau, vp, &|_| 0);
    assert_eq!(Some(sec.offset), secondary_offset(json), "secondary_offset");
    /* the block the frame uploads: `ui_two`, then the four elements */
    let dword = |name: &str| v.uniforms.iter().find(|r| r.0 == name).map(|r| r.1).expect("a uniform row");
    let (idx, arr) = (dword("ui_two"), dword("u_arr"));
    assert_eq!(
        v.info.ubo,
        [
            super::UboRow { dword: idx, word: 0, comps: 1, halves: false },
            super::UboRow { dword: arr, word: 1, comps: 4, halves: false }
        ]
    );
    assert_eq!(v.info.fau[11], FauWord::Uniform { dword: idx });
    /* the program's fragment shader */
    assert_words("fs.fragment", &trim(&f.code), &region(json, "fs.fragment").expect("fs.fragment").words);
}

/// Case 108 A at highp (uniarray_highp, plan #153 uniarray-int): Mesa keeps
/// the block fp32, so each read is the 32-bit `load_ubo(0, 0x10 + (idx <<
/// 2))`: the same `LSHIFT_OR.i32 .., 0x3020100.b22` and `IADD_IMM.i32
/// #0x10` as the mediump program, then `LD_PKA.i32` moved down to its first
/// reader, the sum `FADD.f32`, the red lane converted at the store (`FADD.f32
/// r0.h0, r0^, 0x0.neg`, `U16_TO_U32`). Both stages the shim's to the byte
/// (uniarray_highp.expect.json). The record: the block the frame uploads is
/// the four ints at words 0-3, then `u_arr`'s four fp32 elements at words
/// 4-7 (one row, a word an element); the FAU the blend constants, then the
/// four ints.
#[test]
fn a_highp_float_array_read_at_int_uniforms_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs) = (td!("case108_uniidx.vert"), td!("uniarray_highp.frag"));
    check_program_for("uniarray_highp", vs, fs, td!("uniarray_highp.expect.json"), false);
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("compiles");
    let mut rows: Vec<super::UboRow> =
        (0..4).map(|e| super::UboRow { dword: e, word: e, comps: 1, halves: false }).collect();
    rows.push(super::UboRow { dword: 4, word: 4, comps: 4, halves: false });
    assert_eq!(f.info.ubo, rows);
    assert_eq!(&f.info.fau[4..], (0..4).map(|d| FauWord::Uniform { dword: d }).collect::<Vec<_>>());
}

/// An int uniform read as a value: a highp fragment shader reads its word
/// raw, as an index's (intuni_ishr: `ARSHIFT_OR.i32 r0, u2.w0, ..`), here
/// converted by `S32_TO_F32`; the vertex stage reads one as an array index,
/// a loop bound, converted to a float (`S32_TO_F32` of its word,
/// deqp_uniarray_struct_member_vs) and, since plan #387 intval-vs16
/// (vs16-2), in any integer arithmetic (the word read in place,
/// `IADD_IMM.i32 r, u.w0, #0x1`).
#[test]
fn an_int_uniform_outside_an_array_index_is_a_raw_word() {
    let vs = "attribute vec4 p; uniform int i; uniform float a[4]; varying vec4 v;
              void main(){ gl_Position = p; v = vec4(a[i] + float(i)); }";
    let v = compile_alone(SHC_STAGE_VERTEX, vs).expect("compiles");
    assert!(trim(&v.code).iter().any(|w| text(*w).starts_with("S32_TO_F32")));
    let vs = "attribute vec4 p; uniform int i; uniform float a[4]; varying vec4 v;
              void main(){ gl_Position = p; v = vec4(a[i] + float(i + 1)); }";
    let v = compile_alone(SHC_STAGE_VERTEX, vs).expect("compiles");
    assert!(trim(&v.code).iter().any(|w| text(*w).starts_with("IADD_IMM.i32")));
    let fs = "precision highp float; uniform highp int i; uniform highp float a[4];
              void main(){ gl_FragColor = vec4(a[i] + float(i)); }";
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("compiles");
    assert!(trim(&f.code).iter().any(|w| text(*w).starts_with("S32_TO_F32")));
}

/// Case 108 A's record: the block the frame uploads is the four ints at
/// words 0-3, one word each, then `u_arr`'s elements at words 4-7, one fp16
/// half in each word's low half (Mesa's `vec4[2] uniform_0`, 32 bytes); the
/// FAU the blend constants, then the four ints.
#[test]
fn case_108_a_s_block_holds_the_ints_then_the_array_a_word_an_element() {
    let f = compile_alone(SHC_STAGE_FRAGMENT, td!("case108_uniidx.frag")).expect("compiles");
    let mut rows: Vec<super::UboRow> =
        (0..4).map(|e| super::UboRow { dword: e, word: e, comps: 1, halves: false }).collect();
    rows.extend((0..4).map(|e| super::UboRow { dword: 4 + e, word: 4 + e, comps: 1, halves: true }));
    assert_eq!(f.info.ubo, rows);
    assert_eq!(&f.info.fau[4..], (0..4).map(|d| FauWord::Uniform { dword: d }).collect::<Vec<_>>());
}

/// The block of `vec4 fcols[4]` then `int fidx` (uniidx_d, uniidx_i): each
/// element two words of fp16 pairs, the int one word, 36 bytes
/// (mesa-uniidxi.pandecode:261's `Size: 36`).
fn ubo_rows_of_fcols_and_fidx() -> Vec<super::UboRow> {
    let mut rows: Vec<super::UboRow> =
        (0..4).map(|e| super::UboRow { dword: 4 * e, word: 2 * e, comps: 4, halves: true }).collect();
    rows.push(super::UboRow { dword: 16, word: 8, comps: 1, halves: false });
    rows
}

/// Case 122's fragment shader (gl_test `uniidxi`, tools/shaders/es100/
/// uniidx_i.frag): the look-up at `vec2(0.5)`, then `fcols[fidx + int(t.w *
/// 0.0)]`, whose index folds to `fidx` (no F32_TO_S32, no IADD in Mesa's
/// program: `t.w * 0.0` is 0.0), then `0.5 * (fcols[..] + t)` as two
/// `FADD.v2f16` and two `FMA.v2f16` by the table's 0.5 half
/// (tools/mali/testdata/uniidx_i.expect.json). The FAU: the blend
/// constants, `fidx`, then the promoted 0.5 and the handle.
#[test]
fn case_122_s_fragment_shader_is_byte_equal_to_mesa_26_2_1() {
    check_program_for("uniidx_i", td!("uniidx_i.vert"), td!("uniidx_i.frag"), td!("uniidx_i.expect.json"), false);
    let f = compile_alone(SHC_STAGE_FRAGMENT, td!("uniidx_i.frag")).expect("compiles");
    assert_eq!(
        &f.info.fau[4..],
        [FauWord::Uniform { dword: 16 }, FauWord::Constant(0x3f00_0000), FauWord::Constant(super::nir_fs::TEX_HANDLE)]
    );
    assert_eq!(f.info.ubo, ubo_rows_of_fcols_and_fidx());
    assert_eq!(f.info.sampler, Some(0));
}

#[cfg(not(feature = "report-es2"))]
fn prods(src: &str) -> u32 {
    module_facts(SHC_STAGE_VERTEX, src).0
}

/// A stage through `compile_module`: its productions and its use of each
/// table ([`super::Table`]).
fn module_facts(stage: u32, src: &str) -> (u32, [usize; super::Table::ALL.len()]) {
    module_facts_for(stage, src, None)
}

/// [`module_facts`] through `compile_module_for`, a vertex shader built for
/// a fragment shader's `reads`.
fn module_facts_for(stage: u32, src: &str, reads: Option<&[(u8, u8)]>) -> (u32, [usize; super::Table::ALL.len()]) {
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let l = codegen::lower_source(stage, src.as_bytes(), &[], s).expect("the front end takes it");
        let st = if stage == SHC_STAGE_VERTEX {
            crate::shaderc::online::sema::Stage::Vertex
        } else {
            crate::shaderc::online::sema::Stage::Fragment
        };
        let text = s.alloc_str(src).expect("room");
        let decls = crate::shaderc::online::reflect::interface(s, st, text).expect("the interface");
        let fs = if stage == SHC_STAGE_FRAGMENT {
            super::FsPrecision::of(&l.module, text, s).expect("the precision")
        } else {
            super::FsPrecision::default()
        };
        let sc = super::compile_module_on(&l.module, decls.uniforms, fs, reads, &[], None, s).expect("compiles");
        (sc.prods, sc.marks)
    })
    .expect("the scratch arena is free")
}

/// Every fixed table's use is measured and published: the most each
/// referenced program used (pinned, so a change that moves it is seen), and
/// the process's high-water mark ([`super::high_water`], the number the log
/// line prints when it rises) at least that much and never past the table.
#[test]
fn the_tables_high_water_marks_are_measured() {
    use super::Table;
    let mut srcs: Vec<(u32, &str)> = vec![
        (SHC_STAGE_VERTEX, TRI_VS),
        (SHC_STAGE_FRAGMENT, TRI_FS),
        (SHC_STAGE_VERTEX, TV_VS),
        (SHC_STAGE_FRAGMENT, TV_FS),
        (SHC_STAGE_VERTEX, SAMPLE_VS),
        (SHC_STAGE_FRAGMENT, SAMPLE_FS),
    ];
    for (_, vs, fs, _) in POPULATION.iter().chain(&UNIFORM_POPULATION) {
        srcs.push((SHC_STAGE_VERTEX, vs));
        srcs.push((SHC_STAGE_FRAGMENT, fs));
    }
    srcs.extend(VARYING_POPULATION.iter().map(|c| (SHC_STAGE_VERTEX, c.1)));
    srcs.extend(FRAGMENT_VARYING_POPULATION.iter().map(|c| (SHC_STAGE_FRAGMENT, c.2)));
    srcs.extend(UNITYPE_166_POPULATION.iter().map(|c| (SHC_STAGE_FRAGMENT, c.1)));
    let mut most = [0usize; Table::ALL.len()];
    for (st, src) in srcs {
        let (_, marks) = module_facts(st, src);
        for (m, u) in most.iter_mut().zip(marks) {
            *m = (*m).max(u);
        }
    }
    let got: Vec<(&str, usize, usize)> =
        Table::ALL.iter().map(|t| (t.label(), most[*t as usize], t.capacity())).collect();
    assert_eq!(
        got,
        [
            ("IR values", 118, 4608),
            ("locals", 2, 512),
            ("NIR instructions", 156, 2048),
            ("BIR instructions", 183, 1536),
            ("BIR values", 102, 65535),
            ("FAU words", 64, 128),
            ("immediates", 17, 512),
            ("uniform rows", 70, 256),
            ("fragment pair nodes", 126, 1024),
        ],
        "(table, the referenced programs' most, capacity)"
    );
    for t in Table::ALL {
        let hw = super::high_water(t);
        assert!(hw >= most[t as usize] && hw <= t.capacity(), "{t:?}: high-water {hw}");
    }
}

/// FAU page 1: one word past sel_u_fau64's, and the reference reads it
/// through page 1 (`va_select_fau_page`, fau.rs `select_fau_page`):
/// byte-equal, its words and facts.
#[test]
fn a_push_word_past_page_0_is_mesa_s_page_1() {
    let json = td!("sel_u_fau65.expect.json");
    let r = region(json, "vs.position").expect("the region");
    let pages: Vec<u64> = r.words.iter().map(|w| (w >> 57) & 3).filter(|p| *p != 0).collect();
    assert_eq!(pages, [1], "the reference reads FAU page 1 in one instruction");
    let (v, _) = check_program(SEL_U_FAU65, TRI_FS, json);
    assert_eq!(v.info.fau.len(), 65, "sel_u_fau65 pushes one word on page 1");
    /* one word less is byte-equal (the population above) and fills page 0 */
    let v = compile_alone(SHC_STAGE_VERTEX, td!("sel_u_fau64.vert")).expect("compiles");
    assert_eq!(v.info.fau.len(), 64, "sel_u_fau64 fills FAU page 0");
}

/// Past the FAU's 128 words Mesa loads the rest from the UBO (`LD_PKA` in
/// the reference): byte-equal, `u30`'s four words one `LD_PKA.i128` at
/// byte 0x78 (fau.rs `keep_loads`), and the record keeps the block's
/// layout for the frame to upload (Mesa's `ubo_mask` bit 0). A load of
/// fp16 halves past the FAU has no reference and stays refused.
#[test]
fn a_uniform_past_128_words_is_mesa_s_ubo_load() {
    let r = region(td!("sel_u_fau130.expect.json"), "vs.position").expect("the region");
    let ops: Vec<_> = r.words.iter().map(|w| isa::decode(*w).expect("decodes").op.info().mnemonic).collect();
    assert!(ops.iter().any(|m| m.starts_with("LD_PKA")), "{ops:?}");
    /* the shader NIR path keeps no block and refuses (mod.rs
     * `finish_passes_nir`) */
    if cfg!(mali_snir) {
        refused_or_compiles(SHC_STAGE_VERTEX, SEL_U_FAU130);
        return;
    }
    let (v, _) = check_program(SEL_U_FAU130, TRI_FS, td!("sel_u_fau130.expect.json"));
    assert_eq!(v.info.fau.len(), 128, "the FAU is full: 6 sysval words, u0 to u29, the load's offset and a constant");
    let rows: Vec<u16> = v.info.ubo.iter().map(|r| r.word).collect();
    assert_eq!(rows, (0..31).map(|k| 4 * k).collect::<Vec<_>>(), "the block's rows are kept, a vec4 each");
    /* a program whose uniforms all fit keeps none */
    let v = compile_alone(SHC_STAGE_VERTEX, td!("sel_u_fau64.vert")).expect("compiles");
    assert!(v.info.ubo.is_empty(), "sel_u_fau64 loads nothing from the block");
    assert_eq!(gap(SHC_STAGE_VERTEX, &fp16_uniforms_past_the_fau()), MaliError::UboFallback);
}

/// A vertex shader of 62 mediump vec4 uniforms read in `.w`, two fp16
/// words each: 124 words after the 6 sysval words do not fit the FAU, and
/// what stays would be Mesa's `LD_PKA` of fp16 halves, which has no
/// reference ([`MaliError::UboFallback`]).
fn fp16_uniforms_past_the_fau() -> String {
    let decl: String = (0..62).map(|i| format!("uniform mediump vec4 u{i}; ")).collect();
    let chain = |x: &str, from: usize| {
        (from + 1..from + 30)
            .step_by(2)
            .fold(format!("{x} * u{from}.w"), |c, i| format!("({c} + u{i}.w) * u{}.w", i + 1))
    };
    let (z, w) = (chain("a_pos.z", 0), chain("a_pos.w", 31));
    format!("attribute vec4 a_pos; {decl} void main(){{ gl_Position = vec4(a_pos.xy, {z}, {w}); }}")
}

/// A chain of additions is reassociated by GLSL's do_rebalance_tree when
/// it is not a whole right-hand side (a constructor's lane is the operand
/// of a swizzle): the reference adds two uniform words in one FADD, which
/// the chain's order never does, `(a_pos.x + u0.x) + (u1.x + u2.x)`
/// (glsl.rs `dsw`). Byte-equal; one whose leaf is a local GLSL may graft
/// is refused.
#[test]
fn a_chain_of_additions_is_mesa_s_rebalanced_tree() {
    let r = region(td!("sel_u_rebalance.expect.json"), "vs.position").expect("the region");
    let two_fau = |words: &[u64]| {
        words.iter().any(|w| {
            let i = isa::decode(*w).expect("decodes");
            i.op.info().mnemonic == "FADD.f32" && (w & 0xc0) == 0x80 && ((w >> 8) & 0xc0) == 0x80
        })
    };
    assert!(two_fau(&r.words), "the reference adds two uniform words");
    let (v, _) = check_program(SEL_U_REBALANCE, TRI_FS, td!("sel_u_rebalance.expect.json"));
    assert!(two_fau(&vs_regions(&v).0));
    refused_or_compiles(SHC_STAGE_VERTEX, REBALANCE_GRAFT);
}

/// The gaps that need a large program, each reached by one.
fn stress_cases() -> Vec<(u32, String, MaliError)> {
    const VS: u32 = SHC_STAGE_VERTEX;
    /* a program has no instruction table to fill: its table grows in the
     * scratch arena (bir.rs Prog::new_in), and the per-program value
     * tables (docs/notes/mali-fs-arith.md 5.14) have no cap to reach
     * either (`unreachable_from_es100`) */
    /* 516 distinct fused addends, four a statement: past the constant
     * histogram's 512 (fau.rs MAX_CONSTANTS) */
    let mut body = String::new();
    let mut prev = "a".to_string();
    for s in 0..129 {
        let cs: Vec<String> = (0..4).map(|i| format!("{}.3", 4 * s + i + 3)).collect();
        body += &format!("vec4 t{s} = {prev} * u + vec4({}); ", cs.join(", "));
        prev = format!("t{s}");
    }
    let consts = format!("attribute vec4 a; uniform vec4 u; void main(){{ {body} gl_Position = {prev}; }}");
    /* 20 vec4 temporaries, summed, then each read again against the sum:
     * all 80 words live at once, past the full file's 64 (ra.rs; the
     * shape of tests/mali_gm2_terrain_ra.rs's references, whose 7 and 10
     * temporaries the full file holds) */
    let temps: String = (0..20).map(|i| format!("vec4 t{i} = a * {}.0 + p; ", i + 2)).collect();
    let sum: Vec<String> = (0..20).map(|i| format!("t{i}")).collect();
    let reads: Vec<String> = (0..20).map(|i| format!("t{i} * (s + {}.0)", i + 2)).collect();
    let spill = format!(
        "attribute vec4 a; void main(){{ vec4 p = a * a.yzwx; {temps}vec4 s = {}; gl_Position = {}; }}",
        sum.join(" + "),
        reads.join(" + ")
    );
    /* a fused multiply-add chain: three vectorised nodes a step and pair,
     * as many steps as pass the pair graph's cap */
    let chain = format!(
        "precision mediump float; varying vec4 a; varying vec4 b; void main(){{ vec4 t = a; {} gl_FragColor = t; }}",
        "t = t * b + a; ".repeat(super::nir_fs::MAX_PAIR_NODES / 6 + 6)
    );
    vec![
        (SHC_STAGE_FRAGMENT, chain, MaliError::FragmentTooLarge),
        (VS, consts, MaliError::TooManyConstants),
        (VS, spill, MaliError::Spill),
    ]
}

/* ---- varyings (L3): the shim references ------------------------------ */

/// The varying population, step one: vertex shaders writing several
/// varyings, each the copy of a whole attribute (drawn with `drm_shim_ref.sh
/// run`, Mesa 26.2.1 on drm-shim, the work3 build; extracted by
/// `pan_ref_diff.py extract --draw`). Per case: name, VS, FS, expect.json
/// and the generic layout as (components, byte offset) in the layout's
/// order; the trace's "Varying allocation" (the IDVS VARY_SIZE, bytes) is
/// held to the frame builder's reading of the record in
/// src/mali/program_tests.rs. Each
/// one's fragment shader reads every varying, so Mesa's link keeps them
/// all; the fragment programs are not compared here (the fragment side
/// reads one varying today).
#[allow(clippy::type_complexity)]
const VARYING_POPULATION: [(&str, &str, &str, &str, &[(u8, u16)]); 13] = [
    (
        "sel_v_color_uv",
        td!("sel_v_color_uv.vert"),
        td!("sel_v_color_uv.frag"),
        td!("sel_v_color_uv.expect.json"),
        &[(4, 0), (2, 16)],
    ),
    (
        "sel_v_color_uv_declared_reversed",
        td!("sel_v_color_uv_declared_reversed.vert"),
        td!("sel_v_color_uv_declared_reversed.frag"),
        td!("sel_v_color_uv_declared_reversed.expect.json"),
        &[(4, 0), (2, 16)],
    ),
    (
        "sel_v_color_uv_written_reversed",
        td!("sel_v_color_uv_written_reversed.vert"),
        td!("sel_v_color_uv_written_reversed.frag"),
        td!("sel_v_color_uv_written_reversed.expect.json"),
        &[(4, 0), (2, 16)],
    ),
    ("sel_v_v4v4", td!("sel_v_v4v4.vert"), td!("sel_v_v4v4.frag"), td!("sel_v_v4v4.expect.json"), &[(4, 0), (4, 16)]),
    (
        "sel_v_v4v4_written_reversed",
        td!("sel_v_v4v4_written_reversed.vert"),
        td!("sel_v_v4v4_written_reversed.frag"),
        td!("sel_v_v4v4_written_reversed.expect.json"),
        &[(4, 0), (4, 16)],
    ),
    (
        "sel_v_v4_float",
        td!("sel_v_v4_float.vert"),
        td!("sel_v_v4_float.frag"),
        td!("sel_v_v4_float.expect.json"),
        &[(4, 0), (1, 16)],
    ),
    (
        "sel_v_v4_vec3",
        td!("sel_v_v4_vec3.vert"),
        td!("sel_v_v4_vec3.frag"),
        td!("sel_v_v4_vec3.expect.json"),
        &[(4, 0), (3, 16)],
    ),
    (
        "sel_v_v4v4v2",
        td!("sel_v_v4v4v2.vert"),
        td!("sel_v_v4v4v2.frag"),
        td!("sel_v_v4v4v2.expect.json"),
        &[(4, 0), (4, 16), (2, 32)],
    ),
    /* step (c): varyings computed from an attribute */
    (
        "sel_v_attr_times_uniform",
        td!("sel_v_attr_times_uniform.vert"),
        td!("sel_v_attr_times_uniform.frag"),
        td!("sel_v_attr_times_uniform.expect.json"),
        &[(4, 0)],
    ),
    (
        "sel_v_attr_plus_const",
        td!("sel_v_attr_plus_const.vert"),
        td!("sel_v_attr_plus_const.frag"),
        td!("sel_v_attr_plus_const.expect.json"),
        &[(2, 0)],
    ),
    (
        "sel_v_swizzle",
        td!("sel_v_swizzle.vert"),
        td!("sel_v_swizzle.frag"),
        td!("sel_v_swizzle.expect.json"),
        &[(2, 0)],
    ),
    (
        "sel_v_shared_with_position",
        td!("sel_v_shared_with_position.vert"),
        td!("sel_v_shared_with_position.frag"),
        td!("sel_v_shared_with_position.expect.json"),
        &[(4, 0)],
    ),
    (
        "sel_v_attr_fma",
        td!("sel_v_attr_fma.vert"),
        td!("sel_v_attr_fma.frag"),
        td!("sel_v_attr_fma.expect.json"),
        &[(4, 0)],
    ),
];

#[test]
fn the_varying_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    let mut regions = 0;
    for (name, vs, fs, json, layout) in VARYING_POPULATION {
        regions += 1 + region(json, "vs.varying").is_some() as usize;
        let r = std::panic::catch_unwind(|| {
            let v = check_vs_in(vs, fs, json, VIEWPORT_64X64);
            let generic: Vec<(u8, u16)> =
                v.info.varyings.iter().filter(|s| s.section == Section::Generic).map(|s| (s.comps, s.offset)).collect();
            assert_eq!(generic, layout, "the generic layout");
        });
        if let Err(e) = r {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), VARYING_POPULATION.len(), failed.join("\n"));
    assert_eq!((VARYING_POPULATION.len(), regions), (13, 26), "(programs, vertex regions) compared");
}

/// Two vec2 varyings: GLSL's link packs them into one slot, the second at
/// byte 8, and the fragment shader reads both with one four-lane LD_VAR at
/// byte 0. Both stages are byte-equal to the shim's (Mesa 26.2.1's GL
/// driver, the GLSL path).
#[test]
fn two_varyings_in_one_slot_are_mesa_s_packed_varyings() {
    let r = region(td!("sel_v_packed.expect.json"), "fs.fragment").expect("the region");
    let ld: Vec<String> = r.words.iter().map(|w| text(*w)).filter(|t| t.starts_with("LD_VAR")).collect();
    assert_eq!(ld.len(), 1, "{ld:?}");
    assert!(ld[0].contains(".v4") && ld[0].contains("index:0x0"), "{ld:?}");
    check_program(td!("sel_v_packed.vert"), td!("sel_v_packed.frag"), td!("sel_v_packed.expect.json"));
}

/// A fragment shader's product with a constant: one constant pair a
/// product (`v * 0.5`, `0.5 * v` keeping the order), `* 2.0` an fadd after
/// the fusion, a pair per lane pair, a constant addend fused. Each drawn
/// with `drm_shim_ref.sh run` (the work3 build of 2026-10-19), with gl_test's
/// passthrough.vert, both stages compared.
const FS_CONST_POPULATION: [(&str, &str, &str, &str); 5] = [
    ("sel_f_const_h", PASSTHROUGH_VS, td!("sel_f_const_h.frag"), td!("sel_f_const_h.expect.json")),
    ("sel_f_const_hc", PASSTHROUGH_VS, td!("sel_f_const_hc.frag"), td!("sel_f_const_hc.expect.json")),
    ("sel_f_const_t", PASSTHROUGH_VS, td!("sel_f_const_t.frag"), td!("sel_f_const_t.expect.json")),
    ("sel_f_const_q", PASSTHROUGH_VS, td!("sel_f_const_q.frag"), td!("sel_f_const_q.expect.json")),
    ("sel_f_const_hf", PASSTHROUGH_VS, td!("sel_f_const_hf.frag"), td!("sel_f_const_hf.expect.json")),
];

#[test]
fn the_fragment_constant_products_are_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in FS_CONST_POPULATION {
        if let Err(e) = std::panic::catch_unwind(|| check_program(vs, fs, json)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), FS_CONST_POPULATION.len(), failed.join("\n"));
}

/// A fragment shader's fneg: stored (`-v`, `-(v * 0.5)`, a pair of `*
/// -1.0`), an fadd's operand (`1.0 - v`, `v.xy - v.zw`, `1.0 - (a + b)`), a
/// negated constant addend fused (`v * 0.5 - 0.25`) and a negated product
/// fused (`0.5 - v * 0.5`). Each drawn with `drm_shim_ref.sh run` (the work3
/// build of 2026-10-19), with gl_test's passthrough.vert, both stages
/// compared.
const FS_NEG_POPULATION: [(&str, &str, &str, &str); 8] = [
    ("sel_f_neg_n", PASSTHROUGH_VS, td!("sel_f_neg_n.frag"), td!("sel_f_neg_n.expect.json")),
    ("sel_f_neg_nm", PASSTHROUGH_VS, td!("sel_f_neg_nm.frag"), td!("sel_f_neg_nm.expect.json")),
    ("sel_f_neg_m1", PASSTHROUGH_VS, td!("sel_f_neg_m1.frag"), td!("sel_f_neg_m1.expect.json")),
    ("sel_f_neg_om", PASSTHROUGH_VS, td!("sel_f_neg_om.frag"), td!("sel_f_neg_om.expect.json")),
    ("sel_f_neg_sub", PASSTHROUGH_VS, td!("sel_f_neg_sub.frag"), td!("sel_f_neg_sub.expect.json")),
    ("sel_f_neg_ns", PASSTHROUGH_VS, td!("sel_f_neg_ns.frag"), td!("sel_f_neg_ns.expect.json")),
    ("sel_f_neg_hm", PASSTHROUGH_VS, td!("sel_f_neg_hm.frag"), td!("sel_f_neg_hm.expect.json")),
    ("sel_f_neg_mh", PASSTHROUGH_VS, td!("sel_f_neg_mh.frag"), td!("sel_f_neg_mh.expect.json")),
];

#[test]
fn the_fragment_negations_are_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in FS_NEG_POPULATION {
        if let Err(e) = std::panic::catch_unwind(|| check_program(vs, fs, json)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), FS_NEG_POPULATION.len(), failed.join("\n"));
}

/// A fragment shader's fabs: stored (`abs(v)`, `abs(-v)` its fabs,
/// `-abs(v)` one FADD of both modifiers, `abs(v - 0.5)` after an
/// FADD_IMM), an FADD's operand (`abs(abs(v) - 0.5)`, `1.0 - abs(v * 2.0 -
/// 1.0)` the negated fabs), and an FMA's, which has no abs modifier, so the
/// fabs is its own FADD (`abs(v) * 0.5`). Each drawn with `drm_shim_ref.sh
/// run` (the work3 build of 2026-10-19), with gl_test's passthrough.vert,
/// both stages compared.
const FS_ABS_POPULATION: [(&str, &str, &str, &str); 7] = [
    ("sel_f_abs_a", PASSTHROUGH_VS, td!("sel_f_abs_a.frag"), td!("sel_f_abs_a.expect.json")),
    ("sel_f_abs_an", PASSTHROUGH_VS, td!("sel_f_abs_an.frag"), td!("sel_f_abs_an.expect.json")),
    ("sel_f_abs_na", PASSTHROUGH_VS, td!("sel_f_abs_na.frag"), td!("sel_f_abs_na.expect.json")),
    ("sel_f_abs_as", PASSTHROUGH_VS, td!("sel_f_abs_as.frag"), td!("sel_f_abs_as.expect.json")),
    ("sel_f_abs_aa", PASSTHROUGH_VS, td!("sel_f_abs_aa.frag"), td!("sel_f_abs_aa.expect.json")),
    ("sel_f_abs_oa", PASSTHROUGH_VS, td!("sel_f_abs_oa.frag"), td!("sel_f_abs_oa.expect.json")),
    ("sel_f_abs_am", PASSTHROUGH_VS, td!("sel_f_abs_am.frag"), td!("sel_f_abs_am.expect.json")),
];

#[test]
fn the_fragment_absolute_values_are_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in FS_ABS_POPULATION {
        if let Err(e) = std::panic::catch_unwind(|| check_program(vs, fs, json)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), FS_ABS_POPULATION.len(), failed.join("\n"));
}

/// The fragment varying population: fragment shaders reading several
/// varyings, each by its byte offset in Mesa's load order, and the colour's
/// fp16 arithmetic over them (nir_fs.rs). Each was drawn with
/// `drm_shim_ref.sh run` and is compared whole, both stages; together they
/// draw every production the vectoriser admits (nir_fs.rs `ADMITTED`,
/// `the_fragment_productions_are_the_references`).
const FRAGMENT_VARYING_POPULATION: [(&str, &str, &str, &str); 20] = [
    ("sel_v_color_uv", td!("sel_v_color_uv.vert"), td!("sel_v_color_uv.frag"), td!("sel_v_color_uv.expect.json")),
    (
        "sel_v_uv_times_color",
        td!("sel_v_uv_times_color.vert"),
        td!("sel_v_uv_times_color.frag"),
        td!("sel_v_uv_times_color.expect.json"),
    ),
    (
        "sel_v_v4_times_v4",
        td!("sel_v_v4_times_v4.vert"),
        td!("sel_v_v4_times_v4.frag"),
        td!("sel_v_v4_times_v4.expect.json"),
    ),
    /* step (d): sums, fused products, a lane alone, swizzles, a uniform */
    ("sel_v_v4v4", td!("sel_v_v4v4.vert"), td!("sel_v_v4v4.frag"), td!("sel_v_v4v4.expect.json")),
    ("sel_v_v4_float", td!("sel_v_v4_float.vert"), td!("sel_v_v4_float.frag"), td!("sel_v_v4_float.expect.json")),
    ("sel_v_v4_vec3", td!("sel_v_v4_vec3.vert"), td!("sel_v_v4_vec3.frag"), td!("sel_v_v4_vec3.expect.json")),
    ("sel_v_v4v4v2", td!("sel_v_v4v4v2.vert"), td!("sel_v_v4v4v2.frag"), td!("sel_v_v4v4v2.expect.json")),
    (
        "sel_v_half_reused",
        td!("sel_v_half_reused.vert"),
        td!("sel_v_half_reused.frag"),
        td!("sel_v_half_reused.expect.json"),
    ),
    (
        "sel_v_swizzle_zwxy",
        td!("sel_v_swizzle_zwxy.vert"),
        td!("sel_v_swizzle_zwxy.frag"),
        td!("sel_v_swizzle_zwxy.expect.json"),
    ),
    (
        "sel_v_swizzle_yxwz",
        td!("sel_v_swizzle_yxwz.vert"),
        td!("sel_v_swizzle_yxwz.frag"),
        td!("sel_v_swizzle_yxwz.expect.json"),
    ),
    (
        "sel_v_varying_uniform_fma",
        td!("sel_v_varying_uniform_fma.vert"),
        td!("sel_v_varying_uniform_fma.frag"),
        td!("sel_v_varying_uniform_fma.expect.json"),
    ),
    (
        "sel_v_varying_plus_uniform",
        td!("sel_v_varying_plus_uniform.vert"),
        td!("sel_v_varying_plus_uniform.frag"),
        td!("sel_v_varying_plus_uniform.expect.json"),
    ),
    /* every operand form in every place the vectoriser admits */
    (
        "sel_v_swizzled_times",
        td!("sel_v_swizzled_times.vert"),
        td!("sel_v_swizzled_times.frag"),
        td!("sel_v_swizzled_times.expect.json"),
    ),
    (
        "sel_v_plus_float",
        td!("sel_v_plus_float.vert"),
        td!("sel_v_plus_float.frag"),
        td!("sel_v_plus_float.expect.json"),
    ),
    (
        "sel_v_fma_plus_vec3",
        td!("sel_v_fma_plus_vec3.vert"),
        td!("sel_v_fma_plus_vec3.frag"),
        td!("sel_v_fma_plus_vec3.expect.json"),
    ),
    (
        "sel_v_fma_plus_uniform",
        td!("sel_v_fma_plus_uniform.vert"),
        td!("sel_v_fma_plus_uniform.frag"),
        td!("sel_v_fma_plus_uniform.expect.json"),
    ),
    ("sel_v_sum_times", td!("sel_v_sum_times.vert"), td!("sel_v_sum_times.frag"), td!("sel_v_sum_times.expect.json")),
    ("sel_v_float_fma", td!("sel_v_float_fma.vert"), td!("sel_v_float_fma.frag"), td!("sel_v_float_fma.expect.json")),
    (
        "sel_v_product_of_three",
        td!("sel_v_product_of_three.vert"),
        td!("sel_v_product_of_three.frag"),
        td!("sel_v_product_of_three.expect.json"),
    ),
    (
        "sel_v_swizzled_fma",
        td!("sel_v_swizzled_fma.vert"),
        td!("sel_v_swizzled_fma.frag"),
        td!("sel_v_swizzled_fma.expect.json"),
    ),
];

#[test]
fn the_fragment_varying_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    let mut regions = 0;
    for (name, vs, fs, json) in FRAGMENT_VARYING_POPULATION {
        regions += 2 + region(json, "vs.varying").is_some() as usize;
        let r = std::panic::catch_unwind(|| {
            let (v, f) = check_program(vs, fs, json);
            /* the link's rule: each varying the fragment shader reads at the
             * vertex shader's offset */
            for s in &f.info.varyings {
                assert!(v.info.varyings.iter().any(|x| x.varying == s.varying && x.offset == s.offset), "{s:?}");
            }
        });
        if let Err(e) = r {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {} differ:\n{}",
        failed.len(),
        FRAGMENT_VARYING_POPULATION.len(),
        failed.join("\n")
    );
    assert_eq!((FRAGMENT_VARYING_POPULATION.len(), regions), (20, 60), "(programs, regions) compared");
}

/// The varyings Mesa's link moves, rewrites or merges (nir_opt_varyings),
/// so that the layout is not the vertex stage's alone: a constant lane is
/// moved and a lane of uniforms alone rewritten (both lowered), two lanes
/// of equal value merged (refused by its own gap).
#[test]
fn varyings_mesa_s_link_moves_or_merges() {
    let stores = |json: &str| {
        let r = region(json, "vs.varying").expect("a varying program");
        r.words.iter().filter(|w| text(**w).starts_with("STORE")).count()
    };
    /* vec4(a_t, 0.0, 1.0): the two constant lanes are not stored, by the
     * vertex shader alone either (built without them) */
    assert_eq!(stores(td!("sel_v_const.expect.json")), 2);
    let alone = compile_alone(SHC_STAGE_VERTEX, td!("sel_v_const.vert")).expect("sel_v_const.vert compiles alone");
    let (_, var) = vs_regions(&alone);
    assert_eq!(var.iter().filter(|w| text(**w).starts_with("STORE")).count(), 2);
    /* a uniform alone: an exact ffma(u, 0, u) per lane, the fragment
     * shader's load flat; both stages the shim's to the byte */
    let r = region(td!("sel_v_uniform.expect.json"), "vs.varying").expect("a varying program");
    let fmas = r.words.iter().map(|w| text(*w)).filter(|t| t.starts_with("FMA.f32") && t.contains(", 0x0, u")).count();
    assert_eq!(fmas, 4);
    check_linked(td!("sel_v_uniform.vert"), td!("sel_v_uniform.frag"), td!("sel_v_uniform.expect.json"));
    /* two varyings of equal value: one slot, one four-lane load */
    assert_eq!(stores(td!("sel_v_duplicate.expect.json")), 4);
    let fs = region(td!("sel_v_duplicate.expect.json"), "fs.fragment").expect("fs.fragment");
    assert_eq!(fs.words.iter().filter(|w| text(**w).starts_with("LD_VAR")).count(), 1);
    /* the vertex shader alone is built without the equal lanes, as without
     * its constant ones: one varying's four stores */
    let alone =
        compile_alone(SHC_STAGE_VERTEX, td!("sel_v_duplicate.vert")).expect("sel_v_duplicate.vert compiles alone");
    let (_, var) = vs_regions(&alone);
    assert_eq!(var.iter().filter(|w| text(**w).starts_with("STORE")).count(), 4);
}

/// The ISA ops the varying populations add to the corpus's and the
/// uniform population's, derived from their programs: FADD.v2f16 only,
/// pinned by name, so a new op fails here until a reference has it.
#[test]
fn the_ops_the_varying_populations_add_are_pinned() {
    let ops_of = |srcs: &[(u32, &str)]| {
        let mut ops = std::collections::BTreeSet::new();
        for (st, src) in srcs {
            for &w in compile_alone(*st, src).unwrap().code.iter().filter(|w| **w != 0) {
                ops.insert(isa::decode(w).expect("our word decodes").op.info().mnemonic);
            }
        }
        ops
    };
    let mut before: Vec<(u32, &str)> = vec![
        (SHC_STAGE_VERTEX, TRI_VS),
        (SHC_STAGE_FRAGMENT, TRI_FS),
        (SHC_STAGE_VERTEX, TV_VS),
        (SHC_STAGE_FRAGMENT, TV_FS),
        (SHC_STAGE_VERTEX, SAMPLE_VS),
        (SHC_STAGE_FRAGMENT, SAMPLE_FS),
    ];
    for (_, vs, fs, _) in UNIFORM_POPULATION {
        before.push((SHC_STAGE_VERTEX, vs));
        before.push((SHC_STAGE_FRAGMENT, fs));
    }
    let mut varyings: Vec<(u32, &str)> = VARYING_POPULATION.iter().map(|c| (SHC_STAGE_VERTEX, c.1)).collect();
    varyings.extend(FRAGMENT_VARYING_POPULATION.iter().map(|c| (SHC_STAGE_FRAGMENT, c.2)));
    let (before, after) = (ops_of(&before), ops_of(&varyings));
    let new: Vec<_> = after.difference(&before).collect();
    assert_eq!(new, [&"FADD.v2f16"], "{after:?}");
}

/// The vectoriser's productions (nir_fs.rs `prod`: an operand form in a
/// place) are exactly the ones the references draw: the fragment shaders
/// of every population, compiled, make `ADMITTED` and nothing else, so
/// a production the code admits is never one no reference has.
#[test]
fn the_fragment_productions_are_the_references() {
    let mut fs: Vec<&str> = vec![TRI_FS, TV_FS, SAMPLE_FS];
    fs.extend(POPULATION.iter().map(|c| c.2));
    fs.extend(UNIFORM_POPULATION.iter().map(|c| c.2));
    fs.extend(FRAGMENT_VARYING_POPULATION.iter().map(|c| c.2));
    fs.extend(FS_CONST_POPULATION.iter().map(|c| c.2));
    fs.extend(FS_NEG_POPULATION.iter().map(|c| c.2));
    fs.extend(FS_ABS_POPULATION.iter().map(|c| c.2));
    fs.extend(TEXTURE_POPULATION.iter().map(|c| c.2));
    /* the constant coordinate and the run-time index (#32 (b)) */
    fs.extend([td!("tex_coord_const.frag"), td!("vtl_fs.frag"), td!("uniidx_d.frag"), td!("uniidx_i.frag")]);
    fs.extend(UNIARRAY_POPULATION.iter().map(|c| c.2));
    /* the narrowed gl_FragCoord pair under a product (`Mk` at `MulA`) */
    fs.push(td!("prec_84.frag"));
    /* two look-ups fused (case 2's texture2) */
    fs.push(td!("texmore_2.frag"));
    /* a uniform's pair first in a sum (case 75), two lanes of loads the
     * link keeps whole as a word (case 78) */
    fs.extend([td!("varyconst_75_immneg.frag"), td!("varyconst_78_matvary.frag")]);
    /* a uniform's component first in a product, a look-up's word second in
     * a product and its fusion (case 166) */
    fs.extend(UNITYPE_166_POPULATION.iter().map(|c| c.1));
    /* a varying's lanes swapped under an fneg (`-a2.yx`) */
    fs.push(td!("fsneg_swapped.frag"));
    /* glmark2's fragment arithmetic (a constant pair first in a fused
     * product, gm2_fsarith_1) */
    fs.extend(GM2_FS_ARITH);
    /* terrain's `mix(a, b, 1.0 - c)` of three look-ups: a look-up's word
     * negated and the `ffma`'s addend (gm2_texswz_5) */
    fs.push(td!("gm2_texswz_5.frag"));
    /* dEQP's operator colour: a lane alone beside a constant, fused
     * (`Mk` at `FmaA`), and `vec2(fneg(x), 0.0)`'s product by (-1.0, 1.0)
     * (plan #377, constop) */
    fs.extend([td!("deqp_constop_op_abs_mediump_float_fs.frag"), td!("deqp_constop_op_minus_lowp_float_fs.frag")]);
    /* dEQP's `res += u_arr[k]` over a mediump vec4 array: the running sum
     * first (`Op` at `AddA`), and two elements read at run-time indices
     * summed (`Ubo` at `AddB`) (plan #377, uniarray) */
    fs.extend([td!("deqp_uniarray_vec4_const_fs.frag"), td!("deqp_uniarray_dyn_vec4_fs.frag")]);
    /* dEQP's factored constant matrix product: a lane first in a product
     * of two lanes (`Splat` at `MulA`, `FMA.v2f16 r1, r0.h00, u2.w0`), and a
     * product and an fneg packed (plan #377, misc) */
    fs.extend([td!("deqp_misc_constmat_mat4_mediump.frag"), td!("deqp_misc_constmat_mat2_mediump.frag")]);
    /* glmark2 jellyfish 8ee5's `mix` of two vec3 uniforms: a uniform first
     * in a sum (`Uniform` at `AddA`) and a uniform under the negation
     * (`Uniform` at `NegSrc`), `FADD.v2f16 r1, u2.w1, u2.w0.neg`
     * (plan #367 fsoperand) */
    fs.push(td!("gm2_fsop_4.frag"));
    /* dEQP's `in0 * v_in1.wzyx`: a swapped pair second in a product
     * (`HalfSwapped` at `MulB`, `FMA.v2f16 r2, r0.h00, r2^.h10, 0x0.neg`)
     * (plan #387 mali-train-3a, opform O3) */
    fs.push(td!("deqp_opform_mul_float_vec4.frag"));
    /* built for their vertex shaders' link constants and equal lanes: one
     * lane in both halves of an output word (gm2_arithconst_3's three
     * equal colour lanes) */
    /* (and a pair swapped as an output word, `HalfSwapped` at `Output`:
     * deqp_fsopform_ho_attrloc_vec2's `vec4(a_0.xy, a_0.yx)`, `IADD.v2u16
     * r1, r0.h10, 0x0`; plan #494 attrloc-refusal, fsopform FO5) */
    let linked = [
        (td!("gm2_arithconst_3.vert"), td!("gm2_arithconst_3.frag")),
        (td!("deqp_fsopform_ho_attrloc_vec2.vert"), td!("deqp_fsopform_ho_attrloc_vec2.frag")),
    ];
    let mut seen = 0u128;
    for (vs, src) in fs.iter().map(|f| (None, *f)).chain(linked.iter().map(|(v, f)| (Some(*v), *f))) {
        let _k = store::test_keep();
        seen |= store::with_scratch(|s| {
            let consts = vs.map_or(super::link::FsConsts::NONE, |v| {
                super::fs_constants(v.as_bytes(), src.as_bytes(), s)
                    .expect("the vertex shader's link constants")
                    .unwrap_or(super::link::FsConsts::NONE)
            });
            let l = codegen::lower_source(SHC_STAGE_FRAGMENT, src.as_bytes(), &[], s).expect("the front end takes it");
            let text = s.alloc_str(src).expect("room");
            let prec =
                super::FsPrecision { consts, ..super::FsPrecision::of(&l.module, text, s).expect("the precision") };
            assert!(!prec.highp, "the vectoriser's populations are mediump");
            let mut f = super::nir_fs::walk(&l.module, s, prec).expect("the walk");
            let st = crate::shaderc::online::sema::Stage::Fragment;
            let decls = crate::shaderc::online::reflect::interface(s, st, text).expect("the interface");
            let highp = |name: &str| {
                decls
                    .uniforms
                    .iter()
                    .any(|u| u.name == name && u.precision == crate::shaderc::online::ast::Precision::High)
            };
            super::nir_fs::layout(&mut f, &l.module, None).expect("the layout");
            let mut p = super::prog(s).expect("room");
            let ubo = super::select::UboLayout::fs16(&l.module, &f.nir, &highp).expect("the block");
            super::nir_fs::select(&mut p, &mut f, &ubo, s).expect("selected");
            f.prods
        })
        .expect("the scratch arena is free");
    }
    assert_eq!(seen, super::nir_fs::ADMITTED, "drawn {seen:#x}, admitted {:#x}", super::nir_fs::ADMITTED);
}

/* ---- textures (L3, 2026-10-19) ------------------------------------------ */

/// The texture population: each program pair drawn once on the shim
/// (`drm_shim_ref.sh run ... --uniform-values`, Mesa 26.2.1; gl_ref.py
/// binds each sampler its own 2x2 RGBA8 texture) and compared whole, both
/// stages.
const TEXTURE_POPULATION: [(&str, &str, &str, &str, u8); 2] = [
    ("sel_t_tex", td!("sel_t_tex.vert"), td!("sel_t_tex.frag"), td!("sel_t_tex.expect.json"), 0),
    ("sel_t_second", td!("sel_t_tex.vert"), td!("sel_t_second.frag"), td!("sel_t_second.expect.json"), 1),
];

#[test]
fn the_texture_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    let mut regions = 0;
    for (name, vs, fs, json, binding) in TEXTURE_POPULATION {
        regions += 2 + region(json, "vs.varying").is_some() as usize;
        let r = std::panic::catch_unwind(|| {
            let (_, f) = check_program(vs, fs, json);
            /* the frame builder binds this sampler's texture at index 0 */
            assert_eq!(f.info.sampler, Some(binding), "the sampler read");
            /* an implicit LOD: the quads' helpers (the shim's NIR prints
             * needs_coarse_quad_helper_invocations: true) */
            assert!(f.info.helper_threads, "the look-up needs helper threads");
        });
        if let Err(e) = r {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), TEXTURE_POPULATION.len(), failed.join("\n"));
    assert_eq!((TEXTURE_POPULATION.len(), regions), (2, 6), "(programs, regions) compared");
}

/// gl_test case 2 texture2 (tools/shaders/gl_test_es100/texture2.frag, as
/// tools/mali/testdata/texmore_2.frag, #33): two look-ups in one mediump
/// shader, `u_tex0` and `u_tex1` at one vec2 varying. Mesa numbers the
/// samplers the program reads in their declaration order, so the handles
/// are the pushed words `20001800` and `20011801` (`MOV.i32 r2, u2.w0`,
/// `MOV.i32 r4, u2.w1`), both look-ups read the one coordinate load
/// `@r0:r1`, and the blue lane, paired with the alpha's 1.0, is one lane
/// (`FMA.v2f16 r1, r1.h00, ..`, then `MKVEC.v2i16 r1, r1^.h0, u3.w0.h0`).
/// Byte-equal to the shim in both stages (texmore_2.expect.json, extracted
/// from texmore_2.trace; docs/notes/mali-texture-lookups.md section 1).
#[test]
fn case2_two_look_ups_are_byte_equal_to_mesa_26_2_1() {
    let (_, f) = check_program(td!("texmore_2.vert"), td!("texmore_2.frag"), td!("texmore_2.expect.json"));
    assert_eq!(f.info.samplers, [0, 1], "the bindings at descriptor indices 0 and 1");
    assert_eq!(f.info.sampler, Some(0));
    assert!(f.info.helper_threads);
    let handles: Vec<_> =
        f.info.fau.iter().filter(|w| matches!(w, FauWord::Constant(0x2000_1800 | 0x2001_1801))).collect();
    assert_eq!(handles, [&FauWord::Constant(0x2000_1800), &FauWord::Constant(0x2001_1801)]);
}

/// The texel word as a product's first factor, which case 2's fusion
/// admits (`prod(Tex, MulA)`): gl_test case 91's hdrscale
/// (tools/shaders/es100/hdrscale.frag, `texture2D(hdr, v_uv) * 0.25`),
/// byte-equal to its shim reference (docs/notes/mali-fragment-outputs.md:
/// fsout_91_hdrscale.expect.json, `FMA.v2f16 r0, r0^, 0x34000000.h11,
/// 0x0.neg` per word). The frame's RGBA16F target is not this test's.
#[test]
fn case91_hdrscale_is_byte_equal_to_mesa_26_2_1() {
    const VS: &str = include_str!("../../../../tools/shaders/es100/hdrquad.vert");
    const FS: &str = include_str!("../../../../tools/shaders/es100/hdrscale.frag");
    let (_, f) = check_program(VS, FS, td!("fsout_91_hdrscale.expect.json"));
    assert_eq!(&f.info.samplers[..], [0]);
}

/// gl_test case 55's es3mrt (tools/shaders/es300/mrt2.frag: two highp
/// `layout(location = n) out vec4`, each a vec4 of a uniform struct):
/// one ATEST on output 0's alpha, then per target its words moved into
/// r0-r3 and a `BLEND.v4.f32` on `blend_descriptor_<rt>`; the first skips
/// its blend-shader stub (`target:0x2`, `r48 = program_counter + 8`), the
/// last ends the shader. Byte-equal to fsout_55_es3mrt.expect.json, whose
/// shader has the same shape under other names (ubuf.clearColor0/1;
/// docs/notes/mali-fragment-outputs.md); the reference set no uniform
/// values, so its FAU words are zeros. The program states both targets
/// (`MaliShader::colour_outputs`).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn case55_two_fragment_outputs_are_byte_equal_to_mesa_26_2_1() {
    const FS: &str = include_str!("../../../../tools/shaders/es300/mrt2.frag");
    let json = td!("fsout_55_es3mrt.expect.json");
    let f = compile_alone(SHC_STAGE_FRAGMENT, FS).expect("the fragment shader compiles");
    let rf = region(json, "fs.fragment").expect("fs.fragment");
    assert_words("fs.fragment", &trim(&f.code), &rf.words);
    assert_facts("fs.fragment", &rf, f.info.work_reg_count, f.info.preload, &f.info.fau, VIEWPORT_64X64, &|_| 0);
    assert_eq!(f.code.len(), padded_words(rf.words.len()));
    assert_eq!(f.info.colour_outputs, 0b11);
    assert!(!f.info.colour_f16);
}

/// gl_test case 106's mrt3 (tools/shaders/es300/mrt3.frag: three mediump
/// constant outputs): ATEST on the constant alpha, then per target its two
/// fp16 words moved into r0-r1 (a word the table of immediates lacks
/// pushed, `u2.w0`, `u2.w1`) and a `BLEND.v4.f16`, each but the last
/// skipping its stub. Byte-equal to fsout_106_mrt3.expect.json.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn case106_three_constant_outputs_are_byte_equal_to_mesa_26_2_1() {
    const FS: &str = include_str!("../../../../tools/shaders/es300/mrt3.frag");
    let json = td!("fsout_106_mrt3.expect.json");
    let f = compile_alone(SHC_STAGE_FRAGMENT, FS).expect("the fragment shader compiles");
    let rf = region(json, "fs.fragment").expect("fs.fragment");
    assert_words("fs.fragment", &trim(&f.code), &rf.words);
    assert_facts("fs.fragment", &rf, f.info.work_reg_count, f.info.preload, &f.info.fau, VIEWPORT_64X64, &|_| 0);
    assert_eq!(f.info.colour_outputs, 0b111);
    assert!(f.info.colour_f16);
}

/// An output past location 0 that is computed, or stored in a branch, has
/// no reference of where Mesa puts its code: still refused by name.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn a_computed_or_branched_further_output_is_refused() {
    const COMPUTED: &str = "#version 300 es\nprecision highp float; uniform vec4 u; \
        layout(location = 0) out vec4 a; layout(location = 1) out vec4 b; \
        void main(){ a = u; b = u * 2.0; }";
    const BRANCHED: &str = "#version 300 es\nprecision highp float; uniform vec4 u; \
        layout(location = 0) out vec4 a; layout(location = 1) out vec4 b; \
        void main(){ a = u; b = u; if (u.x > 0.0) b = vec4(1.0); }";
    refused_or_compiles(SHC_STAGE_FRAGMENT, COMPUTED);
    refused_or_compiles(SHC_STAGE_FRAGMENT, BRANCHED);
}

/// The descriptor index of each look-up: the rank of its sampler among the
/// ones the program reads, by binding; a sampler read twice keeps its index
/// (femtovg's filter_image reads `tex` 49 times, every handle `u8.w0`), and
/// a sampler declared but not read takes none (sel_t_second).
#[test]
fn look_ups_take_the_descriptor_index_of_their_sampler() {
    const ONE_TWICE: &str = "precision mediump float; uniform sampler2D s; varying vec2 v; \
        void main(){ gl_FragColor = texture2D(s, v) * 0.5 + texture2D(s, vec2(0.5)) * 0.25; }";
    const SECOND_FIRST: &str = "precision mediump float; uniform sampler2D a; uniform sampler2D b; varying vec2 v; \
        void main(){ gl_FragColor = texture2D(b, v) * 0.5 + texture2D(a, v) * 0.25; }";
    let f = compile_alone(SHC_STAGE_FRAGMENT, ONE_TWICE).expect("compiles");
    assert_eq!((f.info.sampler, &f.info.samplers[..]), (Some(0), &[0][..]));
    let handle = |w: &&FauWord| matches!(w, FauWord::Constant(c) if c >> 27 == 4);
    assert_eq!(f.info.fau.iter().filter(handle).collect::<Vec<_>>(), [&FauWord::Constant(super::nir_fs::TEX_HANDLE)]);
    let f = compile_alone(SHC_STAGE_FRAGMENT, SECOND_FIRST).expect("compiles");
    assert_eq!(&f.info.samplers[..], [0, 1]);
    assert_eq!(
        f.info.fau.iter().filter(handle).collect::<Vec<_>>(),
        [&FauWord::Constant(super::nir_fs::tex_handle(1)), &FauWord::Constant(super::nir_fs::tex_handle(0))]
    );
    let f = compile_alone(SHC_STAGE_FRAGMENT, td!("sel_t_second.frag")).expect("compiles");
    assert_eq!((f.info.sampler, &f.info.samplers[..]), (Some(1), &[1][..]));
}

/// The ISA ops the texture population adds to every other population's:
/// TEX_SINGLE only, pinned by name.
#[test]
fn the_ops_the_texture_population_adds_are_pinned() {
    let ops_of = |srcs: &[&str]| {
        let mut ops = std::collections::BTreeSet::new();
        for src in srcs {
            for &w in compile_alone(SHC_STAGE_FRAGMENT, src).unwrap().code.iter().filter(|w| **w != 0) {
                ops.insert(isa::decode(w).expect("our word decodes").op.info().mnemonic);
            }
        }
        ops
    };
    let mut before: Vec<&str> = vec![TRI_FS, TV_FS, SAMPLE_FS];
    before.extend(UNIFORM_POPULATION.iter().map(|c| c.2));
    before.extend(FRAGMENT_VARYING_POPULATION.iter().map(|c| c.2));
    let tex: Vec<&str> = TEXTURE_POPULATION.iter().map(|c| c.2).collect();
    let (before, after) = (ops_of(&before), ops_of(&tex));
    let new: Vec<_> = after.difference(&before).collect();
    assert_eq!(new, [&"TEX_SINGLE"], "{after:?}");
}

/* ---- the colour preload (2026-10-19) ------------------------------------ */

/// The colour preload program (preload.rs) against Mesa's: the program of
/// the pre-frame draw Mesa 26.2.1 made on the shim for gl_ref.py
/// `--second-frame` (tri.vert, tri.frag; `pan_ref_diff.py extract <trace>
/// fs.fragment=7fffffffe100`, the preload shader's VA in that trace), and
/// the board's Mesa 25.0.7 the same words (0dce654a8:tools/mali/board-ref/
/// 2026-10-19-preload/mesa/mesa-strip.pandecode, Binary 0x7fffffffe100).
/// The facts the frame builder takes: r60 and r61 preloaded, the split
/// file's 32 work registers.
#[test]
fn the_colour_preload_is_mesa_s() {
    /* the region's words (its facts are not printed for a program no draw
     * names as its fragment shader: the pre-frame draw's) */
    let json = td!("preload.expect.json");
    let mesa = after(json, "words").and_then(hex_array).expect("the preload's words");
    let (words, preload, wrc) = store::with_scratch(|s| {
        let mut out = vec![0u64; 64];
        let p = super::preload::colour(&mut out, s).expect("the preload compiles");
        (p.code.to_vec(), p.preload, p.work_reg_count)
    })
    .expect("the scratch arena is free");
    assert_words("preload", &trim(&words), &mesa);
    assert_eq!((preload >> 48, wrc), (0x3000, 32), "preload r60 r61, 32 work registers");
    /* the board's 25.0.7 words, as its dump prints them */
    let board: [u64; 7] = [
        0x6854_8004_1200_007d,
        0x0110_c218_0010_00c0,
        0x0891_c300_0000_00c0,
        0x4928_40b4_53c0_0042,
        0x787f_4008_b23c_00f0,
        0x0110_f000_0000_00c0,
        0x002f_c110_0000_f1c0,
    ];
    assert_eq!(trim(&words), board, "the board's Mesa 25.0.7 preload");
}

/// The MRT preload's colour BLEND carries the register format of an fp32
/// colour target (`Op::Blend { fmt: RegFmt::F32 }`, as `colour` builds it
/// since 4cb61ef04 replaced the f32/u32 fields by `fmt`): its words for
/// target 0 alone are the one-target preload's, and the board's.
#[test]
fn the_mrt_preload_blend_is_the_f32_blend() {
    let (one, mrt) = store::with_scratch(|s| {
        let mut a = vec![0u64; 64];
        let one = super::preload::colour(&mut a, s).expect("the preload compiles").code.to_vec();
        let mut b = vec![0u64; 64];
        let mrt = super::preload::colour_targets(&mut b, s, 1).expect("the preload compiles").code.to_vec();
        (one, mrt)
    })
    .expect("the scratch arena is free");
    assert_eq!(trim(&mrt), trim(&one), "target 0 alone is the one-target preload");
}

/// The depth/stencil preload program (`super::preload::zs`) against Mesa
/// 26.2.1's on drm-shim (preload_zs.expect.json: `gl_ref.py --second-frame
/// --depth-stencil`), and against the board's Mesa 25.0.7
/// (0dce654a8:tools/mali/board-ref/2026-10-19-preload-zs/mesa), whose ATEST reads
/// the alpha 0 (word 8) where 26.2.1's reads 1.0.
#[test]
fn the_zs_preload_is_mesa_s() {
    let json = td!("preload_zs.expect.json");
    let mesa = after(json, "words").and_then(hex_array).expect("the Z/S preload's words");
    let (words, preload, wrc) = store::with_scratch(|s| {
        let mut out = vec![0u64; 64];
        let p = super::preload::zs(&mut out, s, true, true).expect("the Z/S preload compiles");
        (p.code.to_vec(), p.preload, p.work_reg_count)
    })
    .expect("the scratch arena is free");
    assert_words("preload_zs", &trim(&words), &mesa);
    assert_eq!((preload >> 48, wrc), (0x3000, 32), "preload r60 r61, 32 work registers");
    let mut board = mesa.clone();
    board[8] = 0x407d_bc02_00ea_c07c;
    assert_eq!(&trim(&words)[..8], &board[..8], "the board's Mesa 25.0.7 words before ATEST");
    assert_eq!(trim(&words)[9], board[9], "and its ZS_EMIT");
}

/// The depth-only and the stencil-only variants of the Z/S preload against
/// Mesa 26.2.1's on drm-shim (`gl_ref.py --second-frame --depth-stencil
/// --second-clear stencil`, and `depth`): the frame clears the other plane.
#[test]
fn the_one_plane_zs_preloads_are_mesa_s() {
    for (name, json, z, s) in [
        ("depth only", td!("preload_zs_stencil.expect.json"), true, false),
        ("stencil only", td!("preload_zs_depth.expect.json"), false, true),
    ] {
        let mesa = after(json, "words").and_then(hex_array).expect("the Z/S preload's words");
        let (words, preload) = store::with_scratch(|sc| {
            let mut out = vec![0u64; 64];
            let p = super::preload::zs(&mut out, sc, z, s).expect("the Z/S preload compiles");
            (p.code.to_vec(), p.preload)
        })
        .expect("the scratch arena is free");
        assert_words(name, &trim(&words), &mesa);
        assert_eq!(preload >> 48, 0x3000, "{name}: preload r60 r61");
    }
}

/* ---- blend shaders (#33) ------------------------------------------------- */

/// A blend shader's key as `pan_shc --blend` reads it (tools/mali/
/// README-pan_shc.md "Blend shaders"): `<rgb func> <rgb src> <rgb dst>
/// <alpha func> <alpha src> <alpha dst> <mask> <samples> [f32]`, gallium's
/// names, `f32` for an fp32 fragment colour.
pub(super) fn blend_key(text: &str) -> super::blend::Key {
    use super::blend::{Base, Channel, Factor, Func, Key};
    let w: Vec<&str> = text.split_whitespace().collect();
    assert!(w.len() == 8 || (w.len() == 9 && matches!(w[8], "f32" | "u32")), "{text}");
    let func = |s: &str| match s {
        "add" => Func::Add,
        "subtract" => Func::Subtract,
        "reverse_subtract" => Func::ReverseSubtract,
        "min" => Func::Min,
        "max" => Func::Max,
        _ => panic!("{s}"),
    };
    let factor = |s: &str| {
        if s == "zero" {
            return Factor { base: Base::One, invert: true };
        }
        let (invert, b) = match s.strip_prefix("inv_") {
            Some(b) => (true, b),
            None => (false, s),
        };
        let base = match b {
            "one" => Base::One,
            "src_color" => Base::SrcColor,
            "src_alpha" => Base::SrcAlpha,
            "dst_alpha" => Base::DstAlpha,
            "dst_color" => Base::DstColor,
            "src_alpha_saturate" => Base::SrcAlphaSaturate,
            "const_color" => Base::ConstColor,
            "const_alpha" => Base::ConstAlpha,
            _ => panic!("{s}"),
        };
        Factor { base, invert }
    };
    let ch = |f: &str, s: &str, d: &str| Channel { func: func(f), src: factor(s), dst: factor(d) };
    Key {
        rgb: ch(w[0], w[1], w[2]),
        alpha: ch(w[3], w[4], w[5]),
        mask: w[6].parse().expect("a mask"),
        samples: w[7].parse().expect("a sample count"),
        /* a uint32 colour (a highp `out uvec4`) takes the fp32 key: the
         * record's colour_f16 is false for both (FsPrecision::colour_f16) */
        colour_f32: w.len() == 9,
        target: super::blend::Target::Rgba8,
        rt: 0,
    }
}

/// `key`'s blend shader into an RGBA8 target (memory format RGBA8_TB,
/// RGBA: `0xED000`): its words and work register count.
fn blend_words(key: super::blend::Key) -> Result<(Vec<u64>, u8), MaliError> {
    const RGBA8_TB_RGBA: u32 = 0xed000;
    store::with_scratch(|sc| {
        let mut out = vec![0u64; 64];
        super::blend::shader(&mut out, sc, key, RGBA8_TB_RGBA).map(|b| (trim(b.code), b.work_reg_count))
    })
    .expect("the scratch arena is free")
}

/// [`blend_words`] through the shader NIR (`blend::shader_snir`, step S8 of
/// docs/notes/mali-shader-nir.md): a refusal is its text, the pass and the
/// shape for a `snir` pass.
fn blend_words_snir(key: super::blend::Key) -> Result<(Vec<u64>, u8), String> {
    const RGBA8_TB_RGBA: u32 = 0xed000;
    store::with_scratch(|sc| {
        let mut out = vec![0u64; 64];
        super::blend::shader_snir(&mut out, sc, key, RGBA8_TB_RGBA).map(|b| (trim(b.code), b.work_reg_count)).map_err(
            |e| match e {
                Ok(super::snir::PassError::Refused { pass, shape }) => format!("{pass}: {shape}"),
                Ok(super::snir::PassError::Mali(m)) | Err(m) => format!("{m:?}"),
            },
        )
    })
    .expect("the scratch arena is free")
}

/// The keys of a reference through both engines of the blend shader's NIR:
/// the blend engine's (`blend_nir.rs`'s passes, the product's) and the
/// shader NIR's (`snir`). `mesa` is the reference's verdict on a key's
/// words and work register count.
#[derive(Default)]
struct BlendEngines {
    keys: usize,
    /// Keys whose blend-engine shader is not Mesa's.
    differ: Vec<String>,
    /// The shader NIR's keys whose words and count equal both Mesa's and
    /// the blend engine's.
    snir_equal: usize,
    /// The shader NIR's keys that differ from Mesa or from the blend engine.
    snir_differ: Vec<String>,
    /// The shader NIR's refusals, each text with its count and first key.
    snir_refused: Vec<(String, usize, String)>,
}

/// A reference's verdict on a key's words and work register count: `Ok`
/// when they are Mesa's, else what differs.
type MesaVerdict<'v> = &'v dyn Fn(&[u64], u8) -> Result<(), String>;

impl BlendEngines {
    fn key(&mut self, key: &str, mesa: MesaVerdict<'_>) {
        self.keys += 1;
        let blend = blend_words(blend_key(key));
        match &blend {
            Ok((ours, wrc)) => {
                if let Err(e) = mesa(ours, *wrc) {
                    self.differ.push(format!("{key}: {e}"));
                }
            }
            Err(e) => self.differ.push(format!("{key}: {e:?}")),
        }
        match blend_words_snir(blend_key(key)) {
            Ok((ours, wrc)) => {
                let same = blend.as_ref().is_ok_and(|b| b.0 == ours && b.1 == wrc);
                match mesa(&ours, wrc) {
                    Ok(()) if same => self.snir_equal += 1,
                    Ok(()) => self.snir_differ.push(format!("{key}: Mesa's, not the blend engine's")),
                    Err(e) => self.snir_differ.push(format!("{key}: {e}")),
                }
            }
            Err(why) => match self.snir_refused.iter_mut().find(|r| r.0 == why) {
                Some(r) => r.1 += 1,
                None => self.snir_refused.push((why, 1, key.to_string())),
            },
        }
    }

    /// The figures, printed (the shader NIR's equal / differ / refused and
    /// each refusal), then the checks: every blend-engine key is Mesa's,
    /// and the shader NIR's are all equal.
    fn check(&self, name: &str, keys: usize) {
        let refused: usize = self.snir_refused.iter().map(|r| r.1).sum();
        std::eprintln!(
            "{name}: snir {} equal / {} differ / {refused} refused of {} keys",
            self.snir_equal,
            self.snir_differ.len(),
            self.keys
        );
        for (why, n, first) in &self.snir_refused {
            std::eprintln!("  refused {n:5}: {why} (first: {first})");
        }
        for d in self.snir_differ.iter().take(20) {
            std::eprintln!("  differ: {d}");
        }
        assert_eq!(self.keys, keys, "the reference's keys");
        assert!(self.differ.is_empty(), "{} of {keys} differ:\n{}", self.differ.len(), self.differ.join("\n"));
        assert!(self.snir_differ.is_empty(), "snir: {} of {keys} differ", self.snir_differ.len());
        assert_eq!(refused, 0, "snir: {refused} of {keys} refused");
    }
}

/// The blend shaders the shim driver drew (Mesa 26.2.1's GL driver on
/// drm-shim, `gl_ref.py --blend-func S,D --blend-color 0.25,0.5,0.75,1.0`
/// with gl_test's colour_uv pair, extracted by `pan_ref_diff.py extract
/// <trace> blend=<va>`, 0dce654a8:tools/mali/board-ref/2026-10-23-blendconst/
/// README.md; and docs/notes/mali-blend-shaders.md section 5's
/// blend_case*.words): every constant colour equation against ONE, ZERO or
/// the other (`blend_c_ic` is gl_test case 8's fifth frame), case 211's at
/// 4x, case 190's columns 3 (GL_MIN colour) and 4 (ONE_MINUS_DST_ALPHA,
/// ONE_MINUS_SRC_ALPHA colour, ONE, ZERO alpha). The same words as pan_shc
/// --blend's (README-pan_shc.md).
#[test]
fn the_shim_driver_s_blend_shaders_are_ours() {
    let hex = |text: &str| -> Vec<u64> {
        text.lines().map(|l| u64::from_str_radix(l.trim(), 16).expect("a hex word")).collect()
    };
    let json = |text: &str| after(text, "words").and_then(hex_array).expect("the blend shader's words");
    for (name, mesa, key) in [
        (
            "blend_c_ic",
            json(td!("blend_c_ic.expect.json")),
            "add const_color inv_const_color add const_color inv_const_color 15 1",
        ),
        (
            "blend_ic_c",
            json(td!("blend_ic_c.expect.json")),
            "add inv_const_color const_color add inv_const_color const_color 15 1",
        ),
        ("blend_c_zero", json(td!("blend_c_zero.expect.json")), "add const_color zero add const_color zero 15 1"),
        ("blend_c_one", json(td!("blend_c_one.expect.json")), "add const_color one add const_color one 15 1"),
        ("blend_one_c", json(td!("blend_one_c.expect.json")), "add one const_color add one const_color 15 1"),
        ("blend_zero_c", json(td!("blend_zero_c.expect.json")), "add zero const_color add zero const_color 15 1"),
        (
            "blend_ic_zero",
            json(td!("blend_ic_zero.expect.json")),
            "add inv_const_color zero add inv_const_color zero 15 1",
        ),
        ("blend_ic_one", json(td!("blend_ic_one.expect.json")), "add inv_const_color one add inv_const_color one 15 1"),
        ("blend_one_ic", json(td!("blend_one_ic.expect.json")), "add one inv_const_color add one inv_const_color 15 1"),
        (
            "blend_zero_ic",
            json(td!("blend_zero_ic.expect.json")),
            "add zero inv_const_color add zero inv_const_color 15 1",
        ),
        (
            "blend_case211",
            hex(td!("blend_case211.words")),
            "add const_color inv_const_color add const_color inv_const_color 15 4",
        ),
        ("blend_case190_col3", hex(td!("blend_case190_col3.words")), "min one one add src_alpha inv_src_alpha 15 1"),
        (
            "blend_case190_col4",
            hex(td!("blend_case190_col4.words")),
            "add inv_dst_alpha inv_src_alpha add one zero 15 1",
        ),
    ] {
        let (ours, wrc) = blend_words(blend_key(key)).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_words(name, &ours, &mesa);
        assert_eq!(wrc, 32, "{name}: the split file's count");
    }
}

/// The keys of a `blend_deqp_ref.py words`-made reference (`<key> :
/// <words>` a line) whose blend shader is not Mesa 26.2.1's, word for word
/// and with its work register count (32 for every key; `pan_shc --blend`
/// prints it), and how many keys the file has.
fn blend_words_differ(text: &str) -> (Vec<String>, usize) {
    let mut differ = Vec::new();
    let mut n = 0;
    for line in text.lines() {
        let (key, words) = line.split_once(" : ").expect("a key and its words");
        let mesa = blend_reference_words(words);
        n += 1;
        match blend_words(blend_key(key)) {
            Ok((ours, 32)) if ours == mesa => {}
            Ok((ours, _)) => differ.push(format!("{key}: {} words ours, {} Mesa's", ours.len(), mesa.len())),
            Err(e) => differ.push(format!("{key}: {e:?}")),
        }
    }
    (differ, n)
}

fn blend_reference_words(words: &str) -> Vec<u64> {
    words.split_whitespace().map(|w| u64::from_str_radix(w, 16).expect("a hex word")).collect()
}

/// Every blend shader of dEQP-GLES2 functional.fragment_ops.blend (the
/// blend states of es2fBlendTests.cpp that Mesa draws with a blend shader,
/// 1403 keys, tools/mali/blend_deqp_ref.py) is Mesa 26.2.1's, word for word
/// (tools/mali/testdata/blend_deqp.words, `pan_shc --blend`), and so is its
/// work register count, through both engines of its NIR.
#[test]
fn every_deqp_gles2_blend_shader_is_mesa_s() {
    let mut e = BlendEngines::default();
    for line in td!("blend_deqp.words").lines() {
        let (key, words) = line.split_once(" : ").expect("a key and its words");
        let mesa = blend_reference_words(words);
        e.key(key, &|ours, wrc| match (ours == mesa, wrc) {
            (true, 32) => Ok(()),
            (true, _) => Err(format!("{wrc} work registers, Mesa's 32")),
            (false, _) => Err(format!("{} words ours, {} Mesa's", ours.len(), mesa.len())),
        });
    }
    e.check("blend_deqp.words", 1403);
}

/// A uint32 colour (a highp ES 3.00 `out uvec4`) is its own key in Mesa
/// (`src0_type` nir_type_uint32, pan_context.c:210-216), but Mesa converts
/// it from float, the target's base type (pan_blend.c:837-862), so its
/// blend shader is the fp32 key's: the backend takes that key for it
/// (`colour_f16` false), and our fp32 words equal Mesa's uint32 words for
/// the 100 keys of tools/mali/testdata/blend_u32.words (`pan_shc --blend`
/// with `u32`; the first 100 fp32 keys of `blend_deqp_ref.py random`).
#[test]
fn a_uint32_colour_s_blend_shaders_are_mesa_s() {
    let (differ, n) = blend_words_differ(td!("blend_u32.words"));
    assert_eq!(n, 100, "the reference's keys");
    assert!(differ.is_empty(), "{} of {n} differ:\n{}", differ.len(), differ.join("\n"));
}

/// 2700 more blend shaders (tools/mali/blend_deqp_ref.py `random`: every
/// function, factor and colour mask drawn at random, 1500 at 1x and 600 at
/// 4x with case 211's with an fp16 colour, 600 with an fp32 one) are Mesa
/// 26.2.1's, word for word: their SHA-256 is the one of `pan_shc
/// --blend`'s words (tools/mali/testdata/blend_random.sha, the first 16 hex
/// digits of the hash of the little-endian words). The work register count
/// is Mesa's for every one of them: 32 (`pan_shc --blend` prints it).
#[test]
fn random_blend_shaders_are_mesa_s() {
    let mut e = BlendEngines::default();
    for line in td!("blend_random.sha").lines() {
        let (key, digest) = line.split_once(" : ").expect("a key and its digest");
        e.key(key, &|ours, wrc| {
            let bytes: Vec<u8> = ours.iter().flat_map(|w| w.to_le_bytes()).collect();
            let h = crate::shaderc::sha256::sha256(&bytes);
            let hex: String = h[..8].iter().map(|b| format!("{b:02x}")).collect();
            match (hex == digest, wrc) {
                (true, 32) => Ok(()),
                (true, _) => Err(format!("{wrc} work registers, Mesa's 32")),
                (false, _) => Err(format!("{hex}, Mesa's {digest}")),
            }
        });
    }
    e.check("blend_random.sha", 2700);
}

/* ---- highp fragment shaders (S2, 2026-10-21) ----------------------------- */

/// gl_test's cases 28 (fvgvs), 29 (fvgft) and 30 (fvgin): femtovg's vertex
/// shader with a highp fragment shader, a constant colour, a copy of a
/// varying and femtovg's uniform block `frag[14]` read at a constant index
/// (`fvgtest_*`, drawn with `drm_shim_ref.sh run`, tools/mali/testdata/
/// cases.txt). Their fragment programs go through the fp32 path
/// (nir_fs.rs `select_highp`): the varying is loaded as fp32 lanes and
/// converted once, at the colour, the pair by one `V2F32_TO_V2F16`; the
/// uniform's four words are pushed to the FAU after the blend constants
/// (`bi_opt_push_ubo`) and converted from there. The last field says
/// whether the draw set the uniforms (`--uniform-values`): gl_ref.py cannot
/// set an array declared through a macro, so fvgtest_inner's words are 0.
const HIGHP_POPULATION: [(&str, &str, &str, &str, bool); 3] = [
    ("fvgtest_green", td!("fvgtest_green.vert"), td!("fvgtest_green.frag"), td!("fvgtest_green.expect.json"), true),
    (
        "fvgtest_ftcoord",
        td!("fvgtest_ftcoord.vert"),
        td!("fvgtest_ftcoord.frag"),
        td!("fvgtest_ftcoord.expect.json"),
        true,
    ),
    ("fvgtest_inner", td!("fvgtest_inner.vert"), td!("fvgtest_inner.frag"), td!("fvgtest_inner.expect.json"), false),
];

#[test]
fn the_highp_fragment_programs_are_byte_equal_to_mesa_26_2_1() {
    for (name, vs, fs, json, values) in HIGHP_POPULATION {
        let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("the fragment shader compiles");
        let rf = region(json, "fs.fragment").expect("fs.fragment");
        assert_words(&format!("{name} fs.fragment"), &trim(&f.code), &rf.words);
        let names = uniform_names(vs, fs);
        let uv = |d: u16| if values { uniform_value(&names, &f.uniforms, d) } else { 0 };
        assert_facts(name, &rf, f.info.work_reg_count, f.info.preload, &f.info.fau, VIEWPORT_64X64, &uv);
        let _k = store::test_keep();
        let fsp = store::with_scratch(|s| {
            let l = codegen::lower_source(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], s).expect("the front end takes it");
            super::FsPrecision::of(&l.module, s.alloc_str(fs).expect("room"), s).expect("the precision")
        })
        .expect("the scratch arena is free");
        assert_eq!(fsp, super::FsPrecision { highp: true, ..Default::default() }, "{name}");
    }
}

/// The S4 population (#31): one minimal highp program per ALU row,
/// each drawn once on the shim (`drm_shim_ref.sh run`, Mesa 26.2.1; the
/// shim-refs item of plan #152), its vertex shader `v = c` built for the
/// fragment shader's reads, and femtovg's `fill_color.nodiscard.noscissor`
/// (Slint's solid fill, the S4 acceptance program) with main.vert, drawn
/// with `--uniform-values`; then femtovg's `fill_gradient*` and
/// `fill_gradient_conic*` (the general ffma of `mix()`, the dither's
/// reassociated `fract(..) - 0.5`, atan2's copysign and its `fabs`es of
/// non-negative values; plan #153). Every region is compared whole, with
/// the register count, preload and FAU words. (name, VS, FS, expect.json,
/// the vertex shader's uniform words are gl_ref.py's values.) Then the
/// `fill_image_gradient_conic*` programs of one look-up: the conic ramp's
/// `d` as the computed coordinate `vec2(d, 0.0)` (staging `MOV.i32 r2, r1^`,
/// `MOV.i32 r3, 0x0`; plan #153 texcoord). The two `*glyph*` ones make a
/// second look-up ([`MaliError::TexCount`], [`FEMTOVG`]).
const S4_POPULATION: [(&str, &str, &str, &str, bool); 34] = [
    ("s4_fmin", td!("s4_fmin.vert"), td!("s4_fmin.frag"), td!("s4_fmin.expect.json"), false),
    ("s4_fmax", td!("s4_fmax.vert"), td!("s4_fmax.frag"), td!("s4_fmax.expect.json"), false),
    ("s4_ffma", td!("s4_ffma.vert"), td!("s4_ffma.frag"), td!("s4_ffma.expect.json"), false),
    ("s4_fdot2", td!("s4_fdot2.vert"), td!("s4_fdot2.frag"), td!("s4_fdot2.expect.json"), false),
    ("s4_flt", td!("s4_flt.vert"), td!("s4_flt.frag"), td!("s4_flt.expect.json"), false),
    ("s4_fle", td!("s4_fle.vert"), td!("s4_fle.frag"), td!("s4_fle.expect.json"), false),
    ("s4_feq", td!("s4_feq.vert"), td!("s4_feq.frag"), td!("s4_feq.expect.json"), false),
    ("s4_fsqrt", td!("s4_fsqrt.vert"), td!("s4_fsqrt.frag"), td!("s4_fsqrt.expect.json"), false),
    ("s4_frcp", td!("s4_frcp.vert"), td!("s4_frcp.frag"), td!("s4_frcp.expect.json"), false),
    ("s4_ffract", td!("s4_ffract.vert"), td!("s4_ffract.frag"), td!("s4_ffract.expect.json"), false),
    ("s4_ffloor", td!("s4_ffloor.vert"), td!("s4_ffloor.frag"), td!("s4_ffloor.expect.json"), false),
    ("s4_fceil", td!("s4_fceil.vert"), td!("s4_fceil.frag"), td!("s4_fceil.expect.json"), false),
    ("s4_fsat", td!("s4_fsat.vert"), td!("s4_fsat.frag"), td!("s4_fsat.expect.json"), false),
    ("s4_fsign", td!("s4_fsign.vert"), td!("s4_fsign.frag"), td!("s4_fsign.expect.json"), false),
    ("s4_fneg", td!("s4_fneg.vert"), td!("s4_fneg.frag"), td!("s4_fneg.expect.json"), false),
    ("s4_b2f", td!("s4_b2f.vert"), td!("s4_b2f.frag"), td!("s4_b2f.expect.json"), false),
    ("s4_bcsel", td!("s4_bcsel.vert"), td!("s4_bcsel.frag"), td!("s4_bcsel.expect.json"), false),
    ("s4_icmp", td!("s4_icmp.vert"), td!("s4_icmp.frag"), td!("s4_icmp.expect.json"), false),
    ("s4_iconv", td!("s4_iconv.vert"), td!("s4_iconv.frag"), td!("s4_iconv.expect.json"), false),
    ("s4_fragcoord", td!("s4_fragcoord.vert"), td!("s4_fragcoord.frag"), td!("s4_fragcoord.expect.json"), false),
    (
        "fvg_fill_color_nodiscard_noscissor",
        td!("fvg_fill_color_nodiscard_noscissor.vert"),
        td!("fvg_fill_color_nodiscard_noscissor.frag"),
        td!("fvg_fill_color_nodiscard_noscissor.expect.json"),
        true,
    ),
    (
        "fvg_fill_gradient",
        td!("fvg_fill_gradient.vert"),
        td!("fvg_fill_gradient.frag"),
        td!("fvg_fill_gradient.expect.json"),
        true,
    ),
    (
        "fvg_fill_gradient_glyph",
        td!("fvg_fill_gradient_glyph.vert"),
        td!("fvg_fill_gradient_glyph.frag"),
        td!("fvg_fill_gradient_glyph.expect.json"),
        true,
    ),
    (
        "fvg_fill_gradient_glyph_nodiscard",
        td!("fvg_fill_gradient_glyph_nodiscard.vert"),
        td!("fvg_fill_gradient_glyph_nodiscard.frag"),
        td!("fvg_fill_gradient_glyph_nodiscard.expect.json"),
        true,
    ),
    (
        "fvg_fill_gradient_nodiscard",
        td!("fvg_fill_gradient_nodiscard.vert"),
        td!("fvg_fill_gradient_nodiscard.frag"),
        td!("fvg_fill_gradient_nodiscard.expect.json"),
        true,
    ),
    (
        "fvg_fill_gradient_nodiscard_noscissor",
        td!("fvg_fill_gradient_nodiscard_noscissor.vert"),
        td!("fvg_fill_gradient_nodiscard_noscissor.frag"),
        td!("fvg_fill_gradient_nodiscard_noscissor.expect.json"),
        true,
    ),
    (
        "fvg_fill_gradient_conic",
        td!("fvg_fill_gradient_conic.vert"),
        td!("fvg_fill_gradient_conic.frag"),
        td!("fvg_fill_gradient_conic.expect.json"),
        true,
    ),
    (
        "fvg_fill_gradient_conic_glyph",
        td!("fvg_fill_gradient_conic_glyph.vert"),
        td!("fvg_fill_gradient_conic_glyph.frag"),
        td!("fvg_fill_gradient_conic_glyph.expect.json"),
        true,
    ),
    (
        "fvg_fill_gradient_conic_glyph_nodiscard",
        td!("fvg_fill_gradient_conic_glyph_nodiscard.vert"),
        td!("fvg_fill_gradient_conic_glyph_nodiscard.frag"),
        td!("fvg_fill_gradient_conic_glyph_nodiscard.expect.json"),
        true,
    ),
    (
        "fvg_fill_gradient_conic_nodiscard",
        td!("fvg_fill_gradient_conic_nodiscard.vert"),
        td!("fvg_fill_gradient_conic_nodiscard.frag"),
        td!("fvg_fill_gradient_conic_nodiscard.expect.json"),
        true,
    ),
    (
        "fvg_fill_gradient_conic_nodiscard_noscissor",
        td!("fvg_fill_gradient_conic_nodiscard_noscissor.vert"),
        td!("fvg_fill_gradient_conic_nodiscard_noscissor.frag"),
        td!("fvg_fill_gradient_conic_nodiscard_noscissor.expect.json"),
        true,
    ),
    (
        "fvg_fill_image_gradient_conic",
        td!("fvg_fill_image_gradient_conic.vert"),
        td!("fvg_fill_image_gradient_conic.frag"),
        td!("fvg_fill_image_gradient_conic.expect.json"),
        true,
    ),
    (
        "fvg_fill_image_gradient_conic_nodiscard",
        td!("fvg_fill_image_gradient_conic_nodiscard.vert"),
        td!("fvg_fill_image_gradient_conic_nodiscard.frag"),
        td!("fvg_fill_image_gradient_conic_nodiscard.expect.json"),
        true,
    ),
    (
        "fvg_fill_image_gradient_conic_nodiscard_noscissor",
        td!("fvg_fill_image_gradient_conic_nodiscard_noscissor.vert"),
        td!("fvg_fill_image_gradient_conic_nodiscard_noscissor.frag"),
        td!("fvg_fill_image_gradient_conic_nodiscard_noscissor.expect.json"),
        true,
    ),
];

/// One program pair, linked as the product links it ([`compile_linked`]),
/// against its expect.json: both IDVS programs, the fragment program,
/// every fact. The fragment shader's uniform words are the trace's zeros
/// (the draw's values do not reach the FAU dump of the fragment stage, as
/// for fvgtest_inner); the vertex shader's are gl_ref.py's when
/// `vs_values`.
fn check_program_for(name: &str, vs: &str, fs: &str, json: &str, vs_values: bool) {
    let (v, f) = compile_linked(vs, fs);
    check_stages_for(name, &v, &f, json, vs_values);
}

/// [`check_program_for`] with every uniform word unset.
fn check_linked_for(name: &str, vs: &str, fs: &str, json: &str) {
    let (v, f) = compile_linked(vs, fs);
    check_stages_for(name, &v, &f, json, false);
}

/// [`check_program_for`]'s comparison of the compiled stages `v` and `f`.
fn check_stages_for(name: &str, v: &Stage, f: &Stage, json: &str, vs_values: bool) {
    check_stages_capped(name, v, f, json, vs_values, &[]);
}

/// [`check_stages_for`] with the kept-loop cap's `edits` applied to the
/// fragment program's reference ([`capped`]).
fn check_stages_capped(name: &str, v: &Stage, f: &Stage, json: &str, vs_values: bool, edits: &[CapEdit]) {
    let vp = VIEWPORT_64X64;
    /* gl_ref.py numbers the program's active uniforms: the vertex shader's
     * first (femtovg's `viewSize` is 0: 16 + c), which `uniform_names`
     * cannot read past the sources' preprocessor lines */
    let uv_v = |d: u16| {
        if !vs_values {
            return 0;
        }
        let (_, first, _) =
            v.uniforms.iter().find(|r| d >= r.1 && d < r.1 + r.2).expect("a uniform row holds the dword");
        (16.0 + (d - first) as f32).to_bits()
    };
    let (ran_at, pos) = vs_ran(v, json);
    let var = vs_regions(v).1;
    let rp = region(json, "vs.position").expect("vs.position");
    assert_words(&format!("{name} vs.position"), &pos, &rp.words);
    assert_facts(&format!("{name} vs.position"), &rp, v.info.work_reg_count, v.info.preload, &v.info.fau, vp, &uv_v);
    /* a program whose fragment shader reads no varying has no varying
     * program (fvg_stencil_nodiscard: the trace found none) */
    match region(json, "vs.varying") {
        Some(rv) => {
            assert_words(&format!("{name} vs.varying"), &var, &rv.words);
            let sec = v.info.secondary.expect("a varying program");
            assert_facts(&format!("{name} vs.varying"), &rv, sec.work_reg_count, sec.preload, &v.info.fau, vp, &uv_v);
            assert_eq!(Some(sec.offset - ran_at), secondary_offset(json), "{name}: secondary_offset");
        }
        None => {
            assert!(var.is_empty() && v.info.secondary.is_none(), "{name}: a varying program the trace has not");
            assert_eq!(secondary_offset(json), None, "{name}: secondary_offset");
        }
    }
    let rf = capped(region(json, "fs.fragment").expect("fs.fragment"), edits);
    assert_words(&format!("{name} fs.fragment"), &trim(&f.code), &rf.words);
    assert_facts(&format!("{name} fs.fragment"), &rf, f.info.work_reg_count, f.info.preload, &f.info.fau, vp, &|_| 0);
    assert_eq!(f.code.len(), padded_words(rf.words.len()), "{name}: the padding");
}

#[test]
fn the_s4_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json, values) in S4_POPULATION {
        if let Err(e) = std::panic::catch_unwind(|| check_program_for(name, vs, fs, json, values)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), S4_POPULATION.len(), failed.join("\n"));
}

/* ---- S5: if (2026-10-22)---------------------------------------------- */

/// The S5 population (#31): femtovg's `fill_color.nodiscard` (Slint's
/// solid fill under a scissor: the `if` of `scissorMask`, two real blocks
/// with the varying loaded before it and the uniforms read inside, which
/// `nir_opt_peephole_select` therefore leaves, and the phi of its result),
/// `stencil.nodiscard` (the same `if`, dead: `result` is the constant
/// white, so `nir_opt_dead_cf` removes it and no varying is read: no
/// varying program), gl_test's fvgtest_cover (case 31: `strokeMask()`
/// and `scissorMask(fpos)` as two colour lanes), and the two programs
/// whose `if`s test an integer: `texture_copy_unclipped` (`texType == 1`
/// and `== 2` on `int(frag[10].z)`, both flattened to `CSEL`s over the
/// fp32 texels of `vec4 color`, the compare `ICMP_OR.u32.eq` against the
/// table's byte `0x1000000.b3`) and `fill_color.glyph.nodiscard` (the
/// scissor `if` as blocks with the `.v4` load sunk after its compare,
/// then `glyphTextureType == 1` flattened, the glyph texel stored to a
/// highp local and so fetched at fp32). Each byte-equal to the shim in
/// both stages, drawn as the S4 population was (`vs_values`: the vertex
/// shader's uniform words are gl_ref.py's).
const S5_POPULATION: [(&str, &str, &str, &str, bool); 5] = [
    (
        "fvg_texture_copy_unclipped",
        td!("fvg_texture_copy_unclipped.vert"),
        td!("fvg_texture_copy_unclipped.frag"),
        td!("fvg_texture_copy_unclipped.expect.json"),
        true,
    ),
    (
        "fvg_fill_color_glyph_nodiscard",
        td!("fvg_fill_color_glyph_nodiscard.vert"),
        td!("fvg_fill_color_glyph_nodiscard.frag"),
        td!("fvg_fill_color_glyph_nodiscard.expect.json"),
        true,
    ),
    (
        "fvg_fill_color_nodiscard",
        td!("fvg_fill_color_nodiscard.vert"),
        td!("fvg_fill_color_nodiscard.frag"),
        td!("fvg_fill_color_nodiscard.expect.json"),
        true,
    ),
    (
        "fvg_stencil_nodiscard",
        td!("fvg_stencil_nodiscard.vert"),
        td!("fvg_stencil_nodiscard.frag"),
        td!("fvg_stencil_nodiscard.expect.json"),
        true,
    ),
    ("fvgtest_cover", td!("fvgtest_cover.vert"), td!("fvgtest_cover.frag"), td!("fvgtest_cover.expect.json"), false),
];

#[test]
fn the_s5_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json, values) in S5_POPULATION {
        if let Err(e) = std::panic::catch_unwind(|| check_program_for(name, vs, fs, json, values)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), S5_POPULATION.len(), failed.join("\n"));
}

/* ---- S6: discard and the bounded loop (2026-10-23) --------------------- */

/// The S6 population (#31): the discard programs. gl_test's
/// fvgtest_discard2 (case 33: one `if (ftcoord.y < -100.0) discard;`, the
/// smallest, `DISCARD.f32.lt` carrying the program's helper discard) and
/// fvgtest_discard (case 32: the stroke and the scissor `if`s with the
/// discard between them); femtovg's `fill_color`, `fill_color.glyph` and
/// `stencil`, the `.nodiscard` S5 programs plus `if (strokeAlpha <
/// strokeThr) discard;` (the compare fused into one `DISCARD.f32.lt r0,
/// u10.w0`, the scissor branches after it, `stencil`'s `DISCARD` right
/// before ATEST); and gl_test's discloop (case 213, s6_discloop: a discard
/// before and one after a `for` loop of four passes, which unrolls and
/// folds into `u_w * 10.0`, `* 20.0`, `* 30.0`, the sum `v_uv.x + v_uv.y`
/// of the second discard's compare moved into the vertex shader by the
/// link). Each byte-equal to the shim in both stages, the femtovg ones
/// drawn with gl_ref.py's uniform values (`vs_values`).
const S6_POPULATION: [(&str, &str, &str, &str, bool); 6] = [
    (
        "fvgtest_discard2",
        td!("fvgtest_discard2.vert"),
        td!("fvgtest_discard2.frag"),
        td!("fvgtest_discard2.expect.json"),
        false,
    ),
    (
        "fvgtest_discard",
        td!("fvgtest_discard.vert"),
        td!("fvgtest_discard.frag"),
        td!("fvgtest_discard.expect.json"),
        false,
    ),
    ("fvg_fill_color", td!("fvg_fill_color.vert"), td!("fvg_fill_color.frag"), td!("fvg_fill_color.expect.json"), true),
    (
        "fvg_fill_color_glyph",
        td!("fvg_fill_color_glyph.vert"),
        td!("fvg_fill_color_glyph.frag"),
        td!("fvg_fill_color_glyph.expect.json"),
        true,
    ),
    ("fvg_stencil", td!("fvg_stencil.vert"), td!("fvg_stencil.frag"), td!("fvg_stencil.expect.json"), true),
    ("s6_discloop", td!("s6_discloop.vert"), td!("s6_discloop.frag"), td!("s6_discloop.expect.json"), false),
];

#[test]
fn the_s6_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json, values) in S6_POPULATION {
        if let Err(e) = std::panic::catch_unwind(|| check_program_for(name, vs, fs, json, values)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), S6_POPULATION.len(), failed.join("\n"));
    /* the record says so: the frame runs a discarding program with no
     * colour written and marks its coverage modified */
    for (name, _, fs, _, _) in S6_POPULATION {
        let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("compiles");
        assert!(f.info.can_discard, "{name}: can_discard");
    }
    let plain = compile_alone(SHC_STAGE_FRAGMENT, td!("fvg_fill_color_nodiscard.frag")).expect("compiles");
    assert!(!plain.info.can_discard);
}

/// gl_test's databreak (case 87): a `for` of eight passes with a `break`
/// behind a varying's compare and a `continue` in pass 2 behind another.
/// Mesa's `complex_unroll` nests each pass in the previous pass's guard,
/// and `nir_opt_peephole_select` flattens the nest into one block: a
/// ladder of `FCMP_OR`/`CSEL` over constants, innermost pass first, the
/// `s * 8.0` moved into the vertex shader by the link
/// (docs/notes/mali-loop-break.md). Byte-equal to the shim in both stages.
#[test]
fn case87_databreak_is_byte_equal_to_mesa_26_2_1() {
    check_program_for(
        "case87_databreak",
        td!("case87_databreak.vert"),
        td!("case87_databreak.frag"),
        td!("case87_databreak.expect.json"),
        false,
    );
    let f = compile_alone(SHC_STAGE_FRAGMENT, td!("case87_databreak.frag")).expect("compiles");
    assert!(!f.info.can_discard);
}

/// The 35 femtovg fragment programs (tools/shaders/femtovg, each under its
/// `#define`s as tools/mali/testdata/fvg_<name>.frag holds it, with
/// main.vert and its shim reference), and whether each compiles byte-equal
/// to the shim in both stages today: the count S6 is measured by
/// (fill_color.nodiscard.noscissor from S4; fill_color.nodiscard,
/// stencil.nodiscard, texture_copy_unclipped and
/// fill_color.glyph.nodiscard from S5; fill_color, fill_color.glyph and
/// stencil from S6; the gradient and conic programs from plan #153's ffma;
/// fill_image, fill_image_gradient and fill_image_gradient_conic, each
/// plain, nodiscard and nodiscard_noscissor, from its texcoord, the
/// computed coordinate). A program not counted is refused by a gap
/// (`tools/mali/corpus-verdicts.sh` prints it); one that becomes
/// byte-equal moves here with the step that made it.
const FEMTOVG: [(&str, bool); 35] = [
    ("fill_color", true),
    ("fill_color_glyph", true),
    ("fill_color_glyph_nodiscard", true),
    ("fill_color_nodiscard", true),
    ("fill_color_nodiscard_noscissor", true),
    ("fill_gradient", true),
    ("fill_gradient_glyph", true),
    ("fill_gradient_glyph_nodiscard", true),
    ("fill_gradient_nodiscard", true),
    ("fill_gradient_nodiscard_noscissor", true),
    ("fill_gradient_conic", true),
    ("fill_gradient_conic_glyph", true),
    ("fill_gradient_conic_glyph_nodiscard", true),
    ("fill_gradient_conic_nodiscard", true),
    ("fill_gradient_conic_nodiscard_noscissor", true),
    ("fill_image", true),
    ("fill_image_glyph", true),
    ("fill_image_glyph_nodiscard", true),
    ("fill_image_nodiscard", true),
    ("fill_image_nodiscard_noscissor", true),
    ("fill_image_gradient", true),
    ("fill_image_gradient_glyph", true),
    ("fill_image_gradient_glyph_nodiscard", true),
    ("fill_image_gradient_nodiscard", true),
    ("fill_image_gradient_nodiscard_noscissor", true),
    ("fill_image_gradient_conic", true),
    ("fill_image_gradient_conic_glyph", true),
    ("fill_image_gradient_conic_glyph_nodiscard", true),
    ("fill_image_gradient_conic_nodiscard", true),
    ("fill_image_gradient_conic_nodiscard_noscissor", true),
    ("filter_image", true),
    ("filter_image_nodiscard", true),
    ("stencil", true),
    ("stencil_nodiscard", true),
    ("texture_copy_unclipped", true),
];

/// The fragment words of a [`FEMTOVG`] program that differ from the shim's
/// and why, pinned (program, word index, ours, the reference's): the test
/// takes our word in their place, so the program is counted only while
/// that word, and no other, differs.
///
/// fill_image_gradient.glyph: the glyph look-up's `skip` bit (Mesa's
/// `TEX_SINGLE.slot2.reserved.32.2d.computed.discard` against our
/// `.skip`). Measured on the shim's BIR listing (`drm_shim_ref.sh run` of
/// the fvg_ pair, `BIFROST_MESA_DEBUG=shaders`): `bi_add_branch_compare_
/// values` (bi_helper_invocations.c) marks `src[1].value` of each
/// `BRANCHZ.i16` with no type test, and that source is the zero constant,
/// by then the FAU immediate `u256`: SSA value 256 is marked. Here `%256`
/// is the second word of the glyph look-up's `SPLIT` (`%255, %256, %257,
/// %258 = SPLIT.i32 %254`), so the look-up's result counts as needed by
/// helpers and Mesa clears `skip`. It is a collision of value numbers, not
/// a data path: our analysis (flow.rs) has no data path either, and our
/// values are not numbered as Mesa's (NIR def indices, then emission
/// temporaries), so the collision cannot be reproduced. The bit only lets
/// the look-up skip helper lanes, which nothing reads here: the image is
/// the same.
const FEMTOVG_PINNED: [(&str, usize, u64, u64); 1] =
    [("fill_image_gradient_glyph", 85, 0x6928_40b4_93c8_2048, 0x6928_4034_93c8_2048)];

/// The `TEX_SINGLE` words of a [`FEMTOVG`] program whose `skip` bit (bit
/// 39) Mesa clears and we set, pinned (program, how many): the first n
/// look-ups of the fragment program, every later one `.skip` in both.
/// filter_image's 49 look-ups (the first, then two in each of the 24
/// unrolled passes) feed nothing but the colour, so none is needed by
/// helpers (`bi_analyze_helper_requirements`); Mesa clears the bit on the
/// first 18 (19 without the discard) because each guard's `BRANCHZ` marks
/// the value number of its zero source (`bi_add_branch_compare_values`, as
/// for fill_image_gradient_glyph above), here one of the colour sum's
/// values in a middle pass, and every value before it on the sum's chain
/// follows. The collision rests on Mesa's numbering, which ours does not
/// reproduce; the bit only lets a look-up skip helper lanes, which nothing
/// reads here.
const FEMTOVG_SKIP_PINNED: [(&str, usize); 2] = [("filter_image", 18), ("filter_image_nodiscard", 19)];

/// `json` with the `skip` bit set in the first `n` `TEX_SINGLE` words of
/// its `fs.fragment` region ([`FEMTOVG_SKIP_PINNED`]); each must have had
/// it clear, and every later one set.
fn pin_skip(name: &str, json: &str, n: usize) -> String {
    const SKIP: u64 = 1 << 39;
    let mut out = String::with_capacity(json.len());
    let (mut in_fs, mut in_words, mut seen) = (false, false, 0);
    for line in json.split_inclusive('\n') {
        let t = line.trim().trim_end_matches(',');
        in_fs |= t.starts_with("\"fs.fragment\"");
        if in_fs && t.starts_with("\"words\"") {
            in_words = true;
        } else if in_words && t.starts_with(']') {
            in_words = false;
            in_fs = false;
        } else if in_words {
            let w = u64::from_str_radix(t.trim_matches('"'), 16).expect("a word");
            if text(w).starts_with("TEX_SINGLE") {
                seen += 1;
                if seen <= n {
                    assert_eq!(w & SKIP, 0, "{name}: look-up {seen} is not .skip in the reference");
                    out.push_str(&line.replacen(&format!("{w:016x}"), &format!("{:016x}", w | SKIP), 1));
                    continue;
                }
                assert_ne!(w & SKIP, 0, "{name}: look-up {seen}, past the pin, is .skip in the reference");
            }
        }
        out.push_str(line);
    }
    assert!(seen > n, "{name}: {seen} look-ups");
    out
}

/// The [`FEMTOVG`] program `name`'s sources and drm-shim reference, its
/// [`FEMTOVG_PINNED`] and [`FEMTOVG_SKIP_PINNED`] words put in.
fn femtovg_reference(name: &str) -> (String, String, String) {
    let root = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    let read = |ext: &str| std::fs::read_to_string(root.join(format!("fvg_{name}.{ext}"))).expect("the reference");
    let (vs, fs, mut json) = (read("vert"), read("frag"), read("expect.json"));
    for &(_, at, ours, theirs) in FEMTOVG_PINNED.iter().filter(|p| p.0 == name) {
        let words = region(&json, "fs.fragment").expect("fs.fragment").words;
        assert_eq!(words.get(at), Some(&theirs), "{name}: the pinned reference word");
        let (from, to) = (format!("\"{theirs:016x}\""), format!("\"{ours:016x}\""));
        assert_eq!(json.matches(&from).count(), 1, "{name}: the pinned word is the region's only one");
        json = json.replace(&from, &to);
    }
    for &(_, n) in FEMTOVG_SKIP_PINNED.iter().filter(|p| p.0 == name) {
        json = pin_skip(name, &json, n);
    }
    (vs, fs, json)
}

/// Femtovg's filter_image (Part 1's guarded unroll, its 24 guards left as
/// branches): both stages against the shim, every region and fact, but for
/// the look-ups' `skip` bits [`FEMTOVG_SKIP_PINNED`] pins.
#[test]
fn femtovg_filter_image_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs, json) = femtovg_reference("filter_image");
    check_program_for("filter_image", &vs, &fs, &json, true);
}

/// filter_image.nodiscard, as [`femtovg_filter_image_is_byte_equal_to_mesa_26_2_1`].
#[test]
fn femtovg_filter_image_nodiscard_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs, json) = femtovg_reference("filter_image_nodiscard");
    check_program_for("filter_image_nodiscard", &vs, &fs, &json, true);
}

/// The femtovg count: every program [`FEMTOVG`] counts is byte-equal to
/// the shim in both stages but for its [`FEMTOVG_PINNED`] words, every
/// other is refused, and the count is 35 of 35.
#[test]
fn the_femtovg_programs_byte_equal_to_the_shim_are_counted() {
    let mut counted = Vec::new();
    let mut failed = Vec::new();
    for (name, equal) in FEMTOVG {
        let (vs, fs, json) = femtovg_reference(name);
        if equal {
            let r = std::panic::catch_unwind(|| check_program_for(name, &vs, &fs, &json, true));
            match r {
                Ok(()) => counted.push(name),
                Err(e) => {
                    let m = e
                        .downcast_ref::<String>()
                        .cloned()
                        .unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
                    failed.push(format!("{name}: {m}"));
                }
            }
        } else if compile_alone(SHC_STAGE_FRAGMENT, &fs).is_ok() {
            failed.push(format!("{name}: compiles, but is not counted (byte-equal, or not yet?)"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert_eq!(counted.len(), 35, "{counted:?}");
}

/// Femtovg's filter_image, the largest program the references draw (24
/// passes `complex_unroll` makes, each guard a branch: 949 words), within
/// the raised tables, its use pinned so a change that moves it is seen.
#[test]
fn femtovg_filter_image_fits_the_tables() {
    use super::Table;
    for (name, use_) in [
        /* 1081 NIR instructions since cfdead.rs takes an `if` of a
         * constant condition before the walk (the program's words did not
         * move: `the_femtovg_programs_byte_equal_to_the_shim_are_counted`) */
        ("filter_image", [214, 22, 1081, 1419, 946, 36, 41, 1, 0]),
        ("filter_image_nodiscard", [210, 22, 1069, 1411, 936, 34, 41, 1, 0]),
    ] {
        let root = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
        let fs = std::fs::read_to_string(root.join(format!("fvg_{name}.frag"))).expect("the reference");
        let (_, marks) = module_facts(SHC_STAGE_FRAGMENT, &fs);
        assert_eq!(marks, use_, "{name}: {:?}", Table::ALL.map(|t| t.label()));
        for t in Table::ALL {
            assert!(marks[t as usize] <= t.capacity(), "{name}: {t:?}");
        }
    }
}

/// `nir_opt_peephole_select` and the `if` forms, against pan_shc (whose
/// SPIR-V front end makes the same NIR for these shapes): an `if` of one
/// operation over varyings loaded before it (s5_peep_small) and one of
/// twelve (s5_peep_big) lose their branches and are a `CSEL` of the
/// condition; an `if` with no else whose then side is nine operations over
/// uniforms (s5_if_noelse: past the GL front end's limit, and bifrost's
/// peephole may not speculate a `load_ubo`) keeps its `BRANCHZ`,
/// retargeted to the join when its empty else block goes
/// (`bi_opt_control_flow`), and loses the then side's jump to the block
/// laid out next; an `if` nested in such a then side (s5_if_nested) is
/// flattened by bifrost's call, its uniform lanes being the outer side's
/// loads already (`nir_opt_cse`), so the outer `if` alone keeps its two
/// branches around a then side of bcsels; constant phi sources
/// (s5_phi_const) are `IADD_IMM` moves at the ends of the sides
/// (`bi_out_of_ssa`). Each row says how many relative branches the
/// program keeps.
#[test]
fn the_if_forms_are_byte_equal_to_pan_shc() {
    let cases = [
        ("s5_peep_small", td!("s5_peep_small.frag"), td!("pan_shc-out/s5_peep_small.json"), 0),
        ("s5_peep_big", td!("s5_peep_big.frag"), td!("pan_shc-out/s5_peep_big.json"), 0),
        ("s5_if_noelse", td!("s5_if_noelse.frag"), td!("pan_shc-out/s5_if_noelse.json"), 1),
        ("s5_if_nested", td!("s5_if_nested.frag"), td!("pan_shc-out/s5_if_nested.json"), 2),
        ("s5_phi_const", td!("s5_phi_const.frag"), td!("pan_shc-out/s5_phi_const.json"), 2),
    ];
    for (name, fs, json, branches) in cases {
        check_fs_pan_shc(fs, json);
        let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("compiles");
        let n = trim(&f.code).iter().filter(|w| text(**w).starts_with("BRANCHZ.")).count();
        assert_eq!(n, branches, "{name}: relative branches");
    }
}

/// The code motion's record: fill_color's fragment record carries
/// `ftcoord.x * 2.0 - 1.0` (one expression of five nodes, the varying's
/// lane 0), the bytes round-trip through `encode`/`decode`, the vertex
/// shader built for it stores the result (its varying program has the
/// `FMA.f32 r0, r0, 2.0, -1.0`), and the one compiled alone does not, so
/// the link refuses that pair by its own line.
#[test]
fn fill_color_s_stroke_term_is_moved_into_the_vertex_shader() {
    use super::motion::{self, Moved, Node};
    let fs_src = td!("fvg_fill_color_nodiscard_noscissor.frag");
    let vs_src = td!("fvg_fill_color_nodiscard_noscissor.vert");
    /* the old path's motion record (the shader NIR path keeps none) */
    let _old = OldPathAlone::hold();
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs_src).expect("compiles");
    assert_eq!(f.info.moved.len(), 1);
    let m = f.info.moved[0];
    assert_eq!((m.location, m.comp, m.n), (0, 0, 5), "{m:?}");
    assert!(m.nodes().contains(&Node::Lane { location: 0, comp: 0 }));
    assert!(m.nodes().contains(&Node::Const(0x4000_0000)) && m.nodes().contains(&Node::Const(0xbf80_0000)));
    assert!(matches!(m.nodes()[m.n as usize - 1], Node::Op { op: super::nir::Alu::Fadd, .. }), "{m:?}");
    let mut bytes = [0u8; motion::MAX_BYTES];
    let n = motion::encode(&f.info.moved, &mut bytes).expect("encodes");
    let mut back = [Moved::NONE; motion::MAX_MOVED];
    assert_eq!(motion::decode(&bytes[..n], &mut back), Ok(1));
    assert_eq!(back[0], m);
    let fma = |s: &Stage| {
        vs_regions(s)
            .1
            .iter()
            .any(|w| text(*w).starts_with("FMA.f32") && text(*w).contains("0x40000000, 0x3F800000.neg"))
    };
    let (built, _) = compile_linked(vs_src, fs_src);
    assert!(fma(&built), "the program's vertex shader computes the term");
    assert_eq!(built.info.moved, f.info.moved);
    let alone = compile_alone(SHC_STAGE_VERTEX, vs_src).expect("compiles");
    assert!(!fma(&alone) && alone.info.moved.is_empty(), "the vertex shader alone is the plain copy");
    /* fill_color itself (S6) carries the same move */
    let with_discard =
        compile_alone(SHC_STAGE_FRAGMENT, include_str!("../../../../tools/shaders/femtovg/fill_color.frag"))
            .expect("compiles");
    assert_eq!(with_discard.info.moved, f.info.moved);
}

/// A dot product is not moved (motion.rs, module text: the linker sees one
/// `fdot2`), and the varying it reads is read whole: `dot(v.xy, vec2(2.0,
/// 3.0)) * v.z` compiles to pan_shc's bytes in both stages (the fragment
/// shader's `FMA t, v.y, 3.0, -0.0` with 3.0 in the FAU, `FMA v.x, 2.0, t`
/// and the product with v.z, all four lanes loaded; the vertex shader the
/// plain copy, every lane stored), with nothing moved and nothing
/// compacted.
#[test]
fn a_dot_product_is_not_moved_and_keeps_its_fma_by_pan_shc() {
    let (vs, fs, json) = (td!("s4_motion_dot.vert"), td!("s4_motion_dot.frag"), td!("pan_shc-out/s4_motion_dot.json"));
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("the fragment shader compiles");
    assert!(f.info.moved.is_empty(), "{:?}", f.info.moved);
    assert!(!f.info.compacted);
    let pr = super::fragment_reads(&f.info.shader()).expect("encodes");
    assert_eq!((pr.reads(), pr.moved()), (&[(0u8, 0xfu8)][..], &[][..]));
    check_fs_pan_shc(fs, json);
    let (built, _) = compile_linked(vs, fs);
    check_vs_record_pan_shc(&built, json);
    let alone = compile_alone(SHC_STAGE_VERTEX, vs).expect("compiles");
    assert_eq!(built.code, alone.code, "the program's vertex shader is the shader's own");
}

/// `(v.x + v.y) * v.z`: the sum (two lanes, no constant) is moved once,
/// into v.x's lane, and v.y is no longer read (motion.rs, module text:
/// the loads a moved post-dominator post-dominated are dead): the fragment
/// record reads x and z, its vertex shader computes `FADD x, y` and stores
/// it and z, compacted, as pan_shc's does, byte for byte in both stages.
#[test]
fn a_sum_of_two_lanes_is_moved_once_by_pan_shc() {
    use super::motion::Node;
    use super::nir::Alu;
    let (vs, fs, json) = (td!("s4_motion_sum.vert"), td!("s4_motion_sum.frag"), td!("pan_shc-out/s4_motion_sum.json"));
    /* the old path's motion (the shader NIR path moves nothing into a
     * record: its program's layout is its own) */
    let _old = OldPathAlone::hold();
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("the fragment shader compiles");
    assert_eq!(f.info.moved.len(), 1, "{:?}", f.info.moved);
    let m = f.info.moved[0];
    assert_eq!((m.location, m.comp), (0, 0));
    assert_eq!(
        m.nodes(),
        &[
            Node::Lane { location: 0, comp: 0 },
            Node::Lane { location: 0, comp: 1 },
            Node::Op { op: Alu::Fadd, src: [0, 1, 0] }
        ]
    );
    assert!(f.info.compacted);
    let pr = super::fragment_reads(&f.info.shader()).expect("encodes");
    assert_eq!(pr.reads(), &[(0u8, 0b101u8)][..]);
    check_fs_pan_shc(fs, json);
    let (built, _) = compile_linked(vs, fs);
    check_vs_record_pan_shc(&built, json);
    assert_eq!(built.info.moved, f.info.moved);
}

/// The record's encoding of a moved expression numbers its operations
/// (motion.rs `OPS`: fadd 0, fmul 1, fneg 2, ffma 3, the numbers in every
/// record key, so fixed) and round-trips each; an operation outside the
/// table is the back end's defect, never another operation's number; an
/// entry of no node does not decode.
#[test]
fn a_moved_expression_s_operations_round_trip_by_number() {
    use super::motion::{self, Moved, Node};
    use super::nir::Alu;
    use super::Defect;
    let op = |op, src| Node::Op { op, src };
    let mut m = Moved { location: 1, comp: 2, ..Moved::NONE };
    let nodes = [
        Node::Lane { location: 1, comp: 2 },
        Node::Const(0x4000_0000),
        Node::Lane { location: 1, comp: 0 },
        op(Alu::Ffma, [0, 1, 2]),
        op(Alu::Fneg, [3, 0, 0]),
        op(Alu::Fmul, [4, 1, 0]),
        op(Alu::Fadd, [5, 2, 0]),
    ];
    m.nodes[..nodes.len()].copy_from_slice(&nodes);
    m.n = nodes.len() as u8;
    let mut bytes = [0u8; motion::MAX_BYTES];
    let n = motion::encode(&[m], &mut bytes).expect("every operation has a number");
    assert_eq!(n, 3 + 6 * nodes.len());
    /* the numbers, as the key bytes have them */
    let number = |k: usize| bytes[3 + 6 * k + 1];
    assert_eq!((bytes[3 + 6 * 3], number(3), number(4), number(5), number(6)), (2, 3, 2, 1, 0));
    let mut back = [Moved::NONE; motion::MAX_MOVED];
    assert_eq!(motion::decode(&bytes[..n], &mut back), Ok(1));
    assert_eq!(back[0], m);
    /* an operation the table lacks */
    let mut bad = m;
    bad.nodes[3] = op(Alu::Fmax, [0, 1, 0]);
    assert_eq!(motion::encode(&[bad], &mut bytes), Err(MaliError::Defect(Defect::MovedOp)));
    /* bytes encode never writes */
    let defect = Err(MaliError::Defect(Defect::IrIndex));
    assert_eq!(motion::decode(&[1, 2, 0], &mut back), defect, "an entry of no node");
    let past = motion::OPS.len() as u8;
    assert_eq!(motion::decode(&[1, 2, 1, 2, past, 0, 0, 0, 0], &mut back), defect, "a number past the table");
    assert_eq!(motion::decode(&[1, 2, 1, 2, 3, 0, 1, 2, 0], &mut back), Ok(1), "ffma's number");
    assert_eq!(back[0].nodes(), &[op(Alu::Ffma, [0, 1, 2])]);
    /* `u2f32`, appended for case 89: the numbers before it stand */
    assert_eq!(motion::decode(&[1, 0, 1, 2, 4, 0, 0, 0, 0], &mut back), Ok(1), "u2f32's number");
    assert_eq!(back[0].nodes(), &[op(Alu::U2f, [0, 0, 0])]);
}

/// A moved `ffma` reaches the vertex graph as an `ffma` (`apply`, after the
/// record's encoding and decoding): `ffma(v.x, 2.0, v.y)` in v.x's lane is
/// one Ffma node over the attribute's lanes and the constant, and the lane
/// is that node.
#[test]
fn a_moved_ffma_is_applied_as_an_ffma() {
    use super::motion::{self, Moved, Node};
    use super::nir::{Alu, Kind, Nir, Val};
    let mut m = Moved { location: 0, comp: 0, ..Moved::NONE };
    let nodes = [
        Node::Lane { location: 0, comp: 0 },
        Node::Const(0x4000_0000),
        Node::Lane { location: 0, comp: 1 },
        Node::Op { op: Alu::Ffma, src: [0, 1, 2] },
    ];
    m.nodes[..nodes.len()].copy_from_slice(&nodes);
    m.n = nodes.len() as u8;
    let mut bytes = [0u8; motion::MAX_BYTES];
    let n = motion::encode(&[m], &mut bytes).expect("encodes");
    let mut back = [Moved::NONE; motion::MAX_MOVED];
    assert_eq!(motion::decode(&bytes[..n], &mut back), Ok(1));
    let r = store::with_scratch(|s| {
        let mut vs = Nir::new(s).expect("a graph");
        let attr = vs.load(Kind::Input { loc: 0, comps: 4 }).expect("the attribute");
        let lanes = [Val::Lane(attr, 0), Val::Lane(attr, 1), Val::Lane(attr, 2), Val::Lane(attr, 3)];
        let mut varyings = [Some(lanes)];
        motion::apply(&mut vs, &mut varyings, &back[..1]).expect("applies");
        let Some(Val::Lane(id, 0)) = varyings[0].map(|l| l[0]) else { panic!("{:?}", varyings[0]) };
        (vs.nodes[id as usize].kind, vs.nodes[id as usize].src, varyings[0].map(|l| l[1]))
    })
    .expect("the scratch arena is free");
    assert_eq!(r.0, Kind::Alu(Alu::Ffma));
    assert_eq!(r.1, [Val::Lane(0, 0), Val::Const(0x4000_0000), Val::Lane(0, 1)]);
    assert_eq!(r.2, Some(Val::Lane(0, 1)), "the other lanes stay the attribute's");
}

/// The late fusion (`nir::fuse`) keeps each node's width: a one-lane fp16
/// `fadd` of one lane of a two-lane product stays a sum, while a two-lane
/// sum of the whole product is fused. Fusing the one-lane sum made a
/// two-lane `ffma` of the product's sources whose one-lane addend the
/// selection reads whole: `y + z * 0.5` became `FMA.v2f16 r5, r1,
/// 0x38000000.h11, r0`, `x + z * 0.5` in its lane 0 (the mat3 and mat4
/// `indexing.matrix_subscript.*_dynamic_loop_read_fragment` cases, issue
/// #25309).
#[test]
fn a_one_lane_sum_of_a_two_lane_products_lane_is_not_fused() {
    use super::bir::Swz;
    use super::nir::{self, Alu, Kind, Nir, NirNode, Val};
    let node = |op: Alu, src: [Val; 2], width: u8| NirNode {
        kind: Kind::Alu(op),
        src: [src[0], src[1], Val::Undef],
        bits: 16,
        width,
    };
    let r = store::with_scratch(|s| {
        let mut vs = Nir::new(s).expect("a graph");
        let v = vs.load(Kind::Input { loc: 0, comps: 4 }).expect("the varying");
        let conv = |vs: &mut Nir<'_>, a: u8| {
            vs.push_node(node(Alu::F2f16, [Val::Lane(v, a), Val::Lane(v, a + 1)], 2)).expect("a conversion")
        };
        let (xy, zw) = (conv(&mut vs, 0), conv(&mut vs, 2));
        /* (z, w) * 0.5, read lane by lane by two one-lane sums */
        let half = vs.push_node(node(Alu::Fmul, [Val::Pair(zw, Swz::H01), Val::Const(0x3800_3800)], 2)).unwrap();
        let y_sum = vs.push_node(node(Alu::Fadd, [Val::Lane(xy, 1), Val::Lane(half, 0)], 1)).unwrap();
        let z_sum = vs.push_node(node(Alu::Fadd, [Val::Lane(zw, 0), Val::Lane(half, 1)], 1)).unwrap();
        /* (x, y) * 0.25, read whole by a two-lane sum */
        let quarter = vs.push_node(node(Alu::Fmul, [Val::Pair(xy, Swz::H01), Val::Const(0x3400_3400)], 2)).unwrap();
        let pair_sum =
            vs.push_node(node(Alu::Fadd, [Val::Pair(zw, Swz::H01), Val::Pair(quarter, Swz::H01)], 2)).unwrap();
        nir::fuse(&mut vs);
        let at = |id: u16| vs.nodes[id as usize];
        (at(y_sum), at(z_sum), at(pair_sum), xy, zw, half)
    })
    .expect("the scratch arena is free");
    let (y_sum, z_sum, pair_sum, xy, zw, half) = r;
    assert_eq!(y_sum, node(Alu::Fadd, [Val::Lane(xy, 1), Val::Lane(half, 0)], 1), "y + z * 0.5 stays a sum");
    assert_eq!(z_sum, node(Alu::Fadd, [Val::Lane(zw, 0), Val::Lane(half, 1)], 1), "z + w * 0.5 stays a sum");
    let fused = NirNode {
        kind: Kind::Alu(Alu::Ffma),
        src: [Val::Pair(xy, Swz::H01), Val::Const(0x3400_3400), Val::Pair(zw, Swz::H01)],
        bits: 16,
        width: 2,
    };
    assert_eq!(pair_sum, fused, "the two-lane sum of the whole product is fused");
}

/* ---- the arithmetic refusals (plan #153 alu-lower) -------------------- */

/// The study-alu references the online compiler takes, each pair drawn once
/// on the shim without `--uniform-values` (docs/notes/mali-alu-ops.md: name,
/// VS, FS, expect.json).
const ALU_POPULATION: [(&str, &str, &str, &str); 1] =
    [("alu_branchlane", td!("alu_branchlane.vert"), td!("alu_branchlane.frag"), td!("alu_branchlane.expect.json"))];

/// Case 73's branchlane: two `if (u_c.y > 0.5) discard;` of a mediump
/// shader, each a 16-bit `flt` of one lane (`FCMP.v2f16.lt.m1 0.5.h00,
/// u2.w0.h11`) and `demote_if`'s `DISCARD.b32 mask.h00`, which
/// `bi_fuse_discard_fcmp` makes `DISCARD.f32.lt 0x38000000.h1, u2.w0.h1`
/// (the swizzles composed), then the constant colour. Every program the
/// shim's to the byte; the fragment program discards.
#[test]
fn the_alu_population_is_byte_equal_to_mesa_26_2_1() {
    for (name, vs, fs, json) in ALU_POPULATION {
        check_program_for(name, vs, fs, json, false);
    }
    let f = compile_alone(SHC_STAGE_FRAGMENT, td!("alu_branchlane.frag")).expect("alu_branchlane.frag compiles");
    assert!(f.info.can_discard);
}

/* ---- fragment vector built-ins (docs/notes/mali-fs-vector-builtins.md) -- */

/// The vector built-ins of a fragment shader, each drawn on the shim with
/// `--uniform-values` (name, VS, FS, expect.json; the note's sha256 table
/// pins the words): `fract`, `length` and `normalize` at both precisions,
/// the mediump ones `FROUND.v2f16` and `FADD.v2f16` of one narrowed lane, a
/// dot product of fp16 lanes, `FRSQ.f16` and `FRCP.f16`; and a mediump
/// `reflect`, its `-2.0 * d` one `FADD.v2f16 d, d` read negated. (The
/// highp `reflect` differs in the vertex stage's rules, nir.rs: not a row
/// here.)
const FSVEC_POPULATION: [(&str, &str, &str, &str); 7] = [
    (
        "fsvec_fract_highp",
        td!("fsvec_fract_highp.vert"),
        td!("fsvec_fract_highp.frag"),
        td!("fsvec_fract_highp.expect.json"),
    ),
    (
        "fsvec_fract_mediump",
        td!("fsvec_fract_mediump.vert"),
        td!("fsvec_fract_mediump.frag"),
        td!("fsvec_fract_mediump.expect.json"),
    ),
    (
        "fsvec_length_highp",
        td!("fsvec_length_highp.vert"),
        td!("fsvec_length_highp.frag"),
        td!("fsvec_length_highp.expect.json"),
    ),
    (
        "fsvec_length_mediump",
        td!("fsvec_length_mediump.vert"),
        td!("fsvec_length_mediump.frag"),
        td!("fsvec_length_mediump.expect.json"),
    ),
    (
        "fsvec_normalize_highp",
        td!("fsvec_normalize_highp.vert"),
        td!("fsvec_normalize_highp.frag"),
        td!("fsvec_normalize_highp.expect.json"),
    ),
    (
        "fsvec_normalize_mediump",
        td!("fsvec_normalize_mediump.vert"),
        td!("fsvec_normalize_mediump.frag"),
        td!("fsvec_normalize_mediump.expect.json"),
    ),
    (
        "fsvec_reflect_mediump",
        td!("fsvec_reflect_mediump.vert"),
        td!("fsvec_reflect_mediump.frag"),
        td!("fsvec_reflect_mediump.expect.json"),
    ),
];

/// Every program of [`FSVEC_POPULATION`] is the shim's to the byte, the
/// pair compiled through the link (a highp `fract(v.x)` stores one lane):
/// both vertex programs, the fragment program, the FAU words (`u` is (16,
/// 17, 18, 19)) and the register counts.
#[test]
fn the_fsvec_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in FSVEC_POPULATION {
        if let Err(e) = std::panic::catch_unwind(|| check_linked(vs, fs, json)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), FSVEC_POPULATION.len(), failed.join("\n"));
}

/* ---- a built-in's exact width (issue #4509) ---------------------------- */

/// dEQP's `shaders.operator.exponential.inversesqrt.mediump_vec3_fragment`
/// (`tools/mali/deqp_ref.sh --instrument shim`): `inversesqrt` of three
/// lanes of a mediump varying, stored into `color.xyz`. The walk reads the
/// width the front end records for the built-in's steps
/// ([`ir::Module::lanes_of`], three); read as the four of `comps`, the
/// fourth lane had no value and the program was refused as a colour form.
/// Every program is the shim's to the byte, the pair compiled through the
/// link.
#[test]
fn a_builtin_of_three_lanes_is_byte_equal_to_mesa_26_2_1() {
    check_linked(
        td!("deqp_width_inversesqrt_vec3_fs.vert"),
        td!("deqp_width_inversesqrt_vec3_fs.frag"),
        td!("deqp_width_inversesqrt_vec3_fs.expect.json"),
    );
}

/* ---- derivatives (plan #336 fs-deriv, docs/notes/mali-derivatives.md) -- */

/// Case 138's deriv, drawn twice on the shim (name, VS, FS, expect.json):
/// fsarith_138_deriv and alu_deriv are one program and one set of words.
const DERIV_POPULATION: [(&str, &str, &str, &str); 2] = [
    (
        "fsarith_138_deriv",
        td!("fsarith_138_deriv.vert"),
        td!("fsarith_138_deriv.frag"),
        td!("fsarith_138_deriv.expect.json"),
    ),
    ("alu_deriv", td!("alu_deriv.vert"), td!("alu_deriv.frag"), td!("alu_deriv.expect.json")),
];

/// Case 138's `vec4(0.5 + 8.0 * dFdx(v.x), 0.5 + 8.0 * dFdy(v.y), 0.5 +
/// 0.125 * (dFdx(gl_FragCoord.x) + dFdy(gl_FragCoord.y)), 1.0)`: the
/// varying's pair converted together and `v.x` widened for its `CLPER`
/// (`U16_TO_U32 r0, r0^.h0`), each Y operand scaled by the narrowed y-flip
/// (`FADD.f32 r2.h0, u2.w0, 0x0.neg`, one for both), the four `CLPER.i32.
/// subgroup4.xor` / `FADD.v2f16` pairs, the last `CLPER` ending the helper
/// lanes (`.discard`), one `LSHIFT_AND.i32 lane_id, 2` mask for both Y sign
/// fixes and the four `LSHIFT_XOR.v2i16`, then the late `ffma`s the pair
/// graph fuses (`FMA.v2f16 r2, 0x48000000.h11, r2^.h00, 0x38000000.h11` for
/// `0.5 + 8.0 * d`, `u3.w1` for the 0.125) and the two `MKVEC.v2i16`
/// words: every program the shim's to the byte, both FAU layouts too.
#[test]
fn the_derivative_population_is_byte_equal_to_mesa_26_2_1() {
    for (name, vs, fs, json) in DERIV_POPULATION {
        check_program_for(name, vs, fs, json, false);
    }
    /* a program with derivatives needs the helper lanes */
    let f = compile_alone(SHC_STAGE_FRAGMENT, td!("fsarith_138_deriv.frag")).expect("fsarith_138_deriv.frag compiles");
    assert!(f.info.helper_threads, "the derivative's CLPER reads the quad's other lanes");
}

/// The corpus line of case 138 is the reference's own source.
#[test]
fn the_corpus_derivative_source_is_the_reference() {
    assert_eq!(include_str!("../../../../tools/shaders/es100/deriv.frag"), td!("fsarith_138_deriv.frag"));
    assert_eq!(td!("alu_deriv.frag"), td!("fsarith_138_deriv.frag"));
}

/// The derivative forms no reference draws stay refused, each at its own
/// gap: a constant operand and a vector derivative (Mesa's `CLPER` of the
/// pair word), a uniform's component or a computed lane as the operand, an
/// `abs` of a derivative (`fwidth`'s form; Mesa omits the sign fix when
/// every use ignores the sign bit, docs/notes/mali-derivatives.md 6.1), a
/// varying lane the link loads alone (converted alone, not from its pair),
/// a highp varying's lane in a mediump shader, and a highp shader's
/// derivatives (fsarith_derivs_es300, `Fs::alu32`'s arithmetic).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn a_derivative_of_another_form_is_refused() {
    let fs = |body: &str| format!("precision mediump float; varying vec2 v; uniform vec2 u; void main() {{ {body} }}");
    let cases = [
        "gl_FragColor = vec4(dFdx(1.0), 0.5, 0.5, 1.0);",
        "gl_FragColor = vec4(dFdx(v), 0.5, 1.0);",
        "gl_FragColor = vec4(dFdx(u.x), 0.5, 0.5, 1.0);",
        "gl_FragColor = vec4(dFdx(v.x * v.y), 0.5, 0.5, 1.0);",
        "gl_FragColor = vec4(abs(dFdx(v.x)), 0.5, 0.5, 1.0);",
        "gl_FragColor = vec4(fwidth(v.x), 0.5, 0.5, 1.0);",
        "gl_FragColor = vec4(dFdy(v.y), 0.5, 0.5, 1.0);",
    ];
    for body in cases {
        let src = format!("#extension GL_OES_standard_derivatives : enable\n{}", fs(body));
        refused_or_compiles(SHC_STAGE_FRAGMENT, &src);
    }
    let highp_varying = "#extension GL_OES_standard_derivatives : enable\nprecision mediump float; \
                         varying highp vec2 v; void main() { gl_FragColor = vec4(dFdx(v.x), dFdy(v.y), 0.5, 1.0); }";
    refused_or_compiles(SHC_STAGE_FRAGMENT, highp_varying);
    refused_or_compared(
        "fsarith_derivs_es300",
        td!("fsarith_derivs_es300.vert"),
        td!("fsarith_derivs_es300.frag"),
        td!("fsarith_derivs_es300.expect.json"),
    );
    /* the highp gl_FragCoord of a mediump ES 3.00 shader meets its
     * island's arm first (`Fs::alu32`, `Fs::fc32`) */
    let fc32 = "#version 300 es\nprecision mediump float; out vec4 c; \
                void main() { c = vec4(dFdx(gl_FragCoord.x), 0.5, 0.5, 1.0); }";
    refused_or_compiles(SHC_STAGE_FRAGMENT, fc32);
}

/// The flattened route (`select_highp`: a mediump shader's kept regions,
/// its masks, an array look-up) draws no derivative: case 138's graph
/// through it is refused, not emitted on an unwidened operand.
#[test]
fn a_derivative_on_the_flattened_route_is_refused() {
    let src = td!("fsarith_138_deriv.frag");
    let _k = store::test_keep();
    let e = store::with_scratch(|s| {
        let l = codegen::lower_source(SHC_STAGE_FRAGMENT, src.as_bytes(), &[], s).expect("the front end takes it");
        let text = s.alloc_str(src).expect("room");
        let prec = super::FsPrecision::of(&l.module, text, s).expect("the precision");
        let mut f = super::nir_fs::walk(&l.module, s, prec).expect("the walk");
        super::nir_fs::layout(&mut f, &l.module, None).expect("the layout");
        let mut p = super::prog(s).expect("room");
        let ubo = super::select::UboLayout::fs16(&l.module, &f.nir, &|_| false).expect("the block");
        super::nir_fs::select_highp(&mut p, &mut f, &ubo, s)
    })
    .expect("the scratch arena is free");
    assert_eq!(e, Err(MaliError::FsOperandForm));
}

/// Case 81's branchquad: the discards of case 73 behind tests of lanes y
/// and w of a mediump varying. Each lane is converted alone (`FADD.f32
/// r0.h0, r1^, 0x0.neg`) and compared in fp16, fused to `DISCARD.f32.lt
/// 0x38000000.h1, r0^.h0`; the link keeps the varying whole (`LD_VAR_BUF_IMM
/// ... .v4`, four vertex stores) though only y and w are read. Every program
/// the shim's to the byte (alu_branchquad is the same draw); the fragment
/// program discards and its record is not compacted.
#[test]
fn a_mediump_discard_of_a_varying_lane_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs, json) = (
        td!("discard_81_branchquad.vert"),
        td!("discard_81_branchquad.frag"),
        td!("discard_81_branchquad.expect.json"),
    );
    check_program_for("discard_81_branchquad", vs, fs, json, false);
    check_program_for(
        "alu_branchquad",
        td!("alu_branchquad.vert"),
        td!("alu_branchquad.frag"),
        td!("alu_branchquad.expect.json"),
        false,
    );
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("discard_81_branchquad.frag compiles");
    assert!(f.info.can_discard);
    assert!(!f.info.compacted, "v_color is read whole");
    assert_eq!(
        include_str!("../../../../tools/shaders/es100/branchquad.frag"),
        fs,
        "the case's source is the reference's"
    );
}

/// gl_FragCoord by precision class (docs/notes/mali-fragcoord-mediump.md):
/// highp in ES 3.00, so the position stays fp32 (the frame's preload
/// `fbload`, `fbload_int`, and `glGenerateMipmap`'s `mipgen`: `texelFetch`
/// as `TEX_FETCH`, `int(gl_FragCoord.x)` as `U16_TO_U32`, a `highp uvec4`
/// colour as `BLEND.v4.u32`; gl_test's isamp: `ivec2(gl_FragCoord.xy) /
/// 32` as the signed divide by a power of two, `CSEL.s32`, `IABS.s32`,
/// `RSHIFT_OR.i32`, `IMUL.i32`, of an `isampler2D` fetch), mediump in ES
/// 1.00: narrowed after its fp32 build in a mediump shader (prec_84, gl_test
/// case 84's fragcoord), and in a highp one fp16 where lower_precision
/// lowers the operation (predif_fs_coord and predlive_fs_coord's `x <
/// 32.0`, `FCMP_OR.v2f16` whose mask the 32-bit selects read through
/// `S16_TO_S32`; prec_82's `floor` and `fract` of x and y, `FROUND.v2f16`
/// and `FADD.v2f16`, widened by `F16_TO_F32` where the highp locals take
/// them; prec_119 is case 119's draw of the same program). Each drawn once
/// on the shim with gl_ref.py's default uniforms (all 0, so `u_flip` and
/// `u_scale` are the words 0), every word, the register count, preload and
/// FAU words compared.
/// (name, FS, expect.json)
#[cfg(not(feature = "report-es2"))]
const FRAG_COORD_POPULATION: [(&str, &str, &str); 9] = [
    ("fbload", td!("fbload_fbload.frag"), td!("fbload_fbload.expect.json")),
    ("fbload_int", td!("fbload_fbload_int.frag"), td!("fbload_fbload_int.expect.json")),
    ("mipgen", td!("fbload_mipgen.frag"), td!("fbload_mipgen.expect.json")),
    ("isamp", td!("fbload_isamp.frag"), td!("fbload_isamp.expect.json")),
    ("prec_84", td!("prec_84.frag"), td!("prec_84.expect.json")),
    ("predif_fs_coord", td!("fbload_predif_fs_coord.frag"), td!("fbload_predif_fs_coord.expect.json")),
    ("predlive_fs_coord", td!("fbload_predlive_fs_coord.frag"), td!("fbload_predlive_fs_coord.expect.json")),
    ("prec_82", td!("prec_82.frag"), td!("prec_82.expect.json")),
    ("prec_119", td!("prec_119.frag"), td!("prec_119.expect.json")),
];

#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn the_frag_coord_programs_are_byte_equal_to_mesa_26_2_1() {
    for (name, fs, json) in FRAG_COORD_POPULATION {
        let f = compile_alone(SHC_STAGE_FRAGMENT, fs).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let rf = region(json, "fs.fragment").expect("fs.fragment");
        assert_words(name, &trim(&f.code), &rf.words);
        assert_facts(name, &rf, f.info.work_reg_count, f.info.preload, &f.info.fau, VIEWPORT_64X64, &|_| 0);
        assert_eq!(f.code.len(), padded_words(rf.words.len()), "{name}: padding");
    }
}

/// The internal shaders under tools/shaders are the references' sources
/// (byte copies); a fetch needs no helper threads (fbload_fbload.trace,
/// `Requires helper threads: false`), the mip level's `texture()` does,
/// and none stores fp16.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn the_internal_frag_coord_shaders_are_the_references() {
    let srcs = [
        (include_str!("../../../../tools/shaders/internal/es/fbload.frag"), td!("fbload_fbload.frag"), false),
        (include_str!("../../../../tools/shaders/internal/es/fbload_int.frag"), td!("fbload_fbload_int.frag"), false),
        (include_str!("../../../../tools/shaders/internal/es/mipgen.frag"), td!("fbload_mipgen.frag"), true),
    ];
    for (tree, reference, helpers) in srcs {
        assert_eq!(tree, reference);
        let f = compile_alone(SHC_STAGE_FRAGMENT, tree).expect("compiles");
        assert_eq!(f.info.helper_threads, helpers);
        assert!(!f.info.colour_f16);
    }
}

/// The corpus sources the gl_FragCoord references pin are the references'
/// own (byte copies; tools/mali/corpus-verdicts.txt lists those that compile).
#[test]
fn the_corpus_frag_coord_sources_are_the_references() {
    let pairs = [
        (include_str!("../../../../tools/shaders/es100/fragcoord.frag"), td!("prec_84.frag")),
        (include_str!("../../../../tools/shaders/es100/fragcentre.frag"), td!("prec_82.frag")),
        (include_str!("../../../../tools/shaders/gltest/isamp.frag"), td!("fbload_isamp.frag")),
        (include_str!("../../../../tools/shaders/gltest/predif_fs_coord.frag"), td!("fbload_predif_fs_coord.frag")),
        (include_str!("../../../../tools/shaders/gltest/predlive_fs_coord.frag"), td!("fbload_predlive_fs_coord.frag")),
        (include_str!("../../../../tools/shaders/gltest/predlive_fs_uni.frag"), td!("algfold_192_predlive.frag")),
        (include_str!("../../../../tools/shaders/es100/hello.frag"), td!("mixprec_hello.frag")),
    ];
    for (tree, reference) in pairs {
        assert_eq!(tree, reference);
    }
}

/// gl_test case 192's two programs (docs/notes/mali-algebraic-folds.md),
/// drawn with `--uniform-values`: predlive_fs_uni's `a * 2.0` of a local
/// is NIR's reassociation (`fmul 6.0, u_q`, `FMA.f32 r1, u3.w1, r1^,
/// 0x0.neg`) and its `s` the late `fadd(b, bcsel(c, fneg(a), a))`; the
/// gl_FragCoord twin is predlive_fs_coord's program, here with the
/// uniforms' values in the FAU.
#[test]
fn the_case_192_programs_are_byte_equal_to_mesa_26_2_1() {
    let cases = [
        (td!("algfold_192_predlive.vert"), td!("algfold_192_predlive.frag"), td!("algfold_192_predlive.expect.json")),
        (td!("algfold_192_coord.vert"), td!("algfold_192_coord.frag"), td!("algfold_192_coord.expect.json")),
    ];
    for (vs, fs, json) in cases {
        let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("the fragment shader compiles");
        check_fs_stage(&f, vs, fs, json, VIEWPORT_64X64);
    }
}

/// A mediump tree's constant fp16 does not hold exactly is rounded to
/// nearest even (`_mesa_float_to_half`, lower_precision.cpp:739-746):
/// es100/hello.frag's 0.66 is `0x3948`, the colour's second FAU word
/// `3c003948` (mixprec_hello.expect.json; its vertex shader, prec_19's
/// fp16 matrix, is case 19's, [`VSFP16_POPULATION`]).
#[test]
fn a_mediump_constant_is_rounded_to_nearest_even() {
    let (vs, fs, json) = (td!("mixprec_hello.vert"), td!("mixprec_hello.frag"), td!("mixprec_hello.expect.json"));
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("the fragment shader compiles");
    check_fs_stage(&f, vs, fs, json, VIEWPORT_64X64);
}

/// Cases 44 es3hdr and 49 es3facing (#33): es300/hdrsample.frag, a lowp
/// sampler under `precision highp float`. The coordinate is fp32 (two
/// `FMA.f32`), the look-up takes the sampler's precision (`TEX_SINGLE` of
/// the fp32 registers into halves), the `* 0.25` is two `FMA.v2f16` of the
/// packed pair, and the highp output's only conversions are four
/// `F16_TO_F32 .h0/.h1` ahead of the fp32 blend, the alpha to `ATEST`
/// (docs/notes/mali-mixed-precision.md 1 and 4). Both cases' references
/// are the one program's; the vertex shader is es300/cube.vert.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn the_mixed_precision_hdrsample_is_byte_equal_to_mesa_26_2_1() {
    let cases = [
        (td!("mixed_44_hdrsample.vert"), td!("mixed_44_hdrsample.frag"), td!("mixed_44_hdrsample.expect.json")),
        (td!("mixed_49_hdrsample.vert"), td!("mixed_49_hdrsample.frag"), td!("mixed_49_hdrsample.expect.json")),
    ];
    assert_eq!(cases[0].1, include_str!("../../../../tools/shaders/es300/hdrsample.frag"));
    for (vs, fs, json) in cases {
        let (v, f) = compile_linked(vs, fs);
        check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
        check_fs_stage(&f, vs, fs, json, VIEWPORT_64X64);
        let alone = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("the fragment shader compiles alone");
        check_fs_stage(&alone, vs, fs, json, VIEWPORT_64X64);
    }
}

/// Case 19's fp16 vertex uniforms (#33): a mediump float uniform of the
/// vertex stage is halves in the block, two a word, the low component
/// first (a mat4 its columns in order, words 6-13 of hello; a mediump vec4
/// before a highp one in mixed, which keeps its four fp32 words), and each
/// lane read is its own `F16_TO_F32 rN, uK.wJ.hH` ahead of the fp32
/// arithmetic of the highp stage (docs/notes/mali-precision.md Part 1).
/// Both stages and every fact the shim's to the byte, with
/// `--uniform-values` (vsfp16_19_*.expect.json; hello and tex are the
/// corpus's hello.vert and textured.vert).
const VSFP16_POPULATION: [(&str, &str, &str, &str); 4] = [
    ("vsfp16_19_hello", td!("vsfp16_19_hello.vert"), td!("vsfp16_19_hello.frag"), td!("vsfp16_19_hello.expect.json")),
    ("vsfp16_19_mixed", td!("vsfp16_19_mixed.vert"), td!("vsfp16_19_mixed.frag"), td!("vsfp16_19_mixed.expect.json")),
    ("vsfp16_19_tex", td!("vsfp16_19_tex.vert"), td!("vsfp16_19_tex.frag"), td!("vsfp16_19_tex.expect.json")),
    ("vsfp16_19_vec4", td!("vsfp16_19_vec4.vert"), td!("vsfp16_19_vec4.frag"), td!("vsfp16_19_vec4.expect.json")),
];

#[test]
fn the_fp16_vertex_uniforms_are_byte_equal_to_mesa_26_2_1() {
    for (_, vs, fs, json) in VSFP16_POPULATION {
        /* tex's stages declare `TexCoord` and `Tint` in the other order:
         * the link gives the vertex shader the fragment shader's reads at
         * its own locations, by name (`reads_at_vertex_locations`; `Tint`
         * at offset 0, `TexCoord` at 16; `Unused` is no read) */
        let (v, f) = compile_linked(vs, fs);
        check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
        check_fs_stage(&f, vs, fs, json, VIEWPORT_64X64);
    }
}

/// Case 19's tex pair (#33) through the back end's entry points in the GL
/// core's order ([`compile_linked`]), as the board's sweep runs it: the
/// vertex shader is built for the fragment shader's reads at its own
/// locations, paired by name (`Tint` is fragment location 0 and vertex
/// location 1, `TexCoord` 1 and 0), so it stores `Tint` and `TexCoord` and
/// not the unread `Unused`, which has no slot (Mesa's link removes it), and
/// both stages, their facts and each read's slot are Mesa's
/// (docs/notes/mali-partial-varyings.md).
#[test]
fn case_19_s_program_through_the_entry_points_is_byte_equal_to_mesa_26_2_1() {
    let (_, vs, fs, json) = VSFP16_POPULATION[2];
    let (vst, fst) = compile_linked(vs, fs);
    check_vs_stage(&vst, vs, fs, json, VIEWPORT_64X64);
    check_fs_stage(&fst, vs, fs, json, VIEWPORT_64X64);
    let generic = |s: &Stage| {
        let mut g: Vec<_> = s
            .info
            .varyings
            .iter()
            .filter(|x| x.section == Section::Generic)
            .map(|x| (x.varying, x.offset, x.mask))
            .collect();
        g.sort_by_key(|x| x.1);
        g
    };
    /* Tint at 0, TexCoord's two lanes at 16; Unused (vertex location 2)
     * has no slot */
    /* both paths label a vertex slot by the vertex shader's own location
     * (Tint 1, TexCoord 0); the slots and lanes are Mesa's (check_vs_stage) */
    let vertex = [(Some(1), 0, 0xf), (Some(0), 16, 0x3)];
    assert_eq!(generic(&vst), vertex, "the vertex layout");
    assert_eq!(generic(&fst), [(Some(0), 0, 0xf), (Some(1), 16, 0x3)], "the fragment layout");
}

/// Case 199's vertex shader (es3trunc_vsc.vert, #33): `trunc` is
/// `FROUND.f32.rtz` (of `u_x.neg` for `trunc(-u_x)`), `int(u_q)`
/// `F32_TO_S32.rtz`, `i >> 1` and `i << 3` `ARSHIFT_OR.i32` and
/// `LSHIFT_OR.i32` with the count a byte of a constant word, their
/// difference `ISUB.s32` (GLSL's `iadd(a, ineg(b))`), `uint(u_a) >> 2u`
/// `F32_TO_U32.rtz` and `RSHIFT_OR.i32`, and the floats `S32_TO_F32` and
/// `U32_TO_F32` (docs/notes/mali-int-and-size.md, vs-int-convert). Both
/// IDVS programs and their facts, drawn with `--uniform-values` (`u_x`
/// 16, `u_q` 32, `u_a` 48).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn case_199_vertex_integers_are_byte_equal_to_mesa_26_2_1() {
    let (vs, fs, json) = (td!("intbool_199_vsc.vert"), td!("intbool_199_vsc.frag"), td!("intbool_199_vsc.expect.json"));
    assert_eq!(vs, include_str!("../../../../tools/shaders/gltest/es3trunc_vsc.vert"));
    let (v, _) = compile_linked(vs, fs);
    check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
}

/// Case 89 (es300/flatlast.vert and .frag, #33): `uint(col.a * 4.0 + 0.5)`
/// is `FMA.f32` and `F32_TO_U32.rtz`, and the fragment shader's
/// `float(v_idx) / 4.0` moves into the vertex shader through the link
/// (nir_opt_varyings, motion.rs: a flat value's `u2f32` and its product by
/// a constant), `U32_TO_F32` and `FMA.f32 .. 0.25, -0`, stored beside
/// `v_flat.rgb`; the fragment shader is one flat `.v4` load
/// (`.src_flat32`), two `V2F32_TO_V2F16`, ATEST and BLEND. Both IDVS
/// programs, the fragment program and every fact against
/// intbool_89_flatlast.expect.json.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn case_89_flatlast_is_byte_equal_to_mesa_26_2_1() {
    use super::motion::Node;
    let (vs, fs, json) =
        (td!("intbool_89_flatlast.vert"), td!("intbool_89_flatlast.frag"), td!("intbool_89_flatlast.expect.json"));
    assert_eq!(vs, include_str!("../../../../tools/shaders/es300/flatlast.vert"));
    assert_eq!(fs, include_str!("../../../../tools/shaders/es300/flatlast.frag"));
    /* the shader alone stores the uint */
    compile_alone(SHC_STAGE_VERTEX, vs).expect("flatlast.vert compiles");
    /* the record the link makes: the reads of `v_flat.rgb` and `v_idx`, and
     * the moved `fmul(u2f32(v_idx), 0.25)` in lane 0 of `v_idx` */
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("flatlast.frag compiles");
    let pr = super::fragment_reads(&f.info.shader()).expect("the record's moved expressions encode");
    let mut out = [super::motion::Moved::NONE; super::motion::MAX_MOVED];
    let n = super::motion::decode(pr.moved(), &mut out).expect("the record's bytes decode");
    let moved: Vec<_> = out[..n].iter().map(|m| (m.location, m.comp, m.nodes().to_vec())).collect();
    let nodes = vec![
        Node::Lane { location: 1, comp: 0 },
        Node::Op { op: super::nir::Alu::U2f, src: [0, 0, 0] },
        Node::Const(0x3e80_0000),
        Node::Op { op: super::nir::Alu::Fmul, src: [1, 2, 0] },
    ];
    assert_eq!(moved, vec![(1, 0, nodes)]);
    check_linked_for("89", vs, fs, json);
}

/// One decoded moved expression: its location, lane and nodes.
type MovedLanes = (u8, u8, Vec<super::motion::Node>);

/// The record of fragment shader `fs` compiled for vertex shader `vs` (its
/// constant and uniform-only lanes, as [`compile_linked`]): the reads and
/// the decoded moved expressions.
fn linked_record(vs: &str, fs: &str) -> (Vec<(u8, u8)>, Vec<MovedLanes>) {
    let (_, f) = compile_linked(vs, fs);
    let pr = super::fragment_reads(&f.info.shader()).expect("the record's moved expressions encode");
    let mut out = [super::motion::Moved::NONE; super::motion::MAX_MOVED];
    let n = super::motion::decode(pr.moved(), &mut out).expect("the record's bytes decode");
    (pr.reads().to_vec(), out[..n].iter().map(|m| (m.location, m.comp, m.nodes().to_vec())).collect())
}

/// Case 199's top program (es3trunc_vs.vert and es3trunc_fs.frag, #33):
/// every lane of `v` is uniform-only, so the link moves the integer work of
/// lanes y and z into the vertex shader (motion.rs, convergent lanes) and
/// the fragment shader keeps `trunc(v.x)` and `trunc(-v.x)`: a flat `.v3`
/// load, `FROUND.f32.rtz`, `FADD_IMM`, `FMA` by 0.125, ATEST of the moved z
/// lane and BLEND; the varying program `LSHIFT_OR`, `ARSHIFT_OR`, `ISUB.s32`,
/// `S32_TO_F32`, `F32_TO_U32.rtz`, `RSHIFT_OR`, `U32_TO_F32` and the
/// products by 1/64 (docs/notes/mali-trunc.md). Both IDVS programs, the
/// fragment program and every fact against fsarith_199_es3trunc.expect.json
/// (drawn without uniform values).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn case_199_fragment_trunc_is_byte_equal_to_mesa_26_2_1() {
    use super::motion::Node;
    use super::nir::Alu;
    let (vs, fs, json) =
        (td!("fsarith_199_es3trunc.vert"), td!("fsarith_199_es3trunc.frag"), td!("fsarith_199_es3trunc.expect.json"));
    assert_eq!(vs, include_str!("../../../../tools/shaders/gltest/es3trunc_vs.vert"));
    assert_eq!(fs, include_str!("../../../../tools/shaders/gltest/es3trunc_fs.frag"));
    let (reads, moved) = linked_record(vs, fs);
    assert_eq!(reads, vec![(0, 0b0111)]);
    /* lane y: `float((i >> 1) - (i << 3)) / 64.0` of `int(v.y)`; lane z:
     * `float(u >> 2u) / 64.0` of `uint(v.z)` */
    let y = vec![
        Node::Lane { location: 0, comp: 1 },
        Node::Op { op: Alu::F2i, src: [0, 0, 0] },
        Node::Const(1),
        Node::Op { op: Alu::Ishr, src: [1, 2, 0] },
        Node::Const(3),
        Node::Op { op: Alu::Ishl, src: [1, 4, 0] },
        Node::Op { op: Alu::Isub, src: [3, 5, 0] },
        Node::Op { op: Alu::I2f, src: [6, 0, 0] },
        Node::Const(0x3c80_0000),
        Node::Op { op: Alu::Fmul, src: [7, 8, 0] },
    ];
    let z = vec![
        Node::Lane { location: 0, comp: 2 },
        Node::Op { op: Alu::F2u, src: [0, 0, 0] },
        Node::Const(2),
        Node::Op { op: Alu::Ushr, src: [1, 2, 0] },
        Node::Op { op: Alu::U2f, src: [3, 0, 0] },
        Node::Const(0x3c80_0000),
        Node::Op { op: Alu::Fmul, src: [4, 5, 0] },
    ];
    assert_eq!(moved, vec![(0, 1, y), (0, 2, z)]);
    check_linked_for("199 fs", vs, fs, json);
    /* the negative control: the same fragment shader on a varying the
     * vertex shader reads from an attribute is interpolated, and `f2i` does
     * not commute with interpolation, so nothing moves and the integer work
     * stays in the fragment shader (where its first refusal is the
     * fragment's own, not the link's) */
    let attr = "#version 300 es\nin vec4 a_color;\nin vec4 a_pos;\nout vec4 v;\n\
                void main() { gl_Position = a_pos; v = a_color; }\n";
    match try_compile_linked(attr, fs) {
        Ok((v, f)) => {
            assert!(
                f.info.moved.is_empty() && v.info.moved.is_empty(),
                "an interpolated lane moved: {:?}",
                f.info.moved
            );
            assert!(f.code.iter().any(|w| text(*w).starts_with("F32_TO_S32")), "f2i left the fragment shader");
        }
        Err(r) => panic!("the attribute-fed control: {r:?}"),
    }
}

/// The motion guard's pair (docs/notes/mali-trunc.md, fs-trunc), drawn on
/// the Mesa 26.2.1 drm-shim: a highp `-v.x` of a uniform-only (convergent)
/// lane moves (the varying program's `FMA.f32 r0, u5.w1.neg, 0x0,
/// u5.w1.neg`, the fragment shader's `.src_flat32` load and no `.neg`), and
/// a highp `v.x * 2.0` of an attribute-fed lane stored straight into the
/// colour moves as well (`FADD.f32 r0, r0^, r0^` after `LD_ATTR_IMM`): the
/// colour's stores are no condition. s4_fneg (an interpolated `-v.x`, kept)
/// and the motion sentinels stay byte-equal in their own tests.
#[test]
fn the_motion_guard_pair_is_byte_equal_to_mesa_26_2_1() {
    use super::motion::Node;
    use super::nir::Alu;
    /* the shader NIR path (feature `mali-shader-nir`) takes both programs
     * whole: Mesa's words, no motion record */
    if cfg!(mali_snir) {
        let (vs, fs, json) = (
            td!("motion_guard_conv_fneg.vert"),
            td!("motion_guard_conv_fneg.frag"),
            td!("motion_guard_conv_fneg.expect.json"),
        );
        check_linked_for("motion_guard_conv_fneg", vs, fs, json);
        let (vs, fs, json) = (
            td!("motion_guard_interp_mul.vert"),
            td!("motion_guard_interp_mul.frag"),
            td!("motion_guard_interp_mul.expect.json"),
        );
        check_linked_for("motion_guard_interp_mul", vs, fs, json);
    }
    /* the old path's motion */
    let _old = OldPathAlone::hold();
    let (vs, fs, json) = (
        td!("motion_guard_conv_fneg.vert"),
        td!("motion_guard_conv_fneg.frag"),
        td!("motion_guard_conv_fneg.expect.json"),
    );
    let neg = vec![Node::Lane { location: 0, comp: 0 }, Node::Op { op: Alu::Fneg, src: [0, 0, 0] }];
    assert_eq!(linked_record(vs, fs), (vec![(0, 0b0001)], vec![(0, 0, neg)]));
    check_linked_for("motion_guard_conv_fneg", vs, fs, json);
    let (vs, fs, json) = (
        td!("motion_guard_interp_mul.vert"),
        td!("motion_guard_interp_mul.frag"),
        td!("motion_guard_interp_mul.expect.json"),
    );
    let mul =
        vec![Node::Lane { location: 0, comp: 0 }, Node::Const(0x4000_0000), Node::Op { op: Alu::Fmul, src: [0, 1, 0] }];
    assert_eq!(linked_record(vs, fs), (vec![(0, 0b0001)], vec![(0, 0, mul)]));
    check_linked_for("motion_guard_interp_mul", vs, fs, json);
    /* the interpolated negation, s4_fneg's shader: nothing moves */
    let (vs, fs) = (td!("s4_fneg.vert"), td!("s4_fneg.frag"));
    assert_eq!(linked_record(vs, fs).1, vec![]);
}

/// Two corpus programs on the same rules that no reference draws yet (the
/// drm-shim run of each is to be recorded): tri_fragcoord's `x / 1280.0`
/// and `y / 512.0` take the constants rounded to fp16 in one FAU word
/// (1/1280 is `0x1266`, 1/512 `0x1800`), and fragz's gl_FragCoord.z is the
/// special varying's fp32 lane (`LD_VAR_SPECIAL` of `frag_z`,
/// pan_nir_lower_var_special.c:17-38) with no pixel position preloaded
/// (r60 and r61 only).
#[test]
fn the_unreferenced_frag_coord_programs_follow_the_rules() {
    let tri = compile_alone(SHC_STAGE_FRAGMENT, include_str!("../../../../tools/shaders/es100/tri_fragcoord.frag"))
        .expect("tri_fragcoord compiles");
    assert!(tri.info.fau.contains(&FauWord::Constant(0x1800_1266)), "{:?}", tri.info.fau);
    let z = compile_alone(SHC_STAGE_FRAGMENT, include_str!("../../../../tools/shaders/es100/fragz.frag"))
        .expect("fragz compiles");
    let first = text(z.code[0]);
    assert!(first.starts_with("LD_VAR_SPECIAL.f32.center") && first.ends_with("index:0x3"), "{first}");
    assert_eq!(z.info.preload, 0x3000_0000_0000_0000);
}

/* ---- the size limit (plan #154, sizelimit) ----------------------------- */

/// Case 184's three programs (dep1/2/4_fs, 48 `x*u_b+u_c` steps) need 336 IR
/// values (sizelimit-measure); their byte-equal check waits for the chain
/// lowerings.
const _: () = assert!(super::nir::MAX_VALUES >= 336);

const OFFARM_VS: &str = include_str!("../../../../tools/shaders/femtovg/main.vert");

/// femtovg's `fill_color.nodiscard` with offset arms (tools/shaders/offarm,
/// gl_test's cases 193, 194 and 195) against its drm-shim reference
/// (`intbig_case*`, docs/notes/mali-int-and-size.md): both IDVS programs and
/// the fragment program byte-equal, with every fact; the draw sets none of
/// the vertex shader's uniforms (`viewSize` reads 0). Returns what the
/// fragment shader used of each table.
fn check_offarm(name: &str, vs: &str, fs: &str, json: &str) -> [usize; super::Table::ALL.len()] {
    check_program_for(name, vs, fs, json, false);
    module_facts(SHC_STAGE_FRAGMENT, fs).1
}

/// Case 193's offarm32: 88 Mesa instructions, past the old 256 IR values.
#[test]
fn case_193_offarm32_is_byte_equal_to_mesa_26_2_1() {
    let fs = include_str!("../../../../tools/shaders/offarm/fill_color.nodiscard.offarm32.frag");
    let marks = check_offarm("offarm32", OFFARM_VS, fs, td!("intbig_case193_offarm32.expect.json"));
    assert_eq!(marks[super::Table::IrValues as usize], 314);
}

/// Case 193's offarm128 (184 Mesa instructions, also the largest program
/// case 195 draws): past the old 192-instruction and 192-value tables.
#[test]
fn case_193_offarm128_is_byte_equal_to_mesa_26_2_1() {
    let fs = include_str!("../../../../tools/shaders/offarm/fill_color.nodiscard.offarm128.frag");
    let marks = check_offarm("offarm128", OFFARM_VS, fs, td!("intbig_case193_offarm128.expect.json"));
    assert_eq!(marks[super::Table::Instrs as usize], 201);
}

/// Case 194's offarm24: the first of its programs over the old caps.
#[test]
fn case_194_offarm24_is_byte_equal_to_mesa_26_2_1() {
    let fs = include_str!("../../../../tools/shaders/offarm/fill_color.nodiscard.offarm24.frag");
    let marks = check_offarm("offarm24", OFFARM_VS, fs, td!("intbig_case194_offarm24.expect.json"));
    assert_eq!(marks[super::Table::IrValues as usize], 266);
}

/// Case 194's offarm256, the largest program of the corpus (312 Mesa
/// instructions): the marks the caps are sized from, each under its table.
#[test]
fn case_194_offarm256_is_byte_equal_to_mesa_26_2_1() {
    use super::Table;
    let fs = include_str!("../../../../tools/shaders/offarm/fill_color.nodiscard.offarm256.frag");
    let marks = check_offarm("offarm256", OFFARM_VS, fs, td!("intbig_case194_offarm256.expect.json"));
    let got: Vec<(&str, usize, usize)> = [Table::IrValues, Table::NirNodes, Table::Instrs, Table::Values]
        .iter()
        .map(|t| (t.label(), marks[*t as usize], t.capacity()))
        .collect();
    assert_eq!(
        got,
        [
            ("IR values", 1658, 4608),
            ("NIR instructions", 611, 2048),
            ("BIR instructions", 329, 1536),
            ("BIR values", 330, 65535)
        ],
        "(table, offarm256's use, capacity)"
    );
}

/// Case 195 (ifbranch): its first program over the old caps, offarm32, from
/// its own sources and reference (the same words as case 193's).
#[test]
fn case_195_offarm32_is_byte_equal_to_mesa_26_2_1() {
    check_offarm("case195", td!("intbig_case195.vert"), td!("intbig_case195.frag"), td!("intbig_case195.expect.json"));
}

/* ---- varying lanes from no attribute, colour lane shapes (#33) ------- */

/// The varyconst population (docs/notes/mali-varying-constants.md, plan
/// #154 varyconst): each gl_test case's pair, compiled through the link
/// ([`check_linked`]) and compared with its drm-shim reference. 101's
/// cube look-up with a bias (`COMPUTED_BIAS`, the 8.8 bias word of the
/// mediump uniform, the direction's raw varying lanes and the link's
/// constant 1.0; nir_fs.rs `select`) joined with plan #309 tex-lookups.
#[cfg(not(feature = "report-es2"))]
const VARYCONST_POPULATION: [(&str, &str, &str, &str); 12] = [
    /* a constant lane dropped (the link's propagation) */
    ("63", td!("varyconst_63_matattr.vert"), td!("varyconst_63_matattr.frag"), td!("varyconst_63_matattr.expect.json")),
    /* a constant lane dropped, a cube look-up with a bias */
    (
        "101",
        td!("varyconst_101_cubebias.vert"),
        td!("varyconst_101_cubebias.frag"),
        td!("varyconst_101_cubebias.expect.json"),
    ),
    /* a mat2 varying read whole, the colour's word (x, w) of its load */
    ("78", td!("varyconst_78_matvary.vert"), td!("varyconst_78_matvary.frag"), td!("varyconst_78_matvary.expect.json")),
    /* lanes of uniforms alone: flat, `ffma(x, 0.0, x)` stored */
    (
        "117",
        td!("varyconst_117_uniidxf.vert"),
        td!("varyconst_117_uniidxf.frag"),
        td!("varyconst_117_uniidxf.expect.json"),
    ),
    ("150a", td!("varyconst_150_a.vert"), td!("varyconst_150_a.frag"), td!("varyconst_150_a.expect.json")),
    ("150b", td!("varyconst_150_b.vert"), td!("varyconst_150_b.frag"), td!("varyconst_150_b.expect.json")),
    (
        "181",
        td!("varyconst_181_fusemad.vert"),
        td!("varyconst_181_fusemad.frag"),
        td!("varyconst_181_fusemad.expect.json"),
    ),
    (
        "191",
        td!("varyconst_191_varyfma.vert"),
        td!("varyconst_191_varyfma.frag"),
        td!("varyconst_191_varyfma.expect.json"),
    ),
    (
        "199",
        td!("varyconst_199_es3trunc.vert"),
        td!("varyconst_199_es3trunc.frag"),
        td!("varyconst_199_es3trunc.expect.json"),
    ),
    /* gl_FragColor lane shapes: (x, x) and (x, 1.0), a uniform's lanes */
    (
        "185 fmul",
        td!("varyconst_185_kindcost_fmul.vert"),
        td!("varyconst_185_kindcost_fmul.frag"),
        td!("varyconst_185_kindcost_fmul.expect.json"),
    ),
    (
        "185 maxneg",
        td!("varyconst_185_kindcost_maxneg.vert"),
        td!("varyconst_185_kindcost_maxneg.frag"),
        td!("varyconst_185_kindcost_maxneg.expect.json"),
    ),
    ("75", td!("varyconst_75_immneg.vert"), td!("varyconst_75_immneg.frag"), td!("varyconst_75_immneg.expect.json")),
];

#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn the_varyconst_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in VARYCONST_POPULATION {
        if let Err(e) = std::panic::catch_unwind(|| check_linked(vs, fs, json)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), VARYCONST_POPULATION.len(), failed.join("\n"));
}

/// Pairs whose two stages number their varyings differently (issue #4510):
/// a stage's location is the order of its own declarations, so the vertex
/// shader's table of constant lanes (`vs_constants`) names other varyings
/// at the fragment shader's locations. The link maps it by name
/// (`fs_constants`, link.rs `VaryingConsts::at_fragment`). Each pair is
/// Mesa 26.2.1's on drm-shim to the byte.
const VARYCONST_NAMES: [(&str, &str, &str, &str); 5] = [
    /* the issue's pair: `b` constant at the vertex location 1, where the
     * fragment shader holds `a`, the varying it reads */
    (
        "swap",
        td!("varyconst_names_swap.vert"),
        td!("varyconst_names_swap.frag"),
        td!("varyconst_names_swap.expect.json"),
    ),
    /* the same vertex shader, the constant varying read: no read is left
     * and the vertex shader has no varying program */
    (
        "swap_const",
        td!("varyconst_names_swap_const.vert"),
        td!("varyconst_names_swap_const.frag"),
        td!("varyconst_names_swap_const.expect.json"),
    ),
    /* a fragment shader that declares a subset: its location 0 is the
     * vertex shader's 1 */
    (
        "subset",
        td!("varyconst_names_subset.vert"),
        td!("varyconst_names_subset.frag"),
        td!("varyconst_names_subset.expect.json"),
    ),
    /* the constant varying is not declared at all: its lane reaches no
     * fragment location */
    (
        "undeclared",
        td!("varyconst_names_undeclared.vert"),
        td!("varyconst_names_undeclared.frag"),
        td!("varyconst_names_undeclared.expect.json"),
    ),
    /* as above, constant lanes beside a lane of an attribute, declared
     * after the varying that is read */
    (
        "undeclared_mixed",
        td!("varyconst_names_undeclared_mixed.vert"),
        td!("varyconst_names_undeclared_mixed.frag"),
        td!("varyconst_names_undeclared_mixed.expect.json"),
    ),
];

#[test]
fn a_constant_lane_reaches_the_fragment_varying_of_its_name() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in VARYCONST_NAMES {
        if let Err(e) = std::panic::catch_unwind(|| check_linked(vs, fs, json)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), VARYCONST_NAMES.len(), failed.join("\n"));
}

/// The tables of [`VARYCONST_NAMES`]'s pairs in the two location spaces.
/// Revert check: hand the vertex shader's table to the fragment shader as
/// it is (`at_fragment(Some)`) and `swap` reads `a` as the constants of
/// `b`, `undeclared` reads `w` as 0.5.
#[test]
fn the_fragment_shaders_table_is_keyed_by_its_own_locations() {
    let tables = |vs: &str, fs: &str| {
        let v = store::with_scratch(|s| super::vs_constants(vs.as_bytes(), s)).expect("free").expect("the lanes");
        let f = store::with_scratch(|s| super::fs_constants(vs.as_bytes(), fs.as_bytes(), s))
            .expect("free")
            .expect("both stages lower")
            .expect("a vertex shader with constant lanes");
        (v, f)
    };
    let b = [0.25f32, 0.5, 0.75, 1.0].map(f32::to_bits);
    let lanes = |c: &dyn Fn(u8) -> Option<u32>| [0, 1, 2, 3].map(c);
    /* `b`: the vertex location 1, the fragment location 0 */
    let (vs, fs) = (td!("varyconst_names_swap.vert"), td!("varyconst_names_swap.frag"));
    let (v, f) = tables(vs, fs);
    assert_eq!(lanes(&|c| v.get(1, c)), b.map(Some));
    assert_eq!(lanes(&|c| f.get(0, c)), b.map(Some));
    assert_eq!(lanes(&|c| f.get(1, c)), [None; 4], "`a` holds no constant");
    /* `b` is the vertex location 0 and no fragment location */
    let (v, f) = tables(td!("varyconst_names_subset.vert"), td!("varyconst_names_subset.frag"));
    assert_eq!(lanes(&|c| v.get(0, c)), b.map(Some));
    assert!(f.is_empty(), "{f:?}");
    /* `v = 0.5` is the vertex location 0, where the fragment shader holds `w` */
    let (v, f) = tables(td!("varyconst_names_undeclared.vert"), td!("varyconst_names_undeclared.frag"));
    assert_eq!(v.get(0, 0), Some(0.5f32.to_bits()));
    assert!(f.is_empty(), "{f:?}");
    /* a vertex shader with no lane: no table, so the link changes nothing */
    let none = store::with_scratch(|s| {
        super::fs_constants(td!("tri_varying.vert").as_bytes(), td!("tri_varying.frag").as_bytes(), s)
    });
    assert_eq!(none.expect("free").expect("both stages lower"), None);
}

/// Case 117 (uniidx_f.vert, `v_color = u_k`): a lane computed from
/// uniforms alone stays a varying, promoted to flat by Mesa's link. The
/// varying program stores `FMA.f32 x, 0x0, x` of each lane; the fragment
/// shader, compiled with the vertex shader's lanes (`vs_constants` marks
/// them, link.rs `VaryingConsts::flat`), loads them `.src_flat32` at the
/// address operand 0x0, no barycentric preloaded. Alone it interpolates.
#[test]
fn a_varying_lane_of_uniforms_alone_is_loaded_flat() {
    let (vs, fs) = (td!("varyconst_117_uniidxf.vert"), td!("varyconst_117_uniidxf.frag"));
    let (v, f) = compile_linked(vs, fs);
    let (_, var) = vs_regions(&v);
    let fmas = var.iter().map(|w| text(*w)).filter(|t| t.starts_with("FMA.f32") && t.contains(", 0x0, u")).count();
    assert_eq!(fmas, 4);
    let ld = text(trim(&f.code)[0]);
    assert!(ld.contains(".src_flat32.") && ld.contains(", 0x0, index:0x0"), "{ld}");
    let consts = store::with_scratch(|s| super::vs_constants(vs.as_bytes(), s)).expect("free").expect("the lanes");
    assert!((0..4).all(|c| consts.flat(0, c) && consts.get(0, c).is_none()), "{consts:?}");
    let alone = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("compiles alone");
    assert!(text(trim(&alone.code)[0]).contains(".src_f32."));
    /* a convergent lane before an interpolated one: the link moves it
     * after (nir.rs `fill`; deqp_posvary_flat_lane_vec4_v86), and the
     * vertex shader alone compiles */
    let mixed = "attribute vec4 p; uniform float u; varying vec2 v; void main(){ gl_Position = p; v = vec2(u, p.x); }";
    assert!(compile_alone(SHC_STAGE_VERTEX, mixed).is_ok());
}

/// Case 78 (matvary): `v_m = mat2(a_color)`, the colour reads `v_m[0].x`
/// and `v_m[1].y`. The GLSL linker packs the mat2's columns into one slot,
/// which the link keeps whole: the vertex shader stores four words, the
/// fragment shader loads `.v4` and converts lanes 0 and 3 alone into one
/// word, `MKVEC.v2i16 r0, r0^.h0, r1^.h0` (nir_fs.rs `Leaf::Lanes`).
#[test]
fn case78_a_packed_matrix_varying_is_read_whole() {
    let (v, f) = compile_linked(td!("varyconst_78_matvary.vert"), td!("varyconst_78_matvary.frag"));
    let (_, var) = vs_regions(&v);
    assert_eq!(var.iter().filter(|w| text(**w).starts_with("STORE")).count(), 4);
    let texts: Vec<String> = trim(&f.code).iter().map(|w| text(*w)).collect();
    assert!(texts[0].starts_with("LD_VAR_BUF_IMM.f32.slot0.v4."), "{texts:?}");
    assert!(texts.iter().any(|t| t == "MKVEC.v2i16 r0, r0^.h0, r1^.h0"), "{texts:?}");
    /* alone (the shader object's record, which the link replaces) it reads
     * `v_after.z` too, so the matrix's lanes fall in two loads: compiled,
     * for glCompileShader (the link reads both records) */
    let alone = compile_alone(SHC_STAGE_FRAGMENT, td!("varyconst_78_matvary.frag")).expect("compiles alone");
    assert_eq!(alone.info.varyings.iter().filter(|x| x.section == Section::Generic).count(), 3);
}

/// Case 185 (kindcost): `vec4(x, x, x, 1.0)` of a highp chain, one
/// conversion of x, then the word (x, x) as a swizzle of its half,
/// `IADD.v2u16 r1, r0.h00, 0x0` (`MKVEC.v2i16 x.h0, x.h0` lowered by
/// opt.rs `lower_mkvec_swz`, Mesa's `build_swz_v2i16_to`), and (x, 1.0)
/// as `MKVEC.v2i16`.
#[test]
fn case185_a_lane_twice_in_a_word_is_a_swizzle() {
    let f = compile_alone(SHC_STAGE_FRAGMENT, td!("varyconst_185_kindcost_fmul.frag")).expect("compiles");
    let texts: Vec<String> = trim(&f.code).iter().map(|w| text(*w)).collect();
    assert_eq!(texts.iter().filter(|t| t.starts_with("FADD.f32") && t.contains(".h0, r")).count(), 1, "{texts:?}");
    assert!(texts.iter().any(|t| t == "IADD.v2u16 r1, r0.h00, 0x0"), "{texts:?}");
}

/// Case 75 (immneg): `vec4(u_k.x - 0.5, u_k.y - 1.0, 1.0 - u_k.z, 1.0)`.
/// The first word is the uniform's pair plus a constant pair
/// (`FADD_IMM.v2f16 r0, u2.w0, #0xBC00B800`), the second a lane alone
/// beside the constant 1.0: `1.0 - u_k.z` one 16-bit lane with the fneg a
/// modifier of its reader (`FADD.v2f16 r1, 0x3C000000.h11,
/// u2.w1.neg.h00`), then `MKVEC.v2i16 r1, r1^.h0, u3.w0.h0`.
#[test]
fn case75_a_uniform_lane_beside_a_constant_is_a_lane_alone() {
    let f = compile_alone(SHC_STAGE_FRAGMENT, td!("varyconst_75_immneg.frag")).expect("compiles");
    let texts: Vec<String> = trim(&f.code).iter().map(|w| text(*w)).collect();
    assert!(texts.iter().any(|t| t.starts_with("FADD_IMM.v2f16") && t.ends_with("u2.w0, #0xBC00B800")), "{texts:?}");
    assert!(texts.iter().any(|t| t.ends_with("r1, 0x3C000000.h11, u2.w1.neg.h00")), "{texts:?}");
}

/// Case 150 arm A (shprobe): the vertex shader reads `u_p[58].y` alone of
/// that element. Mesa pushes an array element's lanes alone (32 FAU words,
/// varyconst_150_a.expect.json), where it pushes a vec4 that is no array
/// from its x (sel_u_yz): `u_p[58].x`, dword 232, is no FAU word.
#[test]
fn a_vertex_array_element_pushes_its_lanes_alone() {
    let (v, _) = compile_linked(td!("varyconst_150_a.vert"), td!("varyconst_150_a.frag"));
    assert!(v.info.fau.contains(&FauWord::Uniform { dword: 233 }));
    assert!(!v.info.fau.contains(&FauWord::Uniform { dword: 232 }), "{:?}", v.info.fau);
}

/* ---- built-in inputs (#33) ------------------------------------------ */

/// The builtin population whose two stages compile
/// (docs/notes/mali-builtin-inputs.md, plan #154 builtin): each gl_test
/// case's pair through the link ([`check_linked`]) against its drm-shim
/// reference. 44 and 57 are 43's programs, 51 and 141 47's (the notes'
/// study-builtin2 section); 45 and 98 are below.
#[cfg(not(feature = "report-es2"))]
const BUILTIN_POPULATION: [(&str, &str, &str, &str); 7] = [
    /* gl_VertexID (r60): vid.vert + vcolor.frag */
    ("43", td!("builtin_43.vert"), td!("builtin_43.frag"), td!("builtin_43.expect.json")),
    ("44", td!("builtin_44.vert"), td!("builtin_44.frag"), td!("builtin_44.expect.json")),
    ("57", td!("builtin_57.vert"), td!("builtin_57.frag"), td!("builtin_57.expect.json")),
    /* gl_InstanceID (r61): inst.vert + vcolor.frag */
    ("47", td!("builtin_47.vert"), td!("builtin_47.frag"), td!("builtin_47.expect.json")),
    ("51", td!("builtin_51.vert"), td!("builtin_51.frag"), td!("builtin_51.expect.json")),
    ("141", td!("builtin_141.vert"), td!("builtin_141.frag"), td!("builtin_141.expect.json")),
    /* gl_FrontFacing (r58): vid.vert + facing.frag, no varying program */
    ("49", td!("builtin_49.vert"), td!("builtin_49.frag"), td!("builtin_49.expect.json")),
];

#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn the_builtin_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in BUILTIN_POPULATION {
        if let Err(e) = std::panic::catch_unwind(|| check_linked(vs, fs, json)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), BUILTIN_POPULATION.len(), failed.join("\n"));
}

/// Cases 45 (dynidx.frag) and 98 (uniloop.frag): vid.vert's programs for a
/// fragment shader that reads no varying (the position program alone,
/// tools/mali/testdata/builtin_45.expect.json and builtin_98.expect.json, the varying's gl_VertexID code dead). Both
/// fragment programs are Mesa's with the kept-loop cap ([`CapEdit`];
/// [`builtin_98_is_mesa_26_2_1_with_the_loop_cap`],
/// [`builtin_45_is_mesa_26_2_1_with_the_loop_cap`]).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn cases_45_and_98_vertex_programs_are_byte_equal_to_mesa_26_2_1() {
    for (vs, fs, json) in [
        (td!("builtin_45.vert"), td!("builtin_45.frag"), td!("builtin_45.expect.json")),
        (td!("builtin_98.vert"), td!("builtin_98.frag"), td!("builtin_98.expect.json")),
    ] {
        let (v, _) = compile_linked(vs, fs);
        check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
    }
}

/// gl_VertexID and gl_InstanceID are the preloaded r60 and r61: the varying
/// program reads them (preload r59, r60 for 43's; r59-r61 for 47's), and a
/// lane computed from them is interpolated, not flat (they are divergent,
/// `nir_vertex_divergence_analysis`).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn vertex_and_instance_ids_are_preloaded_registers() {
    let (v, _) = compile_linked(td!("builtin_43.vert"), td!("builtin_43.frag"));
    let sec = v.info.secondary.expect("a varying program");
    assert_eq!(sec.preload, 0x18 << 56);
    let (_, var) = vs_regions(&v);
    assert_eq!(text(var[0]), "LSHIFT_AND.i32 r0, r60^, 0x0.b00, u5.w1");
    let (v, _) = compile_linked(td!("builtin_47.vert"), td!("builtin_47.frag"));
    let (_, var) = vs_regions(&v);
    assert!(var.iter().any(|w| text(*w).starts_with("ICMP_OR.u32.eq.m1.wait0 r4, r61^")), "{var:x?}");
    let consts = store::with_scratch(|s| super::vs_constants(td!("builtin_43.vert").as_bytes(), s))
        .expect("free")
        .expect("the lanes");
    assert!((0..3).all(|c| !consts.flat(0, c) && consts.get(0, c).is_none()), "{consts:?}");
    assert_eq!(consts.get(0, 3), Some(0x3f80_0000));
}

/// `i == 0 || i == 3` is one compare with the other as its third source
/// (opt.rs `fuse_cmp`, Mesa's `va_fuse_cmp`): the shared `i == 3` once,
/// each `||` an `ICMP_OR` reading it, no `LSHIFT_OR`.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn an_or_of_two_compares_is_one_compare() {
    let (v, _) = compile_linked(td!("builtin_43.vert"), td!("builtin_43.frag"));
    let (_, var) = vs_regions(&v);
    let texts: Vec<String> = var.iter().map(|w| text(*w)).collect();
    assert_eq!(texts.iter().filter(|t| t.starts_with("ICMP_OR.u32.eq.m1")).count(), 4, "{texts:?}");
    assert!(!texts.iter().any(|t| t.starts_with("LSHIFT_OR")), "{texts:?}");
    assert!(texts.iter().any(|t| t == "ICMP_OR.u32.eq.m1 r2, r0, 0x0, r1"), "{texts:?}");
}

/// gl_FrontFacing is `ICMP_OR.u32.eq.m1 r0, r58^, 0x0, 0x0` (arch 10: the
/// primitive flags whole, no `LSHIFT_AND`), preloaded with the coverage
/// (r58, r60, r61); the mediump selects of constants on it are 16-bit
/// `MUX`es of its low half (builtin_49.expect.json).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn front_facing_is_the_primitive_flags_compared_with_zero() {
    let f = compile_alone(SHC_STAGE_FRAGMENT, td!("builtin_49.frag")).expect("compiles");
    assert_eq!(f.info.preload, 0x34 << 56);
    let texts: Vec<String> = trim(&f.code).iter().map(|w| text(*w)).collect();
    assert_eq!(texts[0], "ICMP_OR.u32.eq.m1.discard r0, r58^, 0x0, 0x0");
    assert_eq!(texts.iter().filter(|t| t.starts_with("MUX.v2i16")).count(), 2, "{texts:?}");
}

/// What the built-in lowering leaves refused: a `%` by other than a
/// positive power of two (no reference), and a mediump select on
/// gl_FrontFacing of a side that is no constant.
#[test]
fn the_builtin_lowering_keeps_its_gaps() {
    #[cfg(not(feature = "report-es2"))] // GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    {
        let vs3 = "#version 300 es\nin vec4 p; out vec4 c; void main(){ gl_Position = p; \
                   c = vec4(gl_VertexID % 3 == 0 ? 1.0 : 0.0); }";
        refused_or_compiles(SHC_STAGE_VERTEX, vs3);
    }
    let fs = "precision mediump float; varying vec4 v; void main(){ gl_FragColor = gl_FrontFacing ? v : vec4(1.0); }";
    refused_or_compiles(SHC_STAGE_FRAGMENT, fs);
}

/* ---- integer and boolean values (#33) ------------------------------- */

/// The vertex shader of gl_test's ES 1.00 cases 72, 79 and 112
/// (docs/notes/mali-int-and-size.md).
const ES100_PASSTHROUGH_VS: &str = include_str!("../../../../tools/shaders/gl_test_es100/passthrough.vert");

/// The integer and boolean population (docs/notes/mali-int-and-size.md,
/// mali-int-loops.md, mali-int-uniforms.md; plan #154 intbool): each pair
/// against its drm-shim reference, drawn with no uniform values (every
/// uniform word 0), every region and fact ([`check_program_for`]).
const INTBOOL_POPULATION: [(&str, &str, &str, &str); 8] = [
    /* `int(3.0 * v_color.r)` and `.g`: the varying loaded whole, its two
     * lanes one `V2F32_TO_V2F16` and one `FMA.v2f16` by the fp16 pair of
     * 3.0, `F16_TO_S32.rtz` of each half; the four selects of the colour
     * each its compare (`ICMP_OR.s32.lt`, `.ge` of `<=` swapped, the
     * constant of `i <= 1` on the left) then its `MUX.v2i16`, in lane
     * order */
    (
        "int_compare",
        td!("intloop_int_compare.vert"),
        td!("intloop_int_compare.frag"),
        td!("intloop_int_compare.expect.json"),
    ),
    /* an `ivec2` uniform's words read raw: `v.x >> v.y` is `ARSHIFT_OR.i32`
     * with the amount moved to a register for its byte lane, `s < 0` an
     * `ICMP_OR.s32.lt.m1` and its select of 1.0 a `CSEL`, `float(s & 255)`
     * and `float((s >> 8) & 255)` `U8_TO_F32` of bytes 0 and 1, the colour
     * stored at fp32 (ES 3.00) */
    ("ishr", td!("intuni_ishr.vert"), td!("intuni_ishr.frag"), td!("intuni_ishr.expect.json")),
    /* case 72 (intlit): the int-counted loop folds to the constant 0.75,
     * the `ivec2`/`bvec2` constants to 1.0, and `int(u_in.x) == 2` is
     * `F16_TO_S32.rtz` of the uniform's fp16 half, `ICMP_OR.u32.eq.m1`
     * against the byte constant and the 16-bit `MUX` of 0.0 and 1.0; the
     * colour's words `MKVEC.v2i16 u2.w1.h0, r0^.h0` and the 1.0 pair. The
     * fragment shader reads no varying: the position program alone */
    (
        "72",
        ES100_PASSTHROUGH_VS,
        include_str!("../../../../tools/shaders/es100/intlit.frag"),
        td!("intbig_case72.expect.json"),
    ),
    /* case 112 (affectand): the inlined calls' flags fold through the `if`
     * (`bcsel(a, true, false)` is `a`) and `!b && sideEffectA &&
     * !sideEffectB` to `inot(u_false)`, whose select swaps its sides: two
     * `MUX.v2i16` on the bool uniform's word, read as it is (`MOV.i32 r0,
     * u2.w0`) */
    (
        "112",
        ES100_PASSTHROUGH_VS,
        include_str!("../../../../tools/shaders/es100/affectand.frag"),
        td!("intbig_case112.expect.json"),
    ),
    /* case 79 (idiv): `n / d` per lane and `100 / (..)`, each
     * `nir_lower_idiv`'s sequence (`U32_TO_F32`, `FRCP.f32`, the scale
     * `0x4f7ffffe`, `F32_TO_U32.rtz`, two `umul_high` of 16-bit halves, two
     * corrections, the sign by `LSHIFT_XOR.i32`), the operands
     * `F16_TO_S32.rtz` of the uniform's fp16 pairs (`u_d.xy * 10.0` one
     * `FMA.v2f16`, `abs(u_d.zw)` one `FADD.v2f16 .abs`), the quotients
     * `S32_TO_F32`, scaled at fp32 and narrowed at the store */
    (
        "79",
        ES100_PASSTHROUGH_VS,
        include_str!("../../../../tools/shaders/es100/idiv.frag"),
        td!("intbig_case79.expect.json"),
    ),
    /* the same program recorded for the loop study (intloop_idiv.frag is
     * idiv.frag, its vertex shader the position-only one) */
    ("idiv", td!("intloop_idiv.vert"), td!("intloop_idiv.frag"), td!("intloop_idiv.expect.json")),
    /* gl_test case 200 (intrt): a `uvec4` output, the uniform's three
     * words raw (`MOV.i32 r0, u2.w0`), `uint(gl_FragCoord.x)` the pixel's
     * column (`U16_TO_U32 r3, r59^.h0`), stored unconverted by
     * `BLEND.slot0.v4.u32` (docs/notes/mali-int-uniforms.md, 2.5) */
    ("intrt", td!("intuni_intrt.vert"), td!("intuni_intrt.frag"), td!("intuni_intrt.expect.json")),
    /* case 76 (boolany): a bool uniform's word and `any` / `all` of a
     * `bvec3` uniform's three words as 32-bit `LSHIFT_OR` / `LSHIFT_AND`
     * chains from the last lane (`u_bv.z` and `.y` share `u2`, `u_b` and
     * `.x` `u3`), each `?:` a `CSEL.u32` of 0.5 or 0.25, their sum fp32
     * and narrowed at the store; `greaterThan(u_v, vec4(0.5))` as two
     * `FCMP_OR.v2f16`, each just before its first reduction, the chains
     * `LSHIFT_OR.v2i16` / `LSHIFT_AND.v2i16` (`y` through one `IADD.v2u16
     * .h11`), the colour's `MUX.v2i16`s at the store
     * (docs/notes/mali-int-and-size.md) */
    (
        "76",
        td!("intbool_76_boolany.vert"),
        include_str!("../../../../tools/shaders/es100/boolany.frag"),
        td!("intbool_76_boolany.expect.json"),
    ),
];

/// The population's member `name` against its reference.
fn check_intbool(name: &str) {
    let (_, vs, fs, json) = INTBOOL_POPULATION.iter().find(|c| c.0 == name).expect("a member");
    check_program_for(name, vs, fs, json, false);
}

#[test]
fn case_72_intlit_is_byte_equal_to_mesa_26_2_1() {
    check_intbool("72");
}

#[test]
fn case_112_affectand_is_byte_equal_to_mesa_26_2_1() {
    check_intbool("112");
}

#[test]
fn case_76_boolany_is_byte_equal_to_mesa_26_2_1() {
    assert_eq!(td!("intbool_76_boolany.frag"), include_str!("../../../../tools/shaders/es100/boolany.frag"));
    check_intbool("76");
}

#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn intuni_ishr_is_byte_equal_to_mesa_26_2_1() {
    check_intbool("ishr");
}

#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn intuni_intrt_is_byte_equal_to_mesa_26_2_1() {
    let (_, vs, fs, json) = INTBOOL_POPULATION.iter().find(|c| c.0 == "intrt").expect("a member");
    let (v, f) = compile_linked(vs, fs);
    check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
    /* its one uniform, a uvec4, as gl_ref.py's `--uniform-values` sets it:
     * the integers 16, 17, 18, 19 */
    check_fs_stage_with(&f, json, VIEWPORT_64X64, &[], &|d| 16 + u32::from(d));
}

/// The integer colour outputs that still have no Mesa reference are
/// refused by name (`IntColour`), never compiled as a float colour (before
/// the refusal each compiled with `colour_f16` true: its integer words
/// converted to fp16 and stored `BLEND.v4.f16`): a mediump or lowp output
/// of more than one lane (the default int precision of a fragment shader is
/// mediump, so a bare `ivec4` is one), whose second lane shares the first's
/// register (Mesa's `MKVEC.v2i16`), and an integer output beside an output
/// of another type, each target's own register format. The highp ones and
/// a mediump or lowp scalar compile ([`es3prec_shapes_are_byte_equal_to_mesa_26_2_1`]),
/// in the register format of their type and precision.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn an_integer_colour_without_a_reference_is_refused_by_name() {
    let fs = |decls: &str, value: &str| {
        format!("#version 300 es\nprecision highp float;\n{decls}\nvoid main() {{ o = {value}; }}\n")
    };
    let u = "uvec4(1u, 2u, 3u, 4u)";
    let i = "ivec4(1, 2, 3, 4)";
    for src in [
        fs("out uvec4 o;", u),
        fs("out mediump uvec4 o;", u),
        fs("out ivec4 o;", i),
        fs("out lowp ivec2 o;", "ivec2(1, 2)"),
        fs("layout(location = 0) out highp uvec4 o;\nlayout(location = 1) out highp vec4 g;", u),
        fs("layout(location = 0) out highp uvec4 o;\nlayout(location = 1) out highp ivec4 g;", u),
    ] {
        refused_or_compiles(SHC_STAGE_FRAGMENT, &src);
    }
    use super::bir::RegFmt;
    for (src, fmt) in [
        (fs("out highp uvec4 o;", u), RegFmt::U32),
        (fs("precision highp int;\nout uvec4 o;", u), RegFmt::U32),
        (fs("out highp ivec4 o;", i), RegFmt::S32),
        (fs("precision highp int;\nout ivec4 o;", i), RegFmt::S32),
        (fs("out highp uint o;", "7u"), RegFmt::U32),
        (fs("out highp int o;", "7"), RegFmt::S32),
        (fs("out highp uvec2 o;", "uvec2(1u, 2u)"), RegFmt::U32),
        (fs("out mediump int o;", "7"), RegFmt::S16),
        (fs("out lowp uint o;", "7u"), RegFmt::U16),
        (fs("out uint o;", "7u"), RegFmt::U16),
    ] {
        let f = compile_alone(SHC_STAGE_FRAGMENT, &src).unwrap_or_else(|e| panic!("{src}: {e:?}"));
        assert!(!f.info.colour_f16, "{src}: its blend shader takes the integer key");
        assert_eq!(blend_formats(&f.code), [fmt], "{src}");
    }
}

/// The register format of every `BLEND` of `code`, read back from its
/// disassembly (`BLEND.slotN.v4.<format>`).
#[cfg(not(feature = "report-es2"))]
fn blend_formats(code: &[u64]) -> Vec<super::bir::RegFmt> {
    use super::bir::RegFmt;
    let mut out = Vec::new();
    for &w in code {
        let mut t = String::new();
        if super::isa::describe_word(w, &mut t).is_err() || !t.starts_with("BLEND.") {
            continue;
        }
        let m = t.split_whitespace().next().unwrap_or("");
        let fmt = m.split('.').find_map(|p| match p {
            "f16" => Some(RegFmt::F16),
            "f32" => Some(RegFmt::F32),
            "s32" => Some(RegFmt::S32),
            "s16" => Some(RegFmt::S16),
            "u32" => Some(RegFmt::U32),
            "u16" => Some(RegFmt::U16),
            _ => None,
        });
        out.push(fmt.unwrap_or_else(|| panic!("a BLEND without a register format: {t}")));
    }
    out
}

/// gl_test 241/242 es3_precision_int/uint's program
/// (driver/tools/pvrlab/gl_test_es3_precision.inc `es3prec_run`, the
/// shape of dEQP-GLES3 shaders.precision.{int,uint}.*_fragment): two
/// integer attributes passed on as flat varyings of precision `prec`, the
/// fragment shader's scalar output `o_out = v_in0 OP v_in1`.
#[cfg(not(feature = "report-es2"))]
fn es3prec_program(ty: &str, prec: &str, op: &str) -> (String, String) {
    let vs = format!(
        "#version 300 es\n\
         layout(location = 1) in highp {ty} a_in0;\n\
         layout(location = 2) in highp {ty} a_in1;\n\
         flat out {prec} {ty} v_in0;\n\
         flat out {prec} {ty} v_in1;\n\
         void main()\n\
         {{\n    \
         vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));\n    \
         gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);\n    \
         v_in0 = a_in0;\n    \
         v_in1 = a_in1;\n\
         }}\n"
    );
    let fs = format!(
        "#version 300 es\n\
         flat in {prec} {ty} v_in0;\n\
         flat in {prec} {ty} v_in1;\n\
         layout(location = 0) out {prec} {ty} o_out;\n\
         void main()\n\
         {{\n    \
         o_out = v_in0 {op} v_in1;\n\
         }}\n"
    );
    (vs, fs)
}

/// The Mesa 26.2.1 drm-shim references (tools/mali/deqp_ref.sh
/// `--instrument shim`) of gl_test 241/242's `*` programs, one for each
/// type and precision; `+` and `-` draw the same fragment program, for
/// Mesa's link moves the arithmetic of the two flat varyings into the
/// vertex shader (nir_opt_varyings' backward code motion, motion.rs: the
/// varying program's `IMUL.i32`, `IADD.s32`, `ISUB.s32`), and the fragment
/// program stores the loaded result: highp `BLEND.v4.s32`/`.u32` of four
/// registers, lanes 1-3 0; mediump and lowp `U16_TO_U32` of the low half
/// and `BLEND.v4.s16`/`.u16` of two.
#[cfg(not(feature = "report-es2"))]
const ES3PREC_REFS: [(&str, &str, &str, &str, &str); 6] = [
    (
        "int",
        "highp",
        td!("es3prec_int_highp_mul.vert"),
        td!("es3prec_int_highp_mul.frag"),
        td!("es3prec_int_highp_mul.expect.json"),
    ),
    (
        "int",
        "mediump",
        td!("es3prec_int_mediump_mul.vert"),
        td!("es3prec_int_mediump_mul.frag"),
        td!("es3prec_int_mediump_mul.expect.json"),
    ),
    (
        "int",
        "lowp",
        td!("es3prec_int_lowp_mul.vert"),
        td!("es3prec_int_lowp_mul.frag"),
        td!("es3prec_int_lowp_mul.expect.json"),
    ),
    (
        "uint",
        "highp",
        td!("es3prec_uint_highp_mul.vert"),
        td!("es3prec_uint_highp_mul.frag"),
        td!("es3prec_uint_highp_mul.expect.json"),
    ),
    (
        "uint",
        "mediump",
        td!("es3prec_uint_mediump_mul.vert"),
        td!("es3prec_uint_mediump_mul.frag"),
        td!("es3prec_uint_mediump_mul.expect.json"),
    ),
    (
        "uint",
        "lowp",
        td!("es3prec_uint_lowp_mul.vert"),
        td!("es3prec_uint_lowp_mul.frag"),
        td!("es3prec_uint_lowp_mul.expect.json"),
    ),
];

/// The fragment program of `f` against region `fs.fragment` of `json`:
/// its words, padding and facts.
#[cfg(not(feature = "report-es2"))]
fn check_fragment_program(name: &str, f: &Stage, json: &str) {
    let rf = region(json, "fs.fragment").expect("fs.fragment");
    assert_words(&format!("{name} fs.fragment"), &trim(&f.code), &rf.words);
    assert_facts(
        &format!("{name} fs.fragment"),
        &rf,
        f.info.work_reg_count,
        f.info.preload,
        &f.info.fau,
        VIEWPORT_64X64,
        &|_| 0,
    );
    assert_eq!(f.code.len(), padded_words(rf.words.len()), "{name}: the padding");
}

/// Every program of gl_test 241 and 242 (both types, the three
/// precisions, `+`, `-` and `*`), linked as the product links it: its
/// fragment program is Mesa's, word for word, and stores the colour in the
/// register format of its type and precision. The vertex programs are not
/// compared: yakogl loads an integer attribute as f32 where Mesa's
/// `LD_ATTR_IMM` is `.auto`, and keeps storing `v_in1`, which Mesa's link
/// removes once the arithmetic has moved (the result is the same).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn es3prec_shapes_are_byte_equal_to_mesa_26_2_1() {
    use super::bir::RegFmt;
    for (ty, prec, vs_ref, fs_ref, json) in ES3PREC_REFS {
        let (vs, fs) = es3prec_program(ty, prec, "*");
        assert_eq!((vs.as_str(), fs.as_str()), (vs_ref, fs_ref), "es3prec_{ty}_{prec}_mul: the case's sources");
        let fmt = match (ty, prec) {
            ("int", "highp") => RegFmt::S32,
            ("int", _) => RegFmt::S16,
            ("uint", "highp") => RegFmt::U32,
            _ => RegFmt::U16,
        };
        for op in ["+", "-", "*"] {
            let name = format!("{ty} {prec} {op}");
            let (vs, fs) = es3prec_program(ty, prec, op);
            let (_, f) = compile_linked(&vs, &fs);
            check_fragment_program(&name, &f, json);
            assert_eq!(blend_formats(&f.code), [fmt], "{name}");
            assert!(!f.info.colour_f16, "{name}: its blend shader takes the integer key");
            /* the fragment shader compiled alone, as glCompileShader does
             * before the link, is not refused either */
            let alone = compile_alone(SHC_STAGE_FRAGMENT, &fs).unwrap_or_else(|e| panic!("{name} alone: {e:?}"));
            assert_eq!(blend_formats(&alone.code), [fmt], "{name} alone");
        }
    }
}

/// Integer outputs beside the case's, against their drm-shim references:
/// a mediump `uint` constant (one word of two 16-bit lanes, `7` and the
/// padding 0, from the FAU), a highp `int` constant, and a highp `ivec4`
/// of a flat varying stored whole (`BLEND.v4.s32` of its four words).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn integer_colour_constants_and_vectors_are_byte_equal_to_mesa_26_2_1() {
    for (name, vs, fs, json) in [
        (
            "es3prec_const_mediump_uint",
            td!("es3prec_const_mediump_uint.vert"),
            td!("es3prec_const_mediump_uint.frag"),
            td!("es3prec_const_mediump_uint.expect.json"),
        ),
        (
            "es3prec_const_highp_int",
            td!("es3prec_const_highp_int.vert"),
            td!("es3prec_const_highp_int.frag"),
            td!("es3prec_const_highp_int.expect.json"),
        ),
        (
            "es3prec_ivec4_highp",
            td!("es3prec_ivec4_highp.vert"),
            td!("es3prec_ivec4_highp.frag"),
            td!("es3prec_ivec4_highp.expect.json"),
        ),
    ] {
        let (_, f) = compile_linked(vs, fs);
        check_fragment_program(name, &f, json);
    }
}

#[test]
fn intloop_int_compare_is_byte_equal_to_mesa_26_2_1() {
    check_intbool("int_compare");
}

#[test]
fn case_79_idiv_is_byte_equal_to_mesa_26_2_1() {
    check_intbool("79");
}

#[test]
fn intloop_idiv_is_byte_equal_to_mesa_26_2_1() {
    check_intbool("idiv");
}

/* ---- loops Mesa keeps (#33) ------------------------------------------ */

/// The loops a run-time bound keeps (docs/notes/mali-loop-break.md, Part
/// 2; plan #154 loops-rt): each pair against its drm-shim reference,
/// every region and fact ([`check_program_for`]), the fragment program's
/// words with the kept-loop cap's edits ([`CapEdit`]: the counter's words
/// added, the registers it moves and the branch offsets over it fixed).
#[cfg(not(feature = "report-es2"))]
const LOOP_POPULATION: [(&str, &str, &str, &str); 2] = [
    /* `for (int i = 0; i < n; i++)` with `n` an `int` of a varying: the
     * header's `ICMP_OR.s32.ge.m1` of the counter and the bound, its
     * `BRANCHZ` (inverted by `bi_opt_control_flow`) to the exit, the body
     * `s += g + float(i); i++` and the back `JUMP`; `s` and `i` carried in
     * r4 and r5, each written in place by its update */
    ("loop_exit", td!("intloop_loop_exit.vert"), td!("intloop_loop_exit.frag"), td!("intloop_loop_exit.expect.json")),
    /* a kept loop in a kept loop, each with a `continue` and a `break`
     * behind run-time conditions (divnest.frag): the `continue`s' `if`s
     * swapped under `ine` (`ICMP_OR.u32.ne.m1`) to branch over the rest of
     * the body to the latch, the step once there (`j++`; `i + 1` is the one
     * of `outer = i + 1`, whose header phi is `i`'s); the inner `break` to
     * the inner exit inverted (`BRANCHZ`), the outer exit's two edges each
     * copying `n` and `outer` before its `JUMP`; the vertex program's
     * `v_s * 8.0` moved (Part 1's motion) */
    ("divnest", td!("intloop_divnest.vert"), td!("intloop_divnest.frag"), td!("intloop_divnest.expect.json")),
];

/// The population's member `name` against its reference with the kept-loop
/// cap's `edits` ([`capped`]).
#[cfg(not(feature = "report-es2"))]
fn check_loop(name: &str, edits: &[CapEdit]) {
    let (_, vs, fs, json) = LOOP_POPULATION.iter().find(|c| c.0 == name).expect("a member");
    let (v, f) = compile_linked(vs, fs);
    check_stages_capped(name, &v, &f, json, false, edits);
}

#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn intloop_loop_exit_is_mesa_26_2_1_with_the_loop_cap() {
    check_loop(
        "loop_exit",
        &[
            CapEdit::Fix(5, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r5, 0x0, #0x0)
            CapEdit::Add(6, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
            CapEdit::Add(7, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c70480c0c006), // ICMP_OR.s32.lt.m1 r7, r6, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c70280470305), // ICMP_OR.s32.ge.m1 r7, r5, r3, r7^ (Mesa: ICMP_OR.s32.ge.m1 r6, r5, r3, 0x0)
            CapEdit::Fix(10, 0x501fc02000000547), // BRANCHZ.reconverge r7^.h0, offset:5 (Mesa: BRANCHZ.reconverge r6^.h0, offset:5)
            CapEdit::Fix(11, 0x0090c70000090005), // S32_TO_F32 r7, r5 (Mesa: S32_TO_F32 r6, r5)
            CapEdit::Fix(12, 0x00a4c70000004701), // FADD.f32 r7, r1, r7^ (Mesa: FADD.f32 r6, r1, r6^)
            CapEdit::Fix(13, 0x00a4c40000004744), // FADD.f32 r4, r4^, r7^ (Mesa: FADD.f32 r4, r4^, r6^)
            CapEdit::Fix(15, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
        ],
    );
}

#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn intloop_divnest_is_mesa_26_2_1_with_the_loop_cap() {
    check_loop(
        "divnest",
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0090c40000090002), // S32_TO_F32 r4, r2 (Mesa: S32_TO_F32 r3, r2)
            CapEdit::Fix(6, 0x00f4c40280c00044), // FCMP_OR.f32.ge.m1 r4, r4^, r0, 0x0 (Mesa: FCMP_OR.f32.ge.m1 r3, r3^, r0, 0x0)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            CapEdit::Add(9, 0x00b4c4011145c044), // LSHIFT_OR.i32 r4, r4^, 0x0.b00, r5^
            CapEdit::Fix(10, 0x501fc03000000344), // BRANCHZ.eq.reconverge r4^.h0, offset:3 (Mesa: BRANCHZ.eq.reconverge r3^.h0, offset:3)
            CapEdit::Fix(13, 0x501fc01000001ac0), // BRANCHZ.eq.reconverge 0x0, offset:26 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:22)
            CapEdit::Fix(14, 0x00f0c40398c0c802), // ICMP_OR.u32.ne.m1 r4, r2, 0x3020100.b2, 0x0 (Mesa: ICMP_OR.u32.ne.m1 r3, r2, 0x3020100.b2, 0x0)
            CapEdit::Fix(16, 0x501fc03000001644), // BRANCHZ.eq.reconverge r4^.h0, offset:22 (Mesa: BRANCHZ.eq.reconverge r3^.h0, offset:18)
            CapEdit::Fix(17, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(18, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(19, 0x0090c60000090004), // S32_TO_F32 r6, r4 (Mesa: S32_TO_F32 r4, r3)
            CapEdit::Fix(20, 0x00f4c70280c00006), // FCMP_OR.f32.ge.m1 r7, r6, r0, 0x0 (Mesa: FCMP_OR.f32.ge.m1 r5, r4, r0, 0x0)
            CapEdit::Add(21, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(22, 0x00f8c80480c0c005), // ICMP_OR.s32.lt.m1 r8, r5, 0x0, 0x0
            CapEdit::Add(23, 0x00b4c7011148c047), // LSHIFT_OR.i32 r7, r7^, 0x0.b00, r8^
            CapEdit::Fix(24, 0x501fc02000000847), // BRANCHZ.reconverge r7^.h0, offset:8 (Mesa: BRANCHZ.reconverge r5^.h0, offset:8)
            CapEdit::Fix(25, 0x00f0c7039cc0c404), // ICMP_OR.u32.ne.m1 r7, r4, 0x1000000.b3, 0x0 (Mesa: ICMP_OR.u32.ne.m1 r5, r3, 0x1000000.b3, 0x0)
            CapEdit::Fix(26, 0x501fc03000000447), // BRANCHZ.eq.reconverge r7^.h0, offset:4 (Mesa: BRANCHZ.eq.reconverge r5^.h0, offset:4)
            CapEdit::Fix(27, 0x0114c7c000000000), // FADD_IMM.f32 r7, r0, #0xC0000000 (Mesa: FADD_IMM.f32 r5, r0, #0xC0000000)
            CapEdit::Fix(28, 0x00f4c60280c04746), // FCMP_OR.f32.ge.m1 r6, r6^, r7^, 0x0 (Mesa: FCMP_OR.f32.ge.m1 r4, r4^, r5^, 0x0)
            CapEdit::Fix(29, 0x501fc02000000346), // BRANCHZ.reconverge r6^.h0, offset:3 (Mesa: BRANCHZ.reconverge r4^.h0, offset:3)
            CapEdit::Fix(31, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Fix(32, 0x501fc017fffff2c0), // BRANCHZ.eq.reconverge 0x0, offset:-14 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
            CapEdit::Fix(33, 0x0110c440c00000c0), // IADD_IMM.i32 r4, 0x0, #0x40C00000 (Mesa: IADD_IMM.i32 r3, 0x0, #0x40C00000)
            CapEdit::Fix(34, 0x00f4c40280c04401), // FCMP_OR.f32.ge.m1 r4, r1, r4^, 0x0 (Mesa: FCMP_OR.f32.ge.m1 r3, r1, r3^, 0x0)
            CapEdit::Fix(35, 0x501fc03000000344), // BRANCHZ.eq.reconverge r4^.h0, offset:3 (Mesa: BRANCHZ.eq.reconverge r3^.h0, offset:3)
            CapEdit::Fix(39, 0x501fc017ffffddc0), // BRANCHZ.eq.reconverge 0x0, offset:-35 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-28)
        ],
    );
}

/// A builtin pair whose fragment shader reads no varying: vid.vert's
/// position program alone ([`cases_45_and_98_vertex_programs_are_byte_equal_to_mesa_26_2_1`])
/// and the fragment program, against the reference drawn with
/// `--uniform-values` ([`uniform_value`]).
#[cfg(not(feature = "report-es2"))]
fn check_builtin_loop(vs: &str, fs: &str, json: &str, edits: &[CapEdit]) {
    let (v, f) = compile_linked(vs, fs);
    check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
    check_fs_stage_capped(&f, vs, fs, json, VIEWPORT_64X64, edits);
}

/// Case 98 (uniloop): `for (int i = 0; float(i) < count; i++) { n += 1.0;
/// last = i; }` with `int last = -1`: three carried values (`n` r0, `last`
/// r1, `i` r2), the header's `MOV.i32 r3, r2` (the counter read after its
/// register is overwritten by `float(i)`), the latch's `IADD_IMM r2, r3,
/// #1` and `MOV.i32 r1, r3^` (`last = i`); the `-1` an `IADD_IMM
/// #0xFFFFFFFF`; the epilogue's `mod`, `floor` and `min` and the compare
/// of `last + 1` and `int(n)`. With the kept-loop cap ([`CapEdit`]) the
/// counter takes r3 (the header's copy of `i` moves to r4) and, the test a
/// float compare, its mask is OR-ed in by a `LSHIFT_OR`: 4 words more.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn builtin_98_is_mesa_26_2_1_with_the_loop_cap() {
    check_builtin_loop(
        td!("builtin_98.vert"),
        td!("builtin_98.frag"),
        td!("builtin_98.expect.json"),
        &[
            CapEdit::Fix(2, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(3, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(4, 0x0091c40000000002), // MOV.i32 r4, r2 (Mesa: MOV.i32 r3, r2)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            CapEdit::Add(9, 0x00b4c2011145c042), // LSHIFT_OR.i32 r2, r2^, 0x0.b00, r5^
            CapEdit::Fix(12, 0x0110c20000000104), // IADD_IMM.i32 r2, r4, #0x1 (Mesa: IADD_IMM.i32 r2, r3, #0x1)
            CapEdit::Fix(13, 0x0091c10000000044), // MOV.i32 r1, r4^ (Mesa: MOV.i32 r1, r3^)
            CapEdit::Fix(14, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
        ],
    );
}

/// Case 45 (dynidx): `for (int i = 0; i < n; ++i) c += cols[idx + i];`:
/// four carried lanes and the counter, the header's compare against the
/// FAU word of `n`, the body's `IADD.s32` of `idx`'s word and the counter,
/// the shift by 4 and the `LD_PKA.i128` that waits on itself in a block
/// entered once a pass. Drawn without `--uniform-values` (gl_ref.py sets
/// no int uniform): `idx` and `n`, `u2.w0` and `u2.w1`, are 0. With the
/// kept-loop cap ([`CapEdit`]) the counter takes r5 and its mask is the
/// integer test's third source (`va_fuse_cmp`): 3 words more.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn builtin_45_is_mesa_26_2_1_with_the_loop_cap() {
    let (fs, json) = (td!("builtin_45.frag"), td!("builtin_45.expect.json"));
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("the fragment shader compiles");
    let rf = capped(
        region(json, "fs.fragment").expect("fs.fragment"),
        &[
            CapEdit::Fix(4, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
            CapEdit::Add(5, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Add(6, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c60480c0c005), // ICMP_OR.s32.lt.m1 r6, r5, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c60280468504), // ICMP_OR.s32.ge.m1 r6, r4, u2.w1, r6^ (Mesa: ICMP_OR.s32.ge.m1 r5, r4, u2.w1, 0x0)
            CapEdit::Fix(9, 0x501fc02000000946), // BRANCHZ.reconverge r6^.h0, offset:9 (Mesa: BRANCHZ.reconverge r5^.h0, offset:9)
            CapEdit::Fix(10, 0x00a8c60000000484), // IADD.s32 r6, u2.w0, r4 (Mesa: IADD.s32 r5, u2.w0, r4)
            CapEdit::Fix(11, 0x00b4c60111c0c946), // LSHIFT_OR.i32 r6, r6^, 0x7060504.b00, 0x0 (Mesa: LSHIFT_OR.i32 r5, r5^, 0x7060504.b00, 0x0)
            CapEdit::Fix(12, 0x086a86f83800c046), // LD_PKA.i128.unsigned.slot0.wait0 @r6:r7:r8:r9, r6^, 0x0 (Mesa: LD_PKA.i128.unsigned.slot0.wait0 @r6:r7:r8:r9, r5^, 0x0)
            CapEdit::Fix(18, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
        ],
    );
    assert_words("fs.fragment", &trim(&f.code), &rf.words);
    assert_facts("fs.fragment", &rf, f.info.work_reg_count, f.info.preload, &f.info.fau, VIEWPORT_64X64, &|_| 0);
    assert_eq!(f.code.len(), padded_words(rf.words.len()));
}

/// Case 104 (divloop), its top half: bands.vert + divloop.frag through the
/// link (the vertex program's `v_s * 8.0` moved), `for (int i = 0;
/// float(i) < bound; i++)` with `bound = b > 6.5 ? 1.0e9 : b` (the
/// `0x4E6E6B28` in the program), the compare against a register. Its
/// band 7 is why the cap exists (docs/notes/mali-loop-board-failures.md):
/// Mesa's program runs about 1e9 passes per fragment there, past the job
/// timeout. With the cap ([`CapEdit`]) the counter takes r4, the header's
/// copy of `i` r5, and a `LSHIFT_OR` ORs its mask into the float test.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn alu_divloop_is_mesa_26_2_1_with_the_loop_cap() {
    check_linked_capped(
        td!("alu_divloop.vert"),
        td!("alu_divloop.frag"),
        td!("alu_divloop.expect.json"),
        &[
            CapEdit::Fix(8, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(9, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(10, 0x0091c50000000003), // MOV.i32 r5, r3 (Mesa: MOV.i32 r4, r3)
            CapEdit::Add(13, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(14, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Add(15, 0x00b4c3011146c043), // LSHIFT_OR.i32 r3, r3^, 0x0.b00, r6^
            CapEdit::Fix(18, 0x0110c30000000105), // IADD_IMM.i32 r3, r5, #0x1 (Mesa: IADD_IMM.i32 r3, r4, #0x1)
            CapEdit::Fix(19, 0x0091c20000000045), // MOV.i32 r2, r5^ (Mesa: MOV.i32 r2, r4^)
            CapEdit::Fix(20, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
        ],
    );
}

/* ---- dEQP-GLES2 mediump kept loops (plan #377) ------------------------ */

/// [`check_deqp_loop`] of a reference whose kept loop is in the vertex
/// shader's varying program: that program's words with the kept-loop cap's
/// `edits`, the fragment program and every other region and fact the
/// reference's (gl_ref.py's uniform words, as [`check_deqp_loop`]).
fn check_deqp_vs_loop(vs: &str, fs: &str, json: &str, edits: &[CapEdit]) {
    let (v, f) = compile_linked(vs, fs);
    let names = uniform_names(vs, fs);
    let ints = typed_uniform_names(vs, fs, &["int", "ivec"]);
    let bools = typed_uniform_names(vs, fs, &["bool", "bvec"]);
    let uv = |rows: &[(String, u16, u16)], d: u16| {
        let (name, first, _) = rows.iter().find(|r| d >= r.1 && d < r.1 + r.2).expect("a uniform row holds the dword");
        let k = names.iter().position(|n| n == name).expect("the uniform is declared");
        let x = 16 * (k as u32 + 1) + u32::from(d - first);
        if bools.contains(name) {
            if (d - first).is_multiple_of(2) {
                u32::MAX
            } else {
                0
            }
        } else if ints.contains(name) {
            x
        } else {
            (x as f32).to_bits()
        }
    };
    check_vs_stage_capped(&v, json, VIEWPORT_64X64, edits, &|d| uv(&v.uniforms, d));
    check_fs_stage_with(&f, json, VIEWPORT_64X64, &[], &|d| uv(&f.uniforms, d));
}

/// deqp_loops_vs_for_uni, the vertex twin of
/// [`deqp_loops_fs_for_uni_is_mesa_26_2_1_with_the_loop_cap`]
/// (`for (mediump int ndx = 0; ndx < ui_three; ndx++) res = res.yzwx;` in
/// the vertex shader, docs/notes/mali-deqp-loops.md section 8.4 (a)): the
/// loop is in the varying program, the position program Mesa's 24-word
/// pass-through. `res` enters as two `V2F32_TO_V2F16` of the attribute and
/// is carried as two 16-bit `vec2` phis, the body two `MKVEC.v2i16` (the
/// `zw` pair's first), the stores' `F16_TO_F32` of the phis' halves.
#[test]
fn deqp_loops_vs_for_uni_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops_vs_for_uni.vert"),
        td!("deqp_loops_vs_for_uni.frag"),
        td!("deqp_loops_vs_for_uni.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418b02), // ICMP_OR.s32.ge.m1 r1, r2, u5.w1, r1^ (Mesa: .., 0x0)
            CapEdit::Fix(10, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: r3.h1)
            CapEdit::Fix(11, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: offset:-7)
            CapEdit::Fix(16, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: r3^.h0)
        ],
    );
}

/// deqp_loops_vs_vector (`for (ivec4 i = ivec4(0); i.x < ui_three; i++)`):
/// the `ivec4` counter is one scalar phi, the words those of
/// [`deqp_loops_vs_for_uni_is_mesa_26_2_1_with_the_loop_cap`], the same edits.
#[test]
fn deqp_loops_vs_vector_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops_vs_vector.vert"),
        td!("deqp_loops_vs_vector.frag"),
        td!("deqp_loops_vs_vector.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418b02), // ICMP_OR.s32.ge.m1 r1, r2, u5.w1, r1^ (Mesa: .., 0x0)
            CapEdit::Fix(10, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: r3.h1)
            CapEdit::Fix(11, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: offset:-7)
            CapEdit::Fix(16, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: r3^.h0)
        ],
    );
}

/// deqp_loops_vs_select (`i < (ub_true ? ui_three : 0)`): the bound's
/// `CSEL.u32.eq` on the bool uniform's word in the header, as the fragment
/// twin's ([`deqp_loops_fs_select_is_mesa_26_2_1_with_the_loop_cap`]); the
/// cap's compare takes r5, the select's r1.
#[test]
fn deqp_loops_vs_select_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops_vs_select.vert"),
        td!("deqp_loops_vs_select.frag"),
        td!("deqp_loops_vs_select.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(8, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(9, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            CapEdit::Fix(10, 0x00f8c10280454102), // ICMP_OR.s32.ge.m1 r1, r2, r1^, r5^ (Mesa: .., 0x0)
            CapEdit::Fix(12, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: r3.h1)
            CapEdit::Fix(13, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: r3^.h0)
            CapEdit::Fix(15, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: offset:-9)
            CapEdit::Fix(18, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: r3^.h0)
        ],
    );
}

/// deqp_loops_vs_float_uni (`for (highp float ndx = 0.05; ndx < uf_one;
/// ndx += uf_third)`): the fp32 counter's head test `FCMP_OR.f32.ge.m1`
/// (`inot(flt)`), the cap's compare OR-ed in by its own `LSHIFT_OR` (the
/// fragment walk's float form), the step `FADD.f32` after the body's pairs.
#[test]
fn deqp_loops_vs_float_uni_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops_vs_float_uni.vert"),
        td!("deqp_loops_vs_float_uni.frag"),
        td!("deqp_loops_vs_float_uni.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c23d4ccccdc0), // IADD_IMM.i32 r2, 0x0, #0x3D4CCCCD (Mesa: .reconverge)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f4c50280c08c02), // FCMP_OR.f32.ge.m1 r5, r2, u6.w0, 0x0 (Mesa: r1)
            CapEdit::Add(9, 0x00b4c1011141c045), // LSHIFT_OR.i32 r1, r5^, 0x0.b00, r1^
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: r3.h1)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: offset:-7)
            CapEdit::Fix(17, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: r3^.h0)
        ],
    );
}

/// deqp_vsloop3_for_dyn_function_call_inout
/// (`loops.for_dynamic_iterations.function_call_inout_vertex`, plan #402
/// `proto-vsloop3`): the inlined `inout` call's highp parameter hands the
/// pair back unchanged (nir.rs `vs_kept_end`), the bound `one*ui_three`
/// of the fp16 `int(a_one + 0.5)` (`F16_TO_S32.rtz`); Mesa's words with
/// the cap's.
#[test]
fn deqp_vsloop3_for_dyn_function_call_inout_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop3_for_dyn_function_call_inout.vert"),
        td!("deqp_vsloop3_for_dyn_function_call_inout.frag"),
        td!("deqp_vsloop3_for_dyn_function_call_inout.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: .., 0x0)
            CapEdit::Fix(15, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: r4.h1)
            CapEdit::Fix(16, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: r4^.h0)
            CapEdit::Fix(18, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: offset:-8)
            CapEdit::Fix(21, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: r4^.h0)
        ],
    );
}

/// deqp_vsloop3_do_dyn_function_call_inout
/// (`loops.do_while_dynamic_iterations.function_call_inout_vertex`): the
/// `do_while` twin, its `++i` and bound before the test, the exit's
/// `F16_TO_F32` of the phis' halves before the `BRANCHZ`; the cap moves the
/// header's and the stores' registers one on.
/// On the shader NIR path (feature `mali-shader-nir`, snir/loop_cap.rs)
/// the counter's step and compare stand right before the loop test's
/// compare, after the loop's own `i + 1` it reads, where the old walks
/// put the step before `i + 1`; the rest is Mesa's with the registers
/// moved on, so each path has its own edits.
#[test]
fn deqp_vsloop3_do_dyn_function_call_inout_is_mesa_26_2_1_with_the_loop_cap() {
    let edits: &[CapEdit] = if cfg!(mali_snir) {
        &[
            CapEdit::Add(8, 0x5110c400001000c0),  // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Add(12, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Fix(9, 0x0091c50000000002), // MOV.i32 r5, r2 (Mesa: MOV.i32 r4, r2)
            CapEdit::Fix(11, 0x00a0c600000a8b00), // IMUL.i32 r6, r0, u5.w1 (Mesa: IMUL.i32 r5, r0, u5.w1)
            CapEdit::Fix(14, 0x00f8c60280474603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, r7^ (Mesa: ICMP_OR.s32.ge.m1 r5, r3, r5^, 0x0)
            CapEdit::Fix(15, 0x0090c700100b0002), // F16_TO_F32 r7, r2.h1 (Mesa: F16_TO_F32 r6, r2.h1)
            CapEdit::Fix(17, 0x0090c800100b0001), // F16_TO_F32 r8, r1.h1 (Mesa: F16_TO_F32 r7, r1.h1)
            CapEdit::Fix(18, 0x501fc02000000346), // BRANCHZ.reconverge r6^.h0, offset:3 (Mesa: BRANCHZ.reconverge r5^.h0, offset:3)
            CapEdit::Fix(19, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(20, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(21, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
            CapEdit::Fix(23, 0x006148021a000000), // STORE.i32.estream.slot0 @r8, [r0:r1], offset:0 (Mesa: STORE.i32.estream.slot0 @r7, [r0:r1], offset:0)
            CapEdit::Fix(31, 0x786147029a000040), // STORE.i32.estream.slot2.end @r7, [r0^:r1^], offset:0 (Mesa: STORE.i32.estream.slot2.end @r6, [r0^:r1^], offset:0)
        ]
    } else {
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000002), // MOV.i32 r5, r2 (Mesa: MOV.i32 r4, r2)
            CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(13, 0x00a0c700000a8b00), // IMUL.i32 r7, r0, u5.w1 (Mesa: r5)
            CapEdit::Fix(14, 0x00f8c60280464703), // ICMP_OR.s32.ge.m1 r6, r3, r7^, r6^ (Mesa: r5, r3, r5^, 0x0)
            CapEdit::Fix(15, 0x0090c700100b0002), // F16_TO_F32 r7, r2.h1 (Mesa: r6)
            CapEdit::Fix(17, 0x0090c800100b0001), // F16_TO_F32 r8, r1.h1 (Mesa: r7)
            CapEdit::Fix(18, 0x501fc02000000346), // BRANCHZ.reconverge r6^.h0, offset:3 (Mesa: r5^.h0)
            CapEdit::Fix(19, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: r4.h1)
            CapEdit::Fix(20, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: r4^.h0)
            CapEdit::Fix(21, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: offset:-11)
            CapEdit::Fix(23, 0x006148021a000000), // STORE.i32.estream.slot0 @r8, [r0:r1], offset:0 (Mesa: @r7)
            CapEdit::Fix(31, 0x786147029a000040), // STORE.i32.estream.slot2.end @r7, [r0^:r1^], offset:0 (Mesa: @r6)
        ]
    };
    check_deqp_vs_loop(
        td!("deqp_vsloop3_do_dyn_function_call_inout.vert"),
        td!("deqp_vsloop3_do_dyn_function_call_inout.frag"),
        td!("deqp_vsloop3_do_dyn_function_call_inout.expect.json"),
        edits,
    );
}

/// deqp_vsloop3_wh_uni_function_call_inout
/// (`loops.while_uniform_iterations.function_call_inout_vertex`): the
/// `while (i++ < ui_three)` counter split as `opt_split_alu_of_phi` splits
/// it (nir.rs `vs_split_alu_of_phi`: `i + 1` a phi of its own, 1 on entry,
/// its step at the end of the latch). The cap's start stands before the
/// split phi's `#0x1`, which takes the pre-header's `.reconverge`.
/// On the shader NIR path (feature `mali-shader-nir`, snir/loop_cap.rs)
/// the counter's start is the pre-header's last word, after the split
/// phi's `#0x1`, and takes the `.reconverge`, where the old walks put it
/// before; the rest is Mesa's with the registers moved on, so each path
/// has its own edits.
#[test]
fn deqp_vsloop3_wh_uni_function_call_inout_is_mesa_26_2_1_with_the_loop_cap() {
    let edits: &[CapEdit] = if cfg!(mali_snir) {
        &[
            CapEdit::Add(5, 0x5110c400001000c0),  // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Add(8, 0x0110c4ffffffff44),  // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(9, 0x00f8c10480c0c004),  // ICMP_OR.s32.lt.m1 r1, r4, 0x0, 0x0
            CapEdit::Fix(4, 0x0110c300000001c0), // IADD_IMM.i32 r3, 0x0, #0x1 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x1)
            CapEdit::Fix(6, 0x0091c50000000041), // MOV.i32 r5, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Fix(7, 0x0091c60000000043), // MOV.i32 r6, r3^ (Mesa: MOV.i32 r5, r3^)
            CapEdit::Fix(10, 0x00f8c10280418b42), // ICMP_OR.s32.ge.m1 r1, r2^, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2^, u5.w1, 0x0)
            CapEdit::Fix(12, 0x00a1c10010050005), // MKVEC.v2i16 r1, r5.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(13, 0x00a1c00010054540), // MKVEC.v2i16 r0, r0^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(14, 0x0110c30000000106), // IADD_IMM.i32 r3, r6, #0x1 (Mesa: IADD_IMM.i32 r3, r5, #0x1)
            CapEdit::Fix(15, 0x0091c20000000046), // MOV.i32 r2, r6^ (Mesa: MOV.i32 r2, r5^)
            CapEdit::Fix(16, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-9)
            CapEdit::Fix(19, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ]
    } else {
        &[
            CapEdit::Fix(4, 0x0110c300001000c0), // IADD_IMM.i32 r3, 0x0, #0x1000 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x1)
            CapEdit::Add(5, 0x5110c400000001c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1 (Mesa's word, its register one on)
            CapEdit::Fix(6, 0x0091c50000000041), // MOV.i32 r5, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Fix(7, 0x0091c60000000044), // MOV.i32 r6, r4^ (Mesa: MOV.i32 r5, r3^)
            CapEdit::Add(8, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(9, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(10, 0x00f8c10280418b42), // ICMP_OR.s32.ge.m1 r1, r2^, u5.w1, r1^ (Mesa: .., 0x0)
            CapEdit::Fix(12, 0x00a1c10010050005), // MKVEC.v2i16 r1, r5.h1, r0.h0 (Mesa: r4.h1)
            CapEdit::Fix(13, 0x00a1c00010054540), // MKVEC.v2i16 r0, r0^.h1, r5^.h0 (Mesa: r4^.h0)
            CapEdit::Fix(14, 0x0110c40000000106), // IADD_IMM.i32 r4, r6, #0x1 (Mesa: IADD_IMM.i32 r3, r5, #0x1)
            CapEdit::Fix(15, 0x0091c20000000046), // MOV.i32 r2, r6^ (Mesa: MOV.i32 r2, r5^)
            CapEdit::Fix(16, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: offset:-9)
            CapEdit::Fix(19, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: r4^.h0)
        ]
    };
    check_deqp_vs_loop(
        td!("deqp_vsloop3_wh_uni_function_call_inout.vert"),
        td!("deqp_vsloop3_wh_uni_function_call_inout.frag"),
        td!("deqp_vsloop3_wh_uni_function_call_inout.expect.json"),
        edits,
    );
}

/// deqp_vsloop4_idx_vec2_dl_static
/// (`indexing.vector_subscript.vec2_dynamic_loop_subscript_write_static_subscript_read_vertex`,
/// VL4-A of docs/notes/mali-deqp-vsloop4.md; plan #402 `lower-vsloop4`):
/// the undefined `mediump vec2 tmp` carried as one fp16 pair from 0
/// (`IADD_IMM.i32 r1, 0x0, #0x0`), the run-time lane write `tmp[i] =
/// coords.x` one two-lane select (nir.rs `vs_pair_bcsel16`: `MKVEC.v2i16`
/// of the two compares' masks, `MUX.v2i16 r1, r1^, r0.h00, ..`),
/// `coords.yx * 0.5` one `FMA.v2f16` of the swizzled pair. The cap moves the
/// body's compares one register on.
#[test]
fn deqp_vsloop4_idx_vec2_dl_static_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop4_idx_vec2_dl_static.vert"),
        td!("deqp_vsloop4_idx_vec2_dl_static.frag"),
        td!("deqp_vsloop4_idx_vec2_dl_static.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448b02), // ICMP_OR.s32.ge.m1 r4, r2, u5.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u5.w1, 0x0)
            CapEdit::Fix(8, 0x501fc02000000744), // BRANCHZ.reconverge r4^.h0, offset:7 (Mesa: r3^.h0)
            CapEdit::Fix(9, 0x00f0c40080c0c002), // ICMP_OR.u32.eq.m1 r4, r2, 0x0, 0x0 (Mesa: r3)
            CapEdit::Fix(10, 0x00f0c5009cc0c402), // ICMP_OR.u32.eq.m1 r5, r2, 0x1000000.b3, 0x0 (Mesa: r4)
            CapEdit::Fix(11, 0x00a1c40000054544), // MKVEC.v2i16 r4, r4^.h0, r5^.h0 (Mesa: r3, r3^.h0, r4^.h0)
            CapEdit::Fix(12, 0x00b9c10122440041), // MUX.v2i16 r1, r1^, r0.h00, r4^ (Mesa: r3^)
            CapEdit::Fix(15, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: offset:-9)
        ],
    );
}

/// deqp_vsloop3_for_uni_sequence
/// (`loops.for_uniform_iterations.sequence_vertex`, plan #402 `lower-vsloop-seq`):
/// two `for` loops on one counter declared without an initialiser
/// (`mediump int i; for (i = 0; ..)`, then `for (; i < ui_five; ..)`):
/// the counter's phi first in each header (nir.rs `registration_order`,
/// ir.rs `Module::local_init`), the second loop entering on the first
/// loop's fp16 pairs (nir.rs `vs_pair_groups`) with Mesa's three moves
/// between the loops; each loop the single loop's cap edits
/// ([`deqp_loops_vs_for_uni_is_mesa_26_2_1_with_the_loop_cap`]).
#[test]
fn deqp_vsloop3_for_uni_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop3_for_uni_sequence.vert"),
        td!("deqp_vsloop3_for_uni_sequence.frag"),
        td!("deqp_vsloop3_for_uni_sequence.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418b02), // ICMP_OR.s32.ge.m1 r1, r2, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u5.w1, 0x0)
            CapEdit::Fix(10, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(11, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(15, 0x0091c20000000044), // MOV.i32 r2, r4^ (Mesa: MOV.i32.reconverge r2, r3^)
            CapEdit::Add(16, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(17, 0x0091c40000000042), // MOV.i32 r4, r2^ (Mesa: MOV.i32 r3, r2^)
            CapEdit::Add(18, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(19, 0x00f8c20480c0c003), // ICMP_OR.s32.lt.m1 r2, r3, 0x0, 0x0
            CapEdit::Fix(20, 0x00f8c20280428c01), // ICMP_OR.s32.ge.m1 r2, r1, u6.w0, r2^ (Mesa: ICMP_OR.s32.ge.m1 r2, r1, u6.w0, 0x0)
            CapEdit::Fix(22, 0x00a1c20010050004), // MKVEC.v2i16 r2, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r2, r3.h1, r0.h0)
            CapEdit::Fix(23, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(25, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(28, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: F16_TO_F32 r2, r3^.h0)
        ],
    );
}

/// deqp_vsloop4_idx_vec2_dl_dl
/// (`indexing.vector_subscript.vec2_dynamic_loop_subscript_write_dynamic_loop_subscript_read_vertex`,
/// VL4-B): the first loop as
/// [`deqp_vsloop4_idx_vec2_dl_static_is_mesa_26_2_1_with_the_loop_cap`]'s,
/// the second a kept loop of its own whose mediump sum `res` is a 16-bit
/// phi from 0 (`IADD_IMM.i32 r0, 0x0, #0x0`; the body reads `tmp`'s fp16
/// pair) and whose run-time read `tmp[i]` is Mesa's bisection
/// (`ICMP_OR.s32.lt.m1 .., 0x1000000.b3`, `MUX.v2i16 .., r1.h11, r1.h00, ..`).
/// Each loop has its own cap.
#[test]
fn deqp_vsloop4_idx_vec2_dl_dl_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop4_idx_vec2_dl_dl.vert"),
        td!("deqp_vsloop4_idx_vec2_dl_dl.frag"),
        td!("deqp_vsloop4_idx_vec2_dl_dl.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448b02), // ICMP_OR.s32.ge.m1 r4, r2, u5.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u5.w1, 0x0)
            CapEdit::Fix(8, 0x501fc02000000744), // BRANCHZ.reconverge r4^.h0, offset:7 (Mesa: r3^.h0)
            CapEdit::Fix(9, 0x00f0c40080c0c002), // ICMP_OR.u32.eq.m1 r4, r2, 0x0, 0x0 (Mesa: r3)
            CapEdit::Fix(10, 0x00f0c5009cc0c402), // ICMP_OR.u32.eq.m1 r5, r2, 0x1000000.b3, 0x0 (Mesa: r4)
            CapEdit::Fix(11, 0x00a1c40000054544), // MKVEC.v2i16 r4, r4^.h0, r5^.h0 (Mesa: r3, r3^.h0, r4^.h0)
            CapEdit::Fix(12, 0x00b9c10122440041), // MUX.v2i16 r1, r1^, r0.h00, r4^ (Mesa: r3^)
            CapEdit::Fix(15, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: offset:-9)
            CapEdit::Fix(17, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(18, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(19, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(20, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(21, 0x00f8c40280448b02), // ICMP_OR.s32.ge.m1 r4, r2, u5.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u5.w1, 0x0)
            CapEdit::Fix(22, 0x501fc02000000544), // BRANCHZ.reconverge r4^.h0, offset:5 (Mesa: r3^.h0)
            CapEdit::Fix(23, 0x00f8c4049cc0c402), // ICMP_OR.s32.lt.m1 r4, r2, 0x1000000.b3, 0x0 (Mesa: r3)
            CapEdit::Fix(24, 0x00b9c40130440101), // MUX.v2i16 r4, r1.h11, r1.h00, r4^.h00 (Mesa: r3, .., r3^.h00)
            CapEdit::Fix(25, 0x00a5c00000004440), // FADD.v2f16 r0, r0^.h00, r4^.h00 (Mesa: r3^.h00)
            CapEdit::Fix(27, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: offset:-7)
        ],
    );
}

/// deqp_vsloop3_wh_dyn_sequence
/// (`loops.while_dynamic_iterations.sequence_vertex`, plan #402 `lower-vsloop-seq`):
/// two `while (i++ < one*ui_N)` loops: the step `i + 1` after the head
/// test (sched.rs `iterator_schedule`, Mesa's `bi_iterator_schedule`), the
/// latch's `vec2`s `zw`'s first (nir.rs `vs_kept_end`), the second loop
/// entering on the first loop's pairs and its counter.
#[test]
fn deqp_vsloop3_wh_dyn_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop3_wh_dyn_sequence.vert"),
        td!("deqp_vsloop3_wh_dyn_sequence.frag"),
        td!("deqp_vsloop3_wh_dyn_sequence.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
            CapEdit::Fix(16, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(17, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(18, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(19, 0x0091c20000000045), // MOV.i32 r2, r5^ (Mesa: MOV.i32.reconverge r2, r4^)
            CapEdit::Add(20, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(21, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(23, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(24, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(25, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
            CapEdit::Fix(28, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(29, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(30, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(33, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ],
    );
}

/// deqp_vsloop4_idx_vec2_dl_dynsub
/// (`indexing.vector_subscript.vec2_dynamic_loop_subscript_write_dynamic_subscript_read_vertex`,
/// VL4-C): the loop as
/// [`deqp_vsloop4_idx_vec2_dl_static_is_mesa_26_2_1_with_the_loop_cap`]'s
/// (the bound `u6.w1`), the reads `tmp[ui_zero] + tmp[ui_one]` after it
/// each Mesa's bisection of the uniform index (`ICMP_OR.s32.lt.m1 r2,
/// u5.w1, 0x1000000.b3, r0`, then `MUX.v2i16`).
#[test]
fn deqp_vsloop4_idx_vec2_dl_dynsub_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop4_idx_vec2_dl_dynsub.vert"),
        td!("deqp_vsloop4_idx_vec2_dl_dynsub.frag"),
        td!("deqp_vsloop4_idx_vec2_dl_dynsub.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448d02), // ICMP_OR.s32.ge.m1 r4, r2, u6.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u6.w1, 0x0)
            CapEdit::Fix(8, 0x501fc02000000744), // BRANCHZ.reconverge r4^.h0, offset:7 (Mesa: r3^.h0)
            CapEdit::Fix(9, 0x00f0c40080c0c002), // ICMP_OR.u32.eq.m1 r4, r2, 0x0, 0x0 (Mesa: r3)
            CapEdit::Fix(10, 0x00f0c5009cc0c402), // ICMP_OR.u32.eq.m1 r5, r2, 0x1000000.b3, 0x0 (Mesa: r4)
            CapEdit::Fix(11, 0x00a1c40000054544), // MKVEC.v2i16 r4, r4^.h0, r5^.h0 (Mesa: r3, r3^.h0, r4^.h0)
            CapEdit::Fix(12, 0x00b9c10122440041), // MUX.v2i16 r1, r1^, r0.h00, r4^ (Mesa: r3^)
            CapEdit::Fix(15, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: offset:-9)
        ],
    );
}

/// deqp_vsloop3_do_uni_sequence
/// (`loops.do_while_uniform_iterations.sequence_vertex`, plan #402 `lower-vsloop-seq`):
/// two `do .. while (++i < ui_N)` loops: after the first `res` is the
/// rotation of its pairs, and the second loop carries `(w, x)` and `(y,
/// z)`, each one of the first loop's phis (nir.rs `vs_pair_groups`).
#[test]
fn deqp_vsloop3_do_uni_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop3_do_uni_sequence.vert"),
        td!("deqp_vsloop3_do_uni_sequence.frag"),
        td!("deqp_vsloop3_do_uni_sequence.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c10280418b02), // ICMP_OR.s32.ge.m1 r1, r2, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u5.w1, 0x0)
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(14, 0x0091c10000000044), // MOV.i32 r1, r4^ (Mesa: MOV.i32.reconverge r1, r3^)
            CapEdit::Add(15, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(16, 0x0091c40000000040), // MOV.i32 r4, r0^ (Mesa: MOV.i32 r3, r0^)
            CapEdit::Add(18, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(19, 0x00f8c00480c0c003), // ICMP_OR.s32.lt.m1 r0, r3, 0x0, 0x0
            CapEdit::Fix(20, 0x00f8c00280408c02), // ICMP_OR.s32.ge.m1 r0, r2, u6.w0, r0^ (Mesa: ICMP_OR.s32.ge.m1 r0, r2, u6.w0, 0x0)
            CapEdit::Fix(22, 0x00a1c00010050104), // MKVEC.v2i16 r0, r4.h1, r1.h0 (Mesa: MKVEC.v2i16 r0, r3.h1, r1.h0)
            CapEdit::Fix(23, 0x00a1c10010054441), // MKVEC.v2i16 r1, r1^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r3^.h0)
            CapEdit::Fix(24, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(27, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: F16_TO_F32 r2, r3^.h0)
        ],
    );
}

/// deqp_loops2_vs_for_dyn_sequence
/// (`loops.for_dynamic_iterations.sequence_vertex`, plan #402 `lower-vsloop-seq`):
/// step LP7 of docs/notes/mali-loops2-lowering.md: the `dynamic` twin of
/// [`deqp_vsloop3_for_uni_sequence_is_mesa_26_2_1_with_the_loop_cap`].
#[test]
fn deqp_loops2_vs_for_dyn_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_dyn_sequence.vert"),
        td!("deqp_loops2_vs_for_dyn_sequence.frag"),
        td!("deqp_loops2_vs_for_dyn_sequence.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
            CapEdit::Fix(15, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(16, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(18, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(20, 0x0091c30000000045), // MOV.i32 r3, r5^ (Mesa: MOV.i32.reconverge r3, r4^)
            CapEdit::Add(21, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(22, 0x0091c50000000043), // MOV.i32 r5, r3^ (Mesa: MOV.i32 r4, r3^)
            CapEdit::Add(24, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(25, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(26, 0x00f8c30280464302), // ICMP_OR.s32.ge.m1 r3, r2, r3^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, r3^, 0x0)
            CapEdit::Fix(28, 0x00a1c30010050105), // MKVEC.v2i16 r3, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r3, r4.h1, r1.h0)
            CapEdit::Fix(29, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(31, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(34, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ],
    );
}

/// deqp_loops2_vs_wh_uni_sequence
/// (`loops.while_uniform_iterations.sequence_vertex`, plan #402 `lower-vsloop-seq`):
/// LP7: the `uniform` twin of
/// [`deqp_vsloop3_wh_dyn_sequence_is_mesa_26_2_1_with_the_loop_cap`].
#[test]
fn deqp_loops2_vs_wh_uni_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_wh_uni_sequence.vert"),
        td!("deqp_loops2_vs_wh_uni_sequence.frag"),
        td!("deqp_loops2_vs_wh_uni_sequence.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418b02), // ICMP_OR.s32.ge.m1 r1, r2, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u5.w1, 0x0)
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(14, 0x0091c10000000044), // MOV.i32 r1, r4^ (Mesa: MOV.i32.reconverge r1, r3^)
            CapEdit::Add(15, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(16, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(17, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(18, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(19, 0x00f8c10280418c02), // ICMP_OR.s32.ge.m1 r1, r2, u6.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u6.w0, 0x0)
            CapEdit::Fix(22, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(23, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(24, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(27, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: F16_TO_F32 r2, r3^.h0)
        ],
    );
}

/// deqp_loops2_vs_do_dyn_sequence
/// (`loops.do_while_dynamic_iterations.sequence_vertex`, plan #402 `lower-vsloop-seq`):
/// LP7: the `dynamic` twin of
/// [`deqp_vsloop3_do_uni_sequence_is_mesa_26_2_1_with_the_loop_cap`].
#[test]
fn deqp_loops2_vs_do_dyn_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_do_dyn_sequence.vert"),
        td!("deqp_loops2_vs_do_dyn_sequence.frag"),
        td!("deqp_loops2_vs_do_dyn_sequence.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(12, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(14, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
            CapEdit::Fix(16, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(17, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(18, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(19, 0x0091c20000000045), // MOV.i32 r2, r5^ (Mesa: MOV.i32.reconverge r2, r4^)
            CapEdit::Add(20, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(21, 0x0091c50000000041), // MOV.i32 r5, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(24, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(25, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(26, 0x00f8c10280464103), // ICMP_OR.s32.ge.m1 r1, r3, r1^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, r1^, 0x0)
            CapEdit::Fix(28, 0x00a1c10010050205), // MKVEC.v2i16 r1, r5.h1, r2.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r2.h0)
            CapEdit::Fix(29, 0x00a1c20010054542), // MKVEC.v2i16 r2, r2^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r2, r2^.h1, r4^.h0)
            CapEdit::Fix(30, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(33, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ],
    );
}

/// deqp_loops2_vs_for_uni_function_call_inout
/// (`loops.for_uniform_iterations.function_call_inout_vertex`, step LP6 of
/// docs/notes/mali-loops2-lowering.md; plan #402 `lower-vsloop3`): `func`
/// inlined, its highp `inout` parameter giving the carried pair back
/// unchanged (nir.rs `vs_kept_end`), the words those of
/// [`deqp_loops_vs_for_uni_is_mesa_26_2_1_with_the_loop_cap`], the same
/// edits.
#[test]
fn deqp_loops2_vs_for_uni_function_call_inout_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_uni_function_call_inout.vert"),
        td!("deqp_loops2_vs_for_uni_function_call_inout.frag"),
        td!("deqp_loops2_vs_for_uni_function_call_inout.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418b02), // ICMP_OR.s32.ge.m1 r1, r2, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u5.w1, 0x0)
            CapEdit::Fix(10, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(11, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: F16_TO_F32 r2, r3^.h0)
        ],
    );
}

/// deqp_loops2_vs_for_uni_nested: `for (i = 0; i < ui_two; i++) for (j =
/// 0; j < ui_three; j++) res = res.yzwx;` (`loops.for_uniform_iterations.nested_vertex`, step LP7 of
/// docs/notes/mali-loops2-lowering.md): a kept loop in a kept loop, the
/// inner one's phis the outer one's fp16 pairs as they are, one cap per
/// loop (nir.rs `walk`'s `outer_kept`, `vs_pair_groups`' carried pairs).
#[test]
fn deqp_loops2_vs_for_uni_nested_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_uni_nested.vert"),
        td!("deqp_loops2_vs_for_uni_nested.frag"),
        td!("deqp_loops2_vs_for_uni_nested.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448b02), // ICMP_OR.s32.ge.m1 r4, r2, u5.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u5.w1, 0x0)
            CapEdit::Fix(8, 0x501fc02000000e44), // BRANCHZ.reconverge r4^.h0, offset:14 (Mesa: BRANCHZ.reconverge r3^.h0, offset:11)
            CapEdit::Fix(9, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(10, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(11, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(12, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(14, 0x00f8c10280418c04), // ICMP_OR.s32.ge.m1 r1, r4, u6.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u6.w0, 0x0)
            CapEdit::Fix(16, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(17, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(18, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Fix(19, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(21, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32 r1, r4^)
            CapEdit::Fix(22, 0x501fc017ffffeec0), // BRANCHZ.eq.reconverge 0x0, offset:-18 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
        ],
    );
}

/// deqp_loops2_vs_for_dyn_nested: the `one * ui_N` bound twin of
/// [`deqp_loops2_vs_for_uni_nested_is_mesa_26_2_1_with_the_loop_cap`]
/// (`loops.for_dynamic_iterations.nested_vertex`): each bound's `IMUL.i32`
/// in its loop's header, the same edits per loop.
#[test]
fn deqp_loops2_vs_for_dyn_nested_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_dyn_nested.vert"),
        td!("deqp_loops2_vs_for_dyn_nested.frag"),
        td!("deqp_loops2_vs_for_dyn_nested.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8b00), // IMUL.i32 r5, r0, u5.w1 (Mesa: IMUL.i32 r4, r0, u5.w1)
            CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(12, 0x00f8c50280464503), // ICMP_OR.s32.ge.m1 r5, r3, r5^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(13, 0x501fc02000000f45), // BRANCHZ.reconverge r5^.h0, offset:15 (Mesa: BRANCHZ.reconverge r4^.h0, offset:12)
            CapEdit::Fix(14, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
            CapEdit::Add(15, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
            CapEdit::Fix(16, 0x0091c70000000042), // MOV.i32 r7, r2^ (Mesa: MOV.i32 r5, r2^)
            CapEdit::Add(18, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
            CapEdit::Add(19, 0x00f8c80480c0c006), // ICMP_OR.s32.lt.m1 r8, r6, 0x0, 0x0
            CapEdit::Fix(20, 0x00f8c20280484205), // ICMP_OR.s32.ge.m1 r2, r5, r2^, r8^ (Mesa: ICMP_OR.s32.ge.m1 r2, r4, r2^, 0x0)
            CapEdit::Fix(22, 0x00a1c20010050107), // MKVEC.v2i16 r2, r7.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r5.h1, r1.h0)
            CapEdit::Fix(23, 0x00a1c10010054741), // MKVEC.v2i16 r1, r1^.h1, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h0)
            CapEdit::Fix(24, 0x0110c50000000145), // IADD_IMM.i32 r5, r5^, #0x1 (Mesa: IADD_IMM.i32 r4, r4^, #0x1)
            CapEdit::Fix(25, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(27, 0x0091c20000000047), // MOV.i32 r2, r7^ (Mesa: MOV.i32 r2, r5^)
            CapEdit::Fix(28, 0x501fc017ffffecc0), // BRANCHZ.eq.reconverge 0x0, offset:-20 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-15)
        ],
    );
}

/// deqp_loops2_vs_for_uni_nested_sequence: two kept `for` loops in sequence in a kept
/// one (`loops.for_uniform_iterations.nested_sequence_vertex`), the
/// second inner loop's phis the first one's exit pairs: three caps.
#[test]
fn deqp_loops2_vs_for_uni_nested_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_uni_nested_sequence.vert"),
        td!("deqp_loops2_vs_for_uni_nested_sequence.frag"),
        td!("deqp_loops2_vs_for_uni_nested_sequence.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448d02), // ICMP_OR.s32.ge.m1 r4, r2, u6.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u6.w1, 0x0)
            CapEdit::Fix(8, 0x501fc02000001a44), // BRANCHZ.reconverge r4^.h0, offset:26 (Mesa: BRANCHZ.reconverge r3^.h0, offset:20)
            CapEdit::Fix(9, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(10, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(11, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(12, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(14, 0x00f8c10280418c04), // ICMP_OR.s32.ge.m1 r1, r4, u6.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u6.w0, 0x0)
            CapEdit::Fix(16, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(17, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(18, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Fix(19, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(20, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32 r1, r4^)
            CapEdit::Fix(21, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(22, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(23, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(24, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(25, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(26, 0x00f8c10280418b04), // ICMP_OR.s32.ge.m1 r1, r4, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u5.w1, 0x0)
            CapEdit::Fix(28, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(29, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(30, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Fix(31, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(33, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32 r1, r4^)
            CapEdit::Fix(34, 0x501fc017ffffe2c0), // BRANCHZ.eq.reconverge 0x0, offset:-30 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-22)
        ],
    );
}

/// deqp_loops2_vs_for_dyn_nested_sequence: the `one * ui_N` bound twin of
/// [`deqp_loops2_vs_for_uni_nested_sequence_is_mesa_26_2_1_with_the_loop_cap`]
/// (`loops.for_dynamic_iterations.nested_sequence_vertex`): three caps.
#[test]
fn deqp_loops2_vs_for_dyn_nested_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_dyn_nested_sequence.vert"),
        td!("deqp_loops2_vs_for_dyn_nested_sequence.frag"),
        td!("deqp_loops2_vs_for_dyn_nested_sequence.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8d00), // IMUL.i32 r5, r0, u6.w1 (Mesa: IMUL.i32 r4, r0, u6.w1)
            CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(12, 0x00f8c50280464503), // ICMP_OR.s32.ge.m1 r5, r3, r5^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(13, 0x501fc02000001c45), // BRANCHZ.reconverge r5^.h0, offset:28 (Mesa: BRANCHZ.reconverge r4^.h0, offset:22)
            CapEdit::Fix(14, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
            CapEdit::Add(15, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
            CapEdit::Fix(16, 0x0091c70000000042), // MOV.i32 r7, r2^ (Mesa: MOV.i32 r5, r2^)
            CapEdit::Add(18, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
            CapEdit::Add(19, 0x00f8c80480c0c006), // ICMP_OR.s32.lt.m1 r8, r6, 0x0, 0x0
            CapEdit::Fix(20, 0x00f8c20280484205), // ICMP_OR.s32.ge.m1 r2, r5, r2^, r8^ (Mesa: ICMP_OR.s32.ge.m1 r2, r4, r2^, 0x0)
            CapEdit::Fix(22, 0x00a1c20010050107), // MKVEC.v2i16 r2, r7.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r5.h1, r1.h0)
            CapEdit::Fix(23, 0x00a1c10010054741), // MKVEC.v2i16 r1, r1^.h1, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h0)
            CapEdit::Fix(24, 0x0110c50000000145), // IADD_IMM.i32 r5, r5^, #0x1 (Mesa: IADD_IMM.i32 r4, r4^, #0x1)
            CapEdit::Fix(25, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(26, 0x0091c20000000047), // MOV.i32 r2, r7^ (Mesa: MOV.i32 r2, r5^)
            CapEdit::Fix(27, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
            CapEdit::Add(28, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
            CapEdit::Fix(29, 0x0091c70000000042), // MOV.i32 r7, r2^ (Mesa: MOV.i32 r5, r2^)
            CapEdit::Add(31, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
            CapEdit::Add(32, 0x00f8c80480c0c006), // ICMP_OR.s32.lt.m1 r8, r6, 0x0, 0x0
            CapEdit::Fix(33, 0x00f8c20280484205), // ICMP_OR.s32.ge.m1 r2, r5, r2^, r8^ (Mesa: ICMP_OR.s32.ge.m1 r2, r4, r2^, 0x0)
            CapEdit::Fix(35, 0x00a1c20010050107), // MKVEC.v2i16 r2, r7.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r5.h1, r1.h0)
            CapEdit::Fix(36, 0x00a1c10010054741), // MKVEC.v2i16 r1, r1^.h1, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h0)
            CapEdit::Fix(37, 0x0110c50000000145), // IADD_IMM.i32 r5, r5^, #0x1 (Mesa: IADD_IMM.i32 r4, r4^, #0x1)
            CapEdit::Fix(38, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(40, 0x0091c20000000047), // MOV.i32 r2, r7^ (Mesa: MOV.i32 r2, r5^)
            CapEdit::Fix(41, 0x501fc017ffffdfc0), // BRANCHZ.eq.reconverge 0x0, offset:-33 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-25)
        ],
    );
}

/// deqp_loops2_vs_wh_dyn_function_call_inout
/// (`loops.while_dynamic_iterations.function_call_inout_vertex`, LP6): the
/// `while (i++ < one*ui_three)` counter split (nir.rs
/// `vs_split_alu_of_phi`), as
/// [`deqp_vsloop3_wh_uni_function_call_inout_is_mesa_26_2_1_with_the_loop_cap`].
/// On the shader NIR path (feature `mali-shader-nir`, snir/loop_cap.rs)
/// the counter's start is the pre-header's last word, after the split
/// phi's `#0x1`, and takes the `.reconverge`, where the old walks put it
/// before; the rest is Mesa's with the registers moved on, so each path
/// has its own edits.
#[test]
fn deqp_loops2_vs_wh_dyn_function_call_inout_is_mesa_26_2_1_with_the_loop_cap() {
    let edits: &[CapEdit] = if cfg!(mali_snir) {
        &[
            CapEdit::Add(9, 0x5110c500001000c0),  // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Add(13, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(14, 0x00f8c40480c0c005), // ICMP_OR.s32.lt.m1 r4, r5, 0x0, 0x0
            CapEdit::Fix(8, 0x0110c400000001c0), // IADD_IMM.i32 r4, 0x0, #0x1 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x1)
            CapEdit::Fix(10, 0x0091c60000000042), // MOV.i32 r6, r2^ (Mesa: MOV.i32 r5, r2^)
            CapEdit::Fix(11, 0x0091c70000000044), // MOV.i32 r7, r4^ (Mesa: MOV.i32 r6, r4^)
            CapEdit::Fix(15, 0x00f8c20280444243), // ICMP_OR.s32.ge.m1 r2, r3^, r2^, r4^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3^, r2^, 0x0)
            CapEdit::Fix(17, 0x00a1c20010050106), // MKVEC.v2i16 r2, r6.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r5.h1, r1.h0)
            CapEdit::Fix(18, 0x00a1c10010054641), // MKVEC.v2i16 r1, r1^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h0)
            CapEdit::Fix(19, 0x0110c40000000107), // IADD_IMM.i32 r4, r7, #0x1 (Mesa: IADD_IMM.i32 r4, r6, #0x1)
            CapEdit::Fix(20, 0x0091c30000000047), // MOV.i32 r3, r7^ (Mesa: MOV.i32 r3, r6^)
            CapEdit::Fix(21, 0x501fc017fffff4c0), // BRANCHZ.eq.reconverge 0x0, offset:-12 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-10)
            CapEdit::Fix(24, 0x0090c200000b0046), // F16_TO_F32 r2, r6^.h0 (Mesa: F16_TO_F32 r2, r5^.h0)
        ]
    } else {
        &[
            CapEdit::Fix(8, 0x0110c400001000c0), // IADD_IMM.i32 r4, 0x0, #0x1000 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x1)
            CapEdit::Add(9, 0x5110c500000001c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1
            CapEdit::Fix(10, 0x0091c60000000042), // MOV.i32 r6, r2^ (Mesa: MOV.i32 r5, r2^)
            CapEdit::Fix(11, 0x0091c70000000045), // MOV.i32 r7, r5^ (Mesa: MOV.i32 r6, r4^)
            CapEdit::Add(13, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(14, 0x00f8c50480c0c004), // ICMP_OR.s32.lt.m1 r5, r4, 0x0, 0x0
            CapEdit::Fix(15, 0x00f8c20280454243), // ICMP_OR.s32.ge.m1 r2, r3^, r2^, r5^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3^, r2^, 0x0)
            CapEdit::Fix(17, 0x00a1c20010050106), // MKVEC.v2i16 r2, r6.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r5.h1, r1.h0)
            CapEdit::Fix(18, 0x00a1c10010054641), // MKVEC.v2i16 r1, r1^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h0)
            CapEdit::Fix(19, 0x0110c50000000107), // IADD_IMM.i32 r5, r7, #0x1 (Mesa: IADD_IMM.i32 r4, r6, #0x1)
            CapEdit::Fix(20, 0x0091c30000000047), // MOV.i32 r3, r7^ (Mesa: MOV.i32 r3, r6^)
            CapEdit::Fix(21, 0x501fc017fffff4c0), // BRANCHZ.eq.reconverge 0x0, offset:-12 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-10)
            CapEdit::Fix(24, 0x0090c200000b0046), // F16_TO_F32 r2, r6^.h0 (Mesa: F16_TO_F32 r2, r5^.h0)
        ]
    };
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_wh_dyn_function_call_inout.vert"),
        td!("deqp_loops2_vs_wh_dyn_function_call_inout.frag"),
        td!("deqp_loops2_vs_wh_dyn_function_call_inout.expect.json"),
        edits,
    );
}

/// deqp_loops2_vs_do_uni_function_call_inout
/// (`loops.do_while_uniform_iterations.function_call_inout_vertex`, LP6):
/// the `do_while` twin, not split (its continue block is empty); the cap
/// moves the header's and the stores' registers on.
/// On the shader NIR path (feature `mali-shader-nir`, snir/loop_cap.rs)
/// the counter's step and compare stand right before the loop test's
/// compare, after the loop's own `i + 1` it reads, where the old walks
/// put the step before `i + 1`; the rest is Mesa's with the registers
/// moved on, so each path has its own edits.
#[test]
fn deqp_loops2_vs_do_uni_function_call_inout_is_mesa_26_2_1_with_the_loop_cap() {
    let edits: &[CapEdit] = if cfg!(mali_snir) {
        &[
            CapEdit::Add(4, 0x5110c300001000c0),  // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(7, 0x0110c3ffffffff43),  // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c50480c0c003),  // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Fix(5, 0x0091c40000000001), // MOV.i32 r4, r1 (Mesa: MOV.i32 r3, r1)
            CapEdit::Fix(9, 0x00f8c50280458b02), // ICMP_OR.s32.ge.m1 r5, r2, u5.w1, r5^ (Mesa: ICMP_OR.s32.ge.m1 r4, r2, u5.w1, 0x0)
            CapEdit::Fix(10, 0x0090c600100b0001), // F16_TO_F32 r6, r1.h1 (Mesa: F16_TO_F32 r5, r1.h1)
            CapEdit::Fix(12, 0x0090c700100b0000), // F16_TO_F32 r7, r0.h1 (Mesa: F16_TO_F32 r6, r0.h1)
            CapEdit::Fix(13, 0x501fc02000000345), // BRANCHZ.reconverge r5^.h0, offset:3 (Mesa: BRANCHZ.reconverge r4^.h0, offset:3)
            CapEdit::Fix(14, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(15, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(16, 0x501fc017fffff4c0), // BRANCHZ.eq.reconverge 0x0, offset:-12 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-10)
            CapEdit::Fix(18, 0x006147029a000002), // STORE.i32.estream.slot2 @r7, [r2:r3], offset:0 (Mesa: STORE.i32.estream.slot2 @r6, [r2:r3], offset:0)
            CapEdit::Fix(19, 0x0091c40000000088), // MOV.i32 r4, u4.w0 (Mesa: MOV.i32 r6, u4.w0)
            CapEdit::Fix(20, 0x0091c500000000c0), // MOV.i32 r5, 0x0 (Mesa: MOV.i32 r7, 0x0)
            CapEdit::Fix(21, 0x21abc40000070244), // SHADDX.s64.wait2 [r4:r5], [r4^:r5^], [r2:r3], shift:0x0 (Mesa: SHADDX.s64.wait2 [r6:r7], [r6:r7], [r2:r3], shift:0x0)
            CapEdit::Fix(22, 0x006141021a000044), // STORE.i32.estream.slot0 @r1, [r4^:r5^], offset:0 (Mesa: STORE.i32.estream.slot0 @r1, [r6^:r7^], offset:0)
            CapEdit::Fix(26, 0x786146025a000040), // STORE.i32.estream.slot1.end @r6, [r0^:r1^], offset:0 (Mesa: STORE.i32.estream.slot1.end @r5, [r0^:r1^], offset:0)
        ]
    } else {
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000001), // MOV.i32 r4, r1 (Mesa: MOV.i32 r3, r1)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c50280458b02), // ICMP_OR.s32.ge.m1 r5, r2, u5.w1, r5^ (Mesa: ICMP_OR.s32.ge.m1 r4, r2, u5.w1, 0x0)
            CapEdit::Fix(10, 0x0090c600100b0001), // F16_TO_F32 r6, r1.h1 (Mesa: F16_TO_F32 r5, r1.h1)
            CapEdit::Fix(12, 0x0090c700100b0000), // F16_TO_F32 r7, r0.h1 (Mesa: F16_TO_F32 r6, r0.h1)
            CapEdit::Fix(13, 0x501fc02000000345), // BRANCHZ.reconverge r5^.h0, offset:3 (Mesa: BRANCHZ.reconverge r4^.h0, offset:3)
            CapEdit::Fix(14, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(15, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(16, 0x501fc017fffff4c0), // BRANCHZ.eq.reconverge 0x0, offset:-12 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-10)
            CapEdit::Fix(18, 0x006147029a000002), // STORE.i32.estream.slot2 @r7, [r2:r3], offset:0 (Mesa: STORE.i32.estream.slot2 @r6, [r2:r3], offset:0)
            CapEdit::Fix(19, 0x0091c40000000088), // MOV.i32 r4, u4.w0 (Mesa: MOV.i32 r6, u4.w0)
            CapEdit::Fix(20, 0x0091c500000000c0), // MOV.i32 r5, 0x0 (Mesa: MOV.i32 r7, 0x0)
            CapEdit::Fix(21, 0x21abc40000070244), // SHADDX.s64.wait2 [r4:r5], [r4^:r5^], [r2:r3], shift:0x0 (Mesa: SHADDX.s64.wait2 [r6:r7], [r6:r7], [r2:r3], shift:0x0)
            CapEdit::Fix(22, 0x006141021a000044), // STORE.i32.estream.slot0 @r1, [r4^:r5^], offset:0 (Mesa: STORE.i32.estream.slot0 @r1, [r6^:r7^], offset:0)
            CapEdit::Fix(26, 0x786146025a000040), // STORE.i32.estream.slot1.end @r6, [r0^:r1^], offset:0 (Mesa: STORE.i32.estream.slot1.end @r5, [r0^:r1^], offset:0)
        ]
    };
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_do_uni_function_call_inout.vert"),
        td!("deqp_loops2_vs_do_uni_function_call_inout.frag"),
        td!("deqp_loops2_vs_do_uni_function_call_inout.expect.json"),
        edits,
    );
}

/// deqp_loops2_vs_do_uni_basic_highp_float (`loops.do_while_uniform_iterations.basic_highp_float_vertex`):
/// `res` carried as two fp16 pairs and an fp32 counter (`FCMP_OR.f32`, the cap's own
/// `LSHIFT_OR`).
#[test]
fn deqp_loops2_vs_do_uni_basic_highp_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_do_uni_basic_highp_float.vert"),
        td!("deqp_loops2_vs_do_uni_basic_highp_float.frag"),
        td!("deqp_loops2_vs_do_uni_basic_highp_float.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c23d4ccccdc0), // IADD_IMM.i32 r2, 0x0, #0x3D4CCCCD (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x3D4CCCCD)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f4c50280c08c02), // FCMP_OR.f32.ge.m1 r5, r2, u6.w0, 0x0 (Mesa: FCMP_OR.f32.ge.m1 r1, r2, u6.w0, 0x0)
            CapEdit::Add(10, 0x00b4c1011141c045), // LSHIFT_OR.i32 r1, r5^, 0x0.b00, r1^
            CapEdit::Fix(12, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(13, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x0090c100000b0004), // F16_TO_F32 r1, r4.h0 (Mesa: F16_TO_F32 r1, r3.h0)
            CapEdit::Fix(17, 0x0090c200100b0044), // F16_TO_F32 r2, r4^.h1 (Mesa: F16_TO_F32 r2, r3^.h1)
        ],
    );
}

/// deqp_loops2_vs_do_uni_basic_mediump_float (`loops.do_while_uniform_iterations.basic_mediump_float_vertex`):
/// `res` carried as two fp16 pairs and an fp16 counter (one 16-bit phi,
/// `FCMP_OR.v2f16`, the cap's `LSHIFT_OR` of its mask's `.h0`).
#[test]
fn deqp_loops2_vs_do_uni_basic_mediump_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_do_uni_basic_mediump_float.vert"),
        td!("deqp_loops2_vs_do_uni_basic_mediump_float.frag"),
        td!("deqp_loops2_vs_do_uni_basic_mediump_float.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200002a66c0), // IADD_IMM.i32 r2, 0x0, #0x2A66 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x2A66)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f5c50280c08c02), // FCMP_OR.v2f16.ge.m1 r5, r2.h00, u6.w0.h00, 0x0 (Mesa: FCMP_OR.v2f16.ge.m1 r1, r2.h00, u6.w0.h00, 0x0)
            CapEdit::Add(10, 0x00b4c1211141c045), // LSHIFT_OR.i32 r1, r5^.h0, 0x0.b00, r1^
            CapEdit::Fix(12, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(13, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x0090c100000b0004), // F16_TO_F32 r1, r4.h0 (Mesa: F16_TO_F32 r1, r3.h0)
            CapEdit::Fix(17, 0x0090c200100b0044), // F16_TO_F32 r2, r4^.h1 (Mesa: F16_TO_F32 r2, r3^.h1)
        ],
    );
}

/// deqp_loops2_vs_for_dyn_basic_mediump_float (`loops.for_dynamic_iterations.basic_mediump_float_vertex`):
/// `res` carried as two fp16 pairs and an fp16 counter (one 16-bit phi,
/// `FCMP_OR.v2f16`, the cap's `LSHIFT_OR` of its mask's `.h0`); the bound's `one` narrowed before the loop.
#[test]
fn deqp_loops2_vs_for_dyn_basic_mediump_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_dyn_basic_mediump_float.vert"),
        td!("deqp_loops2_vs_for_dyn_basic_mediump_float.frag"),
        td!("deqp_loops2_vs_for_dyn_basic_mediump_float.expect.json"),
        &[
            CapEdit::Fix(5, 0x0110c300002a66c0), // IADD_IMM.i32 r3, 0x0, #0x2A66 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x2A66)
            CapEdit::Add(6, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(7, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(9, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(10, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Add(12, 0x00b4c2211146c042), // LSHIFT_OR.i32 r2, r2^.h0, 0x0.b00, r6^
            CapEdit::Fix(14, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(15, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(17, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(20, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ],
    );
}

/// deqp_loops2_vs_for_uni_basic_lowp_float (`loops.for_uniform_iterations.basic_lowp_float_vertex`):
/// `res` carried as two fp16 pairs and an fp16 counter (one 16-bit phi,
/// `FCMP_OR.v2f16`, the cap's `LSHIFT_OR` of its mask's `.h0`).
#[test]
fn deqp_loops2_vs_for_uni_basic_lowp_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_uni_basic_lowp_float.vert"),
        td!("deqp_loops2_vs_for_uni_basic_lowp_float.frag"),
        td!("deqp_loops2_vs_for_uni_basic_lowp_float.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200002a66c0), // IADD_IMM.i32 r2, 0x0, #0x2A66 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x2A66)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f5c50280c08c02), // FCMP_OR.v2f16.ge.m1 r5, r2.h00, u6.w0.h00, 0x0 (Mesa: FCMP_OR.v2f16.ge.m1 r1, r2.h00, u6.w0.h00, 0x0)
            CapEdit::Add(9, 0x00b4c1211141c045), // LSHIFT_OR.i32 r1, r5^.h0, 0x0.b00, r1^
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(17, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: F16_TO_F32 r2, r3^.h0)
        ],
    );
}

/// deqp_loops2_vs_wh_dyn_basic_highp_float (`loops.while_dynamic_iterations.basic_highp_float_vertex`):
/// `res` carried as two fp16 pairs and an fp32 counter (`FCMP_OR.f32`, the cap's own
/// `LSHIFT_OR`).
#[test]
fn deqp_loops2_vs_wh_dyn_basic_highp_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_wh_dyn_basic_highp_float.vert"),
        td!("deqp_loops2_vs_wh_dyn_basic_highp_float.frag"),
        td!("deqp_loops2_vs_wh_dyn_basic_highp_float.expect.json"),
        &[
            CapEdit::Fix(4, 0x0110c33d4ccccdc0), // IADD_IMM.i32 r3, 0x0, #0x3D4CCCCD (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x3D4CCCCD)
            CapEdit::Add(5, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(6, 0x0891c50000000041), // MOV.i32.wait0 r5, r1^ (Mesa: MOV.i32.wait0 r4, r1^)
            CapEdit::Add(8, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(9, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Add(11, 0x00b4c1011146c041), // LSHIFT_OR.i32 r1, r1^, 0x0.b00, r6^
            CapEdit::Fix(13, 0x00a1c10010050205), // MKVEC.v2i16 r1, r5.h1, r2.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r2.h0)
            CapEdit::Fix(14, 0x00a1c20010054542), // MKVEC.v2i16 r2, r2^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r2, r2^.h1, r4^.h0)
            CapEdit::Fix(16, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(19, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ],
    );
}

/// deqp_loops4_vs_do_uni_basic_lowp_float (`loops.do_while_uniform_iterations.basic_lowp_float_vertex`):
/// `res` carried as two fp16 pairs and an fp16 counter (one 16-bit phi,
/// `FCMP_OR.v2f16`, the cap's `LSHIFT_OR` of its mask's `.h0`).
#[test]
fn deqp_loops4_vs_do_uni_basic_lowp_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops4_vs_do_uni_basic_lowp_float.vert"),
        td!("deqp_loops4_vs_do_uni_basic_lowp_float.frag"),
        td!("deqp_loops4_vs_do_uni_basic_lowp_float.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200002a66c0), // IADD_IMM.i32 r2, 0x0, #0x2A66 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x2A66)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f5c50280c08c02), // FCMP_OR.v2f16.ge.m1 r5, r2.h00, u6.w0.h00, 0x0 (Mesa: FCMP_OR.v2f16.ge.m1 r1, r2.h00, u6.w0.h00, 0x0)
            CapEdit::Add(10, 0x00b4c1211141c045), // LSHIFT_OR.i32 r1, r5^.h0, 0x0.b00, r1^
            CapEdit::Fix(12, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(13, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x0090c100000b0004), // F16_TO_F32 r1, r4.h0 (Mesa: F16_TO_F32 r1, r3.h0)
            CapEdit::Fix(17, 0x0090c200100b0044), // F16_TO_F32 r2, r4^.h1 (Mesa: F16_TO_F32 r2, r3^.h1)
        ],
    );
}

/// deqp_loops4_vs_for_dyn_basic_highp_float (`loops.for_dynamic_iterations.basic_highp_float_vertex`):
/// `res` carried as two fp16 pairs and an fp32 counter (`FCMP_OR.f32`, the cap's own
/// `LSHIFT_OR`).
#[test]
fn deqp_loops4_vs_for_dyn_basic_highp_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops4_vs_for_dyn_basic_highp_float.vert"),
        td!("deqp_loops4_vs_for_dyn_basic_highp_float.frag"),
        td!("deqp_loops4_vs_for_dyn_basic_highp_float.expect.json"),
        &[
            CapEdit::Fix(4, 0x0110c33d4ccccdc0), // IADD_IMM.i32 r3, 0x0, #0x3D4CCCCD (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x3D4CCCCD)
            CapEdit::Add(5, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(6, 0x0891c50000000041), // MOV.i32.wait0 r5, r1^ (Mesa: MOV.i32.wait0 r4, r1^)
            CapEdit::Add(8, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(9, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Add(11, 0x00b4c1011146c041), // LSHIFT_OR.i32 r1, r1^, 0x0.b00, r6^
            CapEdit::Fix(13, 0x00a1c10010050205), // MKVEC.v2i16 r1, r5.h1, r2.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r2.h0)
            CapEdit::Fix(14, 0x00a1c20010054542), // MKVEC.v2i16 r2, r2^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r2, r2^.h1, r4^.h0)
            CapEdit::Fix(16, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(19, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ],
    );
}

/// deqp_loops4_vs_for_dyn_basic_lowp_float (`loops.for_dynamic_iterations.basic_lowp_float_vertex`):
/// `res` carried as two fp16 pairs and an fp16 counter (one 16-bit phi,
/// `FCMP_OR.v2f16`, the cap's `LSHIFT_OR` of its mask's `.h0`); the bound's `one` narrowed before the loop.
#[test]
fn deqp_loops4_vs_for_dyn_basic_lowp_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops4_vs_for_dyn_basic_lowp_float.vert"),
        td!("deqp_loops4_vs_for_dyn_basic_lowp_float.frag"),
        td!("deqp_loops4_vs_for_dyn_basic_lowp_float.expect.json"),
        &[
            CapEdit::Fix(5, 0x0110c300002a66c0), // IADD_IMM.i32 r3, 0x0, #0x2A66 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x2A66)
            CapEdit::Add(6, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(7, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(9, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(10, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Add(12, 0x00b4c2211146c042), // LSHIFT_OR.i32 r2, r2^.h0, 0x0.b00, r6^
            CapEdit::Fix(14, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(15, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(17, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(20, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ],
    );
}

/// deqp_loops4_vs_for_uni_basic_mediump_float (`loops.for_uniform_iterations.basic_mediump_float_vertex`):
/// `res` carried as two fp16 pairs and an fp16 counter (one 16-bit phi,
/// `FCMP_OR.v2f16`, the cap's `LSHIFT_OR` of its mask's `.h0`).
#[test]
fn deqp_loops4_vs_for_uni_basic_mediump_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops4_vs_for_uni_basic_mediump_float.vert"),
        td!("deqp_loops4_vs_for_uni_basic_mediump_float.frag"),
        td!("deqp_loops4_vs_for_uni_basic_mediump_float.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200002a66c0), // IADD_IMM.i32 r2, 0x0, #0x2A66 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x2A66)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f5c50280c08c02), // FCMP_OR.v2f16.ge.m1 r5, r2.h00, u6.w0.h00, 0x0 (Mesa: FCMP_OR.v2f16.ge.m1 r1, r2.h00, u6.w0.h00, 0x0)
            CapEdit::Add(9, 0x00b4c1211141c045), // LSHIFT_OR.i32 r1, r5^.h0, 0x0.b00, r1^
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(17, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: F16_TO_F32 r2, r3^.h0)
        ],
    );
}

/// deqp_loops4_vs_wh_dyn_basic_lowp_float (`loops.while_dynamic_iterations.basic_lowp_float_vertex`):
/// `res` carried as two fp16 pairs and an fp16 counter (one 16-bit phi,
/// `FCMP_OR.v2f16`, the cap's `LSHIFT_OR` of its mask's `.h0`); the bound's `one` narrowed before the loop.
#[test]
fn deqp_loops4_vs_wh_dyn_basic_lowp_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops4_vs_wh_dyn_basic_lowp_float.vert"),
        td!("deqp_loops4_vs_wh_dyn_basic_lowp_float.frag"),
        td!("deqp_loops4_vs_wh_dyn_basic_lowp_float.expect.json"),
        &[
            CapEdit::Fix(5, 0x0110c300002a66c0), // IADD_IMM.i32 r3, 0x0, #0x2A66 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x2A66)
            CapEdit::Add(6, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(7, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(9, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(10, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Add(12, 0x00b4c2211146c042), // LSHIFT_OR.i32 r2, r2^.h0, 0x0.b00, r6^
            CapEdit::Fix(14, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(15, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(17, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(20, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ],
    );
}

/// deqp_loops4_vs_wh_dyn_basic_mediump_float (`loops.while_dynamic_iterations.basic_mediump_float_vertex`):
/// `res` carried as two fp16 pairs and an fp16 counter (one 16-bit phi,
/// `FCMP_OR.v2f16`, the cap's `LSHIFT_OR` of its mask's `.h0`); the bound's `one` narrowed before the loop.
#[test]
fn deqp_loops4_vs_wh_dyn_basic_mediump_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops4_vs_wh_dyn_basic_mediump_float.vert"),
        td!("deqp_loops4_vs_wh_dyn_basic_mediump_float.frag"),
        td!("deqp_loops4_vs_wh_dyn_basic_mediump_float.expect.json"),
        &[
            CapEdit::Fix(5, 0x0110c300002a66c0), // IADD_IMM.i32 r3, 0x0, #0x2A66 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x2A66)
            CapEdit::Add(6, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(7, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(9, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(10, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Add(12, 0x00b4c2211146c042), // LSHIFT_OR.i32 r2, r2^.h0, 0x0.b00, r6^
            CapEdit::Fix(14, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(15, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(17, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(20, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ],
    );
}

/// deqp_loops4_vs_wh_uni_basic_highp_float (`loops.while_uniform_iterations.basic_highp_float_vertex`):
/// `res` carried as two fp16 pairs and an fp32 counter (`FCMP_OR.f32`, the cap's own
/// `LSHIFT_OR`).
#[test]
fn deqp_loops4_vs_wh_uni_basic_highp_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops4_vs_wh_uni_basic_highp_float.vert"),
        td!("deqp_loops4_vs_wh_uni_basic_highp_float.frag"),
        td!("deqp_loops4_vs_wh_uni_basic_highp_float.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c23d4ccccdc0), // IADD_IMM.i32 r2, 0x0, #0x3D4CCCCD (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x3D4CCCCD)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f4c50280c08c02), // FCMP_OR.f32.ge.m1 r5, r2, u6.w0, 0x0 (Mesa: FCMP_OR.f32.ge.m1 r1, r2, u6.w0, 0x0)
            CapEdit::Add(9, 0x00b4c1011141c045), // LSHIFT_OR.i32 r1, r5^, 0x0.b00, r1^
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(17, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: F16_TO_F32 r2, r3^.h0)
        ],
    );
}

/// deqp_loops4_vs_wh_uni_basic_lowp_float (`loops.while_uniform_iterations.basic_lowp_float_vertex`):
/// `res` carried as two fp16 pairs and an fp16 counter (one 16-bit phi,
/// `FCMP_OR.v2f16`, the cap's `LSHIFT_OR` of its mask's `.h0`).
#[test]
fn deqp_loops4_vs_wh_uni_basic_lowp_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops4_vs_wh_uni_basic_lowp_float.vert"),
        td!("deqp_loops4_vs_wh_uni_basic_lowp_float.frag"),
        td!("deqp_loops4_vs_wh_uni_basic_lowp_float.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200002a66c0), // IADD_IMM.i32 r2, 0x0, #0x2A66 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x2A66)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f5c50280c08c02), // FCMP_OR.v2f16.ge.m1 r5, r2.h00, u6.w0.h00, 0x0 (Mesa: FCMP_OR.v2f16.ge.m1 r1, r2.h00, u6.w0.h00, 0x0)
            CapEdit::Add(9, 0x00b4c1211141c045), // LSHIFT_OR.i32 r1, r5^.h0, 0x0.b00, r1^
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(17, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: F16_TO_F32 r2, r3^.h0)
        ],
    );
}

/// deqp_loops4_vs_wh_uni_basic_mediump_float (`loops.while_uniform_iterations.basic_mediump_float_vertex`):
/// `res` carried as two fp16 pairs and an fp16 counter (one 16-bit phi,
/// `FCMP_OR.v2f16`, the cap's `LSHIFT_OR` of its mask's `.h0`).
#[test]
fn deqp_loops4_vs_wh_uni_basic_mediump_float_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops4_vs_wh_uni_basic_mediump_float.vert"),
        td!("deqp_loops4_vs_wh_uni_basic_mediump_float.frag"),
        td!("deqp_loops4_vs_wh_uni_basic_mediump_float.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200002a66c0), // IADD_IMM.i32 r2, 0x0, #0x2A66 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x2A66)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f5c50280c08c02), // FCMP_OR.v2f16.ge.m1 r5, r2.h00, u6.w0.h00, 0x0 (Mesa: FCMP_OR.v2f16.ge.m1 r1, r2.h00, u6.w0.h00, 0x0)
            CapEdit::Add(9, 0x00b4c1211141c045), // LSHIFT_OR.i32 r1, r5^.h0, 0x0.b00, r1^
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(17, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: F16_TO_F32 r2, r3^.h0)
        ],
    );
}

/// The edits of a 101-pass counted vertex loop Mesa keeps as a do-while
/// (`max_unroll_iterations` 32): the cap's start is the loop's own count of
/// head entries (`#0x66`), the rest the do-while's of
/// [`deqp_loops_vs_dowhile_uni_is_mesa_26_2_1_with_the_loop_cap`].
const VS_CON_101_EDITS: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(4, 0x5110c300000066c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x66
    CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
    CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(8, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
    CapEdit::Fix(9, 0x00f8c10280418b02), // ICMP_OR.s32.ge.m1 r1, r2, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u5.w1, 0x0)
    CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
    CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
    CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Fix(15, 0x0090c100000b0004), // F16_TO_F32 r1, r4.h0 (Mesa: F16_TO_F32 r1, r3.h0)
    CapEdit::Fix(16, 0x0090c200100b0044), // F16_TO_F32 r2, r4^.h1 (Mesa: F16_TO_F32 r2, r3^.h1)
];

/// deqp_loops2_vs_do_con_101_iterations (`do res = res.yzwx; while (++i <
/// 101);`): kept past the unroll limit, the bound 101 a pushed word
/// (`ICMP_OR.s32.ge.m1 r1, r2, u5.w1`).
#[test]
fn deqp_loops2_vs_do_con_101_iterations_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_do_con_101_iterations.vert"),
        td!("deqp_loops2_vs_do_con_101_iterations.frag"),
        td!("deqp_loops2_vs_do_con_101_iterations.expect.json"),
        VS_CON_101_EDITS,
    );
}

/// The `vs_for_constant` shape's own pair (`deqp_shapes/loops_vs_for_constant`,
/// `loops.for_constant_iterations.101_iterations_vertex`: `for (mediump int
/// i = 0; i < 101; i++) res = res.yzwx;`): Mesa rotates it into the do-while
/// of [`deqp_loops2_vs_do_con_101_iterations_is_mesa_26_2_1_with_the_loop_cap`]
/// (nir.rs `walk`, the kept counted loop's rotation), whose expect.json
/// a Mesa 26.2.1 drm-shim draw of this pair (`tools/mali/deqp_ref.sh
/// --instrument shim`, spike-vsloop-rest) equals in every region's words,
/// FAU and facts; so the reference is that one.
#[test]
fn deqp_shapes_loops_vs_for_constant_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_shapes/loops_vs_for_constant.vert"),
        td!("deqp_shapes/loops_vs_for_constant.frag"),
        td!("deqp_loops2_vs_do_con_101_iterations.expect.json"),
        VS_CON_101_EDITS,
    );
}

/// deqp_loops_vs_dowhile_uni (`do { res = res.yzwx; ndx++; } while (ndx <
/// ui_three);`): Mesa's do-while, the step and the test first in the
/// header, the body's two `MKVEC.v2i16` after the `BRANCHZ` to the exit,
/// and the exit's stores the phis' halves rotated (`F16_TO_F32 r0, r0^.h1`,
/// `r1, r3.h0`, `r2, r3^.h1`): no `vec2` reaches it.
#[test]
fn deqp_loops_vs_dowhile_uni_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops_vs_dowhile_uni.vert"),
        td!("deqp_loops_vs_dowhile_uni.frag"),
        td!("deqp_loops_vs_dowhile_uni.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c10280418b02), // ICMP_OR.s32.ge.m1 r1, r2, u5.w1, r1^ (Mesa: .., 0x0)
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: r3.h1)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: offset:-7)
            CapEdit::Fix(15, 0x0090c100000b0004), // F16_TO_F32 r1, r4.h0 (Mesa: r3.h0)
            CapEdit::Fix(16, 0x0090c200100b0044), // F16_TO_F32 r2, r4^.h1 (Mesa: r3^.h1)
        ],
    );
}

/* ---- kept vertex loops with jumps (plan #402 lower-vsloop2) ------------ */

// The vertex loops Mesa keeps whose body holds a `break` or a `continue`
// (nir.rs `Kj`, docs/notes/mali-deqp-vsloop2.md section 5): one exit test,
// the guarded statements `MUX.v2i16` selects. Each is Mesa's varying
// program with the kept-loop cap's words ([`CapEdit`]); the scheduler
// places Mesa's instructions as if the cap were not there (sched.rs
// `schedule_capped`), so every `Fix` below is a register the counter moved,
// a branch offset over its words, or the two latch `MKVEC.v2i16` the
// allocator orders by those registers.

/// deqp_loops2_vs_do_dyn_conditional_continue (`loops.do_while_dynamic_iterations.conditional_continue_vertex`): 37 words, Mesa's 34 and the cap's 3.
/// On the shader NIR path (feature `mali-shader-nir`, snir/loop_cap.rs)
/// the words are Mesa's with the counter's three, every register from
/// the counter's on moved one up; the old walks also reuse the selects'
/// register and swap the latch's two `MKVEC.v2i16` (their edits), which
/// Mesa does not, so each path has its own edits.
#[test]
fn deqp_loops2_vs_do_dyn_conditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    let edits: &[CapEdit] = if cfg!(mali_snir) {
        &[
            CapEdit::Add(8, 0x5110c400001000c0),  // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Add(13, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(14, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Fix(9, 0x00a0c500000a8b00), // IMUL.i32 r5, r0, u5.w1 (Mesa: IMUL.i32 r4, r0, u5.w1)
            CapEdit::Fix(10, 0x00f0c50080c04503), // ICMP_OR.u32.eq.m1 r5, r3, r5^, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(12, 0x00a0c600000a8c00), // IMUL.i32 r6, r0, u6.w0 (Mesa: IMUL.i32 r5, r0, u6.w0)
            CapEdit::Fix(15, 0x00f8c60280474603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, r7^ (Mesa: ICMP_OR.s32.ge.m1 r5, r3, r5^, 0x0)
            CapEdit::Fix(16, 0x00b9c7010c050201), // MUX.v2i16 r7, r1.h00, r2.h11, r5.h00 (Mesa: MUX.v2i16 r6, r1.h00, r2.h11, r4.h00)
            CapEdit::Fix(17, 0x00b9c80130050202), // MUX.v2i16 r8, r2.h11, r2.h00, r5.h00 (Mesa: MUX.v2i16 r7, r2.h11, r2.h00, r4.h00)
            CapEdit::Fix(18, 0x00b9c9010c050142), // MUX.v2i16 r9, r2^.h00, r1.h11, r5.h00 (Mesa: MUX.v2i16 r8, r2^.h00, r1.h11, r4.h00)
            CapEdit::Fix(19, 0x00b9c10130454141), // MUX.v2i16 r1, r1^.h11, r1^.h00, r5^.h00 (Mesa: MUX.v2i16 r1, r1^.h11, r1^.h00, r4^.h00)
            CapEdit::Fix(20, 0x501fc02000000346), // BRANCHZ.reconverge r6^.h0, offset:3 (Mesa: BRANCHZ.reconverge r5^.h0, offset:3)
            CapEdit::Fix(21, 0x00a1c20000054748), // MKVEC.v2i16 r2, r8^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r2, r7^.h0, r6^.h0)
            CapEdit::Fix(22, 0x00a1c10000054941), // MKVEC.v2i16 r1, r1^.h0, r9^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r8^.h0)
            CapEdit::Fix(23, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
            CapEdit::Fix(25, 0x0090c100000b0049), // F16_TO_F32 r1, r9^.h0 (Mesa: F16_TO_F32 r1, r8^.h0)
            CapEdit::Fix(26, 0x0090c200000b0048), // F16_TO_F32 r2, r8^.h0 (Mesa: F16_TO_F32 r2, r7^.h0)
        ]
    } else {
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8b00), // IMUL.i32 r5, r0, u5.w1 (Mesa: IMUL.i32 r4, r0, u5.w1)
            CapEdit::Fix(10, 0x00f0c50080c04503), // ICMP_OR.u32.eq.m1 r5, r3, r5^, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(12, 0x00a0c600000a8c00), // IMUL.i32 r6, r0, u6.w0 (Mesa: IMUL.i32 r5, r0, u6.w0)
            CapEdit::Add(13, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(14, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            CapEdit::Fix(15, 0x00f8c60280474603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, r7^ (Mesa: ICMP_OR.s32.ge.m1 r5, r3, r5^, 0x0)
            CapEdit::Fix(16, 0x00b9c7010c050201), // MUX.v2i16 r7, r1.h00, r2.h11, r5.h00 (Mesa: MUX.v2i16 r6, r1.h00, r2.h11, r4.h00)
            CapEdit::Fix(17, 0x00b9c80130050202), // MUX.v2i16 r8, r2.h11, r2.h00, r5.h00 (Mesa: MUX.v2i16 r7, r2.h11, r2.h00, r4.h00)
            CapEdit::Fix(18, 0x00b9c2010c050142), // MUX.v2i16 r2, r2^.h00, r1.h11, r5.h00 (Mesa: MUX.v2i16 r8, r2^.h00, r1.h11, r4.h00)
            CapEdit::Fix(19, 0x00b9c10130454141), // MUX.v2i16 r1, r1^.h11, r1^.h00, r5^.h00 (Mesa: MUX.v2i16 r1, r1^.h11, r1^.h00, r4^.h00)
            CapEdit::Fix(20, 0x501fc02000000346), // BRANCHZ.reconverge r6^.h0, offset:3 (Mesa: BRANCHZ.reconverge r5^.h0, offset:3)
            CapEdit::Fix(21, 0x00a1c10000054241), // MKVEC.v2i16 r1, r1^.h0, r2^.h0 (Mesa: MKVEC.v2i16 r2, r7^.h0, r6^.h0)
            CapEdit::Fix(22, 0x00a1c20000054748), // MKVEC.v2i16 r2, r8^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r8^.h0)
            CapEdit::Fix(23, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
            CapEdit::Fix(25, 0x0090c100000b0042), // F16_TO_F32 r1, r2^.h0 (Mesa: F16_TO_F32 r1, r8^.h0)
            CapEdit::Fix(26, 0x0090c200000b0048), // F16_TO_F32 r2, r8^.h0 (Mesa: F16_TO_F32 r2, r7^.h0)
        ]
    };
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_do_dyn_conditional_continue.vert"),
        td!("deqp_loops2_vs_do_dyn_conditional_continue.frag"),
        td!("deqp_loops2_vs_do_dyn_conditional_continue.expect.json"),
        edits,
    );
}

/// deqp_loops2_vs_do_uni_conditional_continue (`loops.do_while_uniform_iterations.conditional_continue_vertex`): 31 words, Mesa's 28 and the cap's 3.
/// On the shader NIR path (feature `mali-shader-nir`, snir/loop_cap.rs)
/// the words are Mesa's with the counter's three, every register from
/// the counter's on moved one up; the old walks also reuse the selects'
/// register and swap the latch's two `MKVEC.v2i16` (their edits), which
/// Mesa does not, so each path has its own edits.
#[test]
fn deqp_loops2_vs_do_uni_conditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    let edits: &[CapEdit] = if cfg!(mali_snir) {
        &[
            CapEdit::Add(4, 0x5110c300001000c0),  // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(11, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Fix(5, 0x00f0c40080c08b02), // ICMP_OR.u32.eq.m1 r4, r2, u5.w1, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r3, r2, u5.w1, 0x0)
            CapEdit::Fix(6, 0x00b9c5010c040100), // MUX.v2i16 r5, r0.h00, r1.h11, r4.h00 (Mesa: MUX.v2i16 r4, r0.h00, r1.h11, r3.h00)
            CapEdit::Fix(7, 0x00b9c60130040101), // MUX.v2i16 r6, r1.h11, r1.h00, r4.h00 (Mesa: MUX.v2i16 r5, r1.h11, r1.h00, r3.h00)
            CapEdit::Fix(8, 0x00b9c7010c040041), // MUX.v2i16 r7, r1^.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r6, r1^.h00, r0.h11, r3.h00)
            CapEdit::Fix(9, 0x00b9c00130444040), // MUX.v2i16 r0, r0^.h11, r0^.h00, r4^.h00 (Mesa: MUX.v2i16 r0, r0^.h11, r0^.h00, r3^.h00)
            CapEdit::Fix(13, 0x00f8c10280418c02), // ICMP_OR.s32.ge.m1 r1, r2, u6.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u6.w0, 0x0)
            CapEdit::Fix(15, 0x00a1c10000054546), // MKVEC.v2i16 r1, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r1, r5^.h0, r4^.h0)
            CapEdit::Fix(16, 0x00a1c00000054740), // MKVEC.v2i16 r0, r0^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h0, r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
            CapEdit::Fix(19, 0x0090c100000b0047), // F16_TO_F32 r1, r7^.h0 (Mesa: F16_TO_F32 r1, r6^.h0)
            CapEdit::Fix(20, 0x0090c200000b0046), // F16_TO_F32 r2, r6^.h0 (Mesa: F16_TO_F32 r2, r5^.h0)
        ]
    } else {
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x00f0c40080c08b02), // ICMP_OR.u32.eq.m1 r4, r2, u5.w1, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r3, r2, u5.w1, 0x0)
            CapEdit::Fix(6, 0x00b9c5010c040100), // MUX.v2i16 r5, r0.h00, r1.h11, r4.h00 (Mesa: MUX.v2i16 r4, r0.h00, r1.h11, r3.h00)
            CapEdit::Fix(7, 0x00b9c60130040101), // MUX.v2i16 r6, r1.h11, r1.h00, r4.h00 (Mesa: MUX.v2i16 r5, r1.h11, r1.h00, r3.h00)
            CapEdit::Fix(8, 0x00b9c1010c040041), // MUX.v2i16 r1, r1^.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r6, r1^.h00, r0.h11, r3.h00)
            CapEdit::Fix(9, 0x00b9c00130444040), // MUX.v2i16 r0, r0^.h11, r0^.h00, r4^.h00 (Mesa: MUX.v2i16 r0, r0^.h11, r0^.h00, r3^.h00)
            CapEdit::Add(11, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c40280448c02), // ICMP_OR.s32.ge.m1 r4, r2, u6.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u6.w0, 0x0)
            CapEdit::Fix(14, 0x501fc02000000344), // BRANCHZ.reconverge r4^.h0, offset:3 (Mesa: BRANCHZ.reconverge r1^.h0, offset:3)
            CapEdit::Fix(15, 0x00a1c00000054140), // MKVEC.v2i16 r0, r0^.h0, r1^.h0 (Mesa: MKVEC.v2i16 r1, r5^.h0, r4^.h0)
            CapEdit::Fix(16, 0x00a1c10000054546), // MKVEC.v2i16 r1, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h0, r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
            CapEdit::Fix(19, 0x0090c100000b0041), // F16_TO_F32 r1, r1^.h0 (Mesa: F16_TO_F32 r1, r6^.h0)
            CapEdit::Fix(20, 0x0090c200000b0046), // F16_TO_F32 r2, r6^.h0 (Mesa: F16_TO_F32 r2, r5^.h0)
        ]
    };
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_do_uni_conditional_continue.vert"),
        td!("deqp_loops2_vs_do_uni_conditional_continue.frag"),
        td!("deqp_loops2_vs_do_uni_conditional_continue.expect.json"),
        edits,
    );
}

/// deqp_loops2_vs_do_uni_infinite_with_conditional_break (`loops.do_while_uniform_iterations.infinite_with_conditional_break_vertex`): 28 words, Mesa's 24 and the cap's 4.
#[test]
fn deqp_loops2_vs_do_uni_infinite_with_conditional_break_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_do_uni_infinite_with_conditional_break.vert"),
        td!("deqp_loops2_vs_do_uni_infinite_with_conditional_break.frag"),
        td!("deqp_loops2_vs_do_uni_infinite_with_conditional_break.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f0c50080c08b02), // ICMP_OR.u32.eq.m1 r5, r2, u5.w1, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r1, r2, u5.w1, 0x0)
            CapEdit::Add(9, 0x00b4c1011141c045), // LSHIFT_OR.i32 r1, r5^, 0x0.b00, r1^
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x0090c100000b0004), // F16_TO_F32 r1, r4.h0 (Mesa: F16_TO_F32 r1, r3.h0)
            CapEdit::Fix(17, 0x0090c200100b0044), // F16_TO_F32 r2, r4^.h1 (Mesa: F16_TO_F32 r2, r3^.h1)
        ],
    );
}

/// deqp_loops2_vs_do_uni_unconditional_continue (`loops.do_while_uniform_iterations.unconditional_continue_vertex`): 27 words, Mesa's 24 and the cap's 3.
#[test]
fn deqp_loops2_vs_do_uni_unconditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_do_uni_unconditional_continue.vert"),
        td!("deqp_loops2_vs_do_uni_unconditional_continue.frag"),
        td!("deqp_loops2_vs_do_uni_unconditional_continue.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c10280418b02), // ICMP_OR.s32.ge.m1 r1, r2, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u5.w1, 0x0)
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(15, 0x0090c100000b0004), // F16_TO_F32 r1, r4.h0 (Mesa: F16_TO_F32 r1, r3.h0)
            CapEdit::Fix(16, 0x0090c200100b0044), // F16_TO_F32 r2, r4^.h1 (Mesa: F16_TO_F32 r2, r3^.h1)
        ],
    );
}

/// deqp_loops2_vs_for_dyn_conditional_break (`loops.for_dynamic_iterations.conditional_break_vertex`): 35 words, Mesa's 32 and the cap's 3.
#[test]
fn deqp_loops2_vs_for_dyn_conditional_break_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_dyn_conditional_break.vert"),
        td!("deqp_loops2_vs_for_dyn_conditional_break.frag"),
        td!("deqp_loops2_vs_for_dyn_conditional_break.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Fix(11, 0x00a0c600000a8b00), // IMUL.i32 r6, r0, u5.w1 (Mesa: IMUL.i32 r5, r0, u5.w1)
            CapEdit::Add(12, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            CapEdit::Fix(14, 0x00f8c20280474203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r7^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
            CapEdit::Fix(15, 0x00f0c60080c04603), // ICMP_OR.u32.eq.m1 r6, r3, r6^, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r5, r3, r5^, 0x0)
            CapEdit::Fix(16, 0x00b4c2011142c046), // LSHIFT_OR.i32 r2, r6^, 0x0.b00, r2^ (Mesa: LSHIFT_OR.i32 r2, r5^, 0x0.b00, r2^)
            CapEdit::Fix(18, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(19, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(21, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
            CapEdit::Fix(24, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ],
    );
}

/// deqp_loops2_vs_for_dyn_infinite_with_conditional_break (`loops.for_dynamic_iterations.infinite_with_conditional_break_vertex`): 33 words, Mesa's 29 and the cap's 4.
#[test]
fn deqp_loops2_vs_for_dyn_infinite_with_conditional_break_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_dyn_infinite_with_conditional_break.vert"),
        td!("deqp_loops2_vs_for_dyn_infinite_with_conditional_break.frag"),
        td!("deqp_loops2_vs_for_dyn_infinite_with_conditional_break.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Add(14, 0x00b4c2011146c042), // LSHIFT_OR.i32 r2, r2^, 0x0.b00, r6^
            CapEdit::Fix(16, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(17, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(19, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(21, 0x0090c100000b0005), // F16_TO_F32 r1, r5.h0 (Mesa: F16_TO_F32 r1, r4.h0)
            CapEdit::Fix(22, 0x0090c200100b0045), // F16_TO_F32 r2, r5^.h1 (Mesa: F16_TO_F32 r2, r4^.h1)
        ],
    );
}

/// deqp_loops2_vs_for_uni_conditional_break (`loops.for_uniform_iterations.conditional_break_vertex`): 29 words, Mesa's 26 and the cap's 3.
#[test]
fn deqp_loops2_vs_for_uni_conditional_break_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_uni_conditional_break.vert"),
        td!("deqp_loops2_vs_for_uni_conditional_break.frag"),
        td!("deqp_loops2_vs_for_uni_conditional_break.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418c02), // ICMP_OR.s32.ge.m1 r1, r2, u6.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u6.w0, 0x0)
            CapEdit::Fix(9, 0x00f0c50080c08b02), // ICMP_OR.u32.eq.m1 r5, r2, u5.w1, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r4, r2, u5.w1, 0x0)
            CapEdit::Fix(10, 0x00b4c1011141c045), // LSHIFT_OR.i32 r1, r5^, 0x0.b00, r1^ (Mesa: LSHIFT_OR.i32 r1, r4^, 0x0.b00, r1^)
            CapEdit::Fix(12, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(13, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(15, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-9)
            CapEdit::Fix(18, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: F16_TO_F32 r2, r3^.h0)
        ],
    );
}

/// deqp_loops2_vs_for_uni_conditional_continue (`loops.for_uniform_iterations.conditional_continue_vertex`): 31 words, Mesa's 28 and the cap's 3.
#[test]
fn deqp_loops2_vs_for_uni_conditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_uni_conditional_continue.vert"),
        td!("deqp_loops2_vs_for_uni_conditional_continue.frag"),
        td!("deqp_loops2_vs_for_uni_conditional_continue.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448c02), // ICMP_OR.s32.ge.m1 r4, r2, u6.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u6.w0, 0x0)
            CapEdit::Fix(8, 0x501fc02000000944), // BRANCHZ.reconverge r4^.h0, offset:9 (Mesa: BRANCHZ.reconverge r3^.h0, offset:9)
            CapEdit::Fix(9, 0x00f0c40080c08b02), // ICMP_OR.u32.eq.m1 r4, r2, u5.w1, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r3, r2, u5.w1, 0x0)
            CapEdit::Fix(10, 0x00b9c5010c040001), // MUX.v2i16 r5, r1.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r4, r1.h00, r0.h11, r3.h00)
            CapEdit::Fix(11, 0x00b9c60130040000), // MUX.v2i16 r6, r0.h11, r0.h00, r4.h00 (Mesa: MUX.v2i16 r5, r0.h11, r0.h00, r3.h00)
            CapEdit::Fix(12, 0x00b9c7010c040140), // MUX.v2i16 r7, r0^.h00, r1.h11, r4.h00 (Mesa: MUX.v2i16 r6, r0^.h00, r1.h11, r3.h00)
            CapEdit::Fix(13, 0x00b9c10130444141), // MUX.v2i16 r1, r1^.h11, r1^.h00, r4^.h00 (Mesa: MUX.v2i16 r1, r1^.h11, r1^.h00, r3^.h00)
            CapEdit::Fix(14, 0x00a1c00000054546), // MKVEC.v2i16 r0, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r0, r5^.h0, r4^.h0)
            CapEdit::Fix(15, 0x00a1c10000054741), // MKVEC.v2i16 r1, r1^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
        ],
    );
}

/// deqp_loops2_vs_for_uni_double_continue (`loops.for_uniform_iterations.double_continue_vertex`): 31 words, Mesa's 28 and the cap's 3.
#[test]
fn deqp_loops2_vs_for_uni_double_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_uni_double_continue.vert"),
        td!("deqp_loops2_vs_for_uni_double_continue.frag"),
        td!("deqp_loops2_vs_for_uni_double_continue.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448c02), // ICMP_OR.s32.ge.m1 r4, r2, u6.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u6.w0, 0x0)
            CapEdit::Fix(8, 0x501fc02000000944), // BRANCHZ.reconverge r4^.h0, offset:9 (Mesa: BRANCHZ.reconverge r3^.h0, offset:9)
            CapEdit::Fix(9, 0x00f0c40080c08b02), // ICMP_OR.u32.eq.m1 r4, r2, u5.w1, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r3, r2, u5.w1, 0x0)
            CapEdit::Fix(10, 0x00b9c5010c040001), // MUX.v2i16 r5, r1.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r4, r1.h00, r0.h11, r3.h00)
            CapEdit::Fix(11, 0x00b9c60130040000), // MUX.v2i16 r6, r0.h11, r0.h00, r4.h00 (Mesa: MUX.v2i16 r5, r0.h11, r0.h00, r3.h00)
            CapEdit::Fix(12, 0x00b9c7010c040140), // MUX.v2i16 r7, r0^.h00, r1.h11, r4.h00 (Mesa: MUX.v2i16 r6, r0^.h00, r1.h11, r3.h00)
            CapEdit::Fix(13, 0x00b9c10130444141), // MUX.v2i16 r1, r1^.h11, r1^.h00, r4^.h00 (Mesa: MUX.v2i16 r1, r1^.h11, r1^.h00, r3^.h00)
            CapEdit::Fix(14, 0x00a1c00000054546), // MKVEC.v2i16 r0, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r0, r5^.h0, r4^.h0)
            CapEdit::Fix(15, 0x00a1c10000054741), // MKVEC.v2i16 r1, r1^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
        ],
    );
}

/// deqp_loops2_vs_for_uni_mixed_break_continue (`loops.for_uniform_iterations.mixed_break_continue_vertex`): 33 words, Mesa's 30 and the cap's 3.
#[test]
fn deqp_loops2_vs_for_uni_mixed_break_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_uni_mixed_break_continue.vert"),
        td!("deqp_loops2_vs_for_uni_mixed_break_continue.frag"),
        td!("deqp_loops2_vs_for_uni_mixed_break_continue.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x00f0c40380c0c002), // ICMP_OR.u32.ne.m1 r4, r2, 0x0, 0x0 (Mesa: ICMP_OR.u32.ne.m1 r3, r2, 0x0, 0x0)
            CapEdit::Fix(6, 0x00f0c5009d04c802), // ICMP_AND.u32.eq.m1 r5, r2, 0x3020100.b3, r4 (Mesa: ICMP_AND.u32.eq.m1 r4, r2, 0x3020100.b3, r3)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c60480c0c003), // ICMP_OR.s32.lt.m1 r6, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c60280468b02), // ICMP_OR.s32.ge.m1 r6, r2, u5.w1, r6^ (Mesa: ICMP_OR.s32.ge.m1 r5, r2, u5.w1, 0x0)
            CapEdit::Fix(10, 0x00b4c5011146c045), // LSHIFT_OR.i32 r5, r5^, 0x0.b00, r6^ (Mesa: LSHIFT_OR.i32 r4, r4^, 0x0.b00, r5^)
            CapEdit::Fix(11, 0x501fc02000000845), // BRANCHZ.reconverge r5^.h0, offset:8 (Mesa: BRANCHZ.reconverge r4^.h0, offset:8)
            CapEdit::Fix(12, 0x00b9c50130040100), // MUX.v2i16 r5, r0.h11, r1.h00, r4.h00 (Mesa: MUX.v2i16 r4, r0.h11, r1.h00, r3.h00)
            CapEdit::Fix(13, 0x00b9c6010c040000), // MUX.v2i16 r6, r0.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r5, r0.h00, r0.h11, r3.h00)
            CapEdit::Fix(14, 0x00b9c70130044001), // MUX.v2i16 r7, r1.h11, r0^.h00, r4.h00 (Mesa: MUX.v2i16 r6, r1.h11, r0^.h00, r3.h00)
            CapEdit::Fix(15, 0x00b9c1010c444141), // MUX.v2i16 r1, r1^.h00, r1^.h11, r4^.h00 (Mesa: MUX.v2i16 r1, r1^.h00, r1^.h11, r3^.h00)
            CapEdit::Fix(16, 0x00a1c00000054546), // MKVEC.v2i16 r0, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r0, r5^.h0, r4^.h0)
            CapEdit::Fix(17, 0x00a1c10000054741), // MKVEC.v2i16 r1, r1^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r6^.h0)
            CapEdit::Fix(19, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
        ],
    );
}

/// deqp_loops2_vs_for_uni_unconditional_continue (`loops.for_uniform_iterations.unconditional_continue_vertex`): 27 words, Mesa's 24 and the cap's 3.
#[test]
fn deqp_loops2_vs_for_uni_unconditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_uni_unconditional_continue.vert"),
        td!("deqp_loops2_vs_for_uni_unconditional_continue.frag"),
        td!("deqp_loops2_vs_for_uni_unconditional_continue.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418b02), // ICMP_OR.s32.ge.m1 r1, r2, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u5.w1, 0x0)
            CapEdit::Fix(10, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(11, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x0090c200000b0044), // F16_TO_F32 r2, r4^.h0 (Mesa: F16_TO_F32 r2, r3^.h0)
        ],
    );
}

/// deqp_loops2_vs_wh_dyn_unconditional_continue (`loops.while_dynamic_iterations.unconditional_continue_vertex`): 32 words, Mesa's 29 and the cap's 3.
/// Since plan #402 `lower-vsloop-seq` its `i + 1` stands after the head
/// test (sched.rs `iterator_schedule`, Mesa's `bi_iterator_schedule`), so
/// its pairs take Mesa's registers, the cap's moved one on.
#[test]
fn deqp_loops2_vs_wh_dyn_unconditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_wh_dyn_unconditional_continue.vert"),
        td!("deqp_loops2_vs_wh_dyn_unconditional_continue.frag"),
        td!("deqp_loops2_vs_wh_dyn_unconditional_continue.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
            CapEdit::Fix(16, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(17, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(18, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(21, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ],
    );
}

/// deqp_loops2_vs_wh_uni_infinite_with_conditional_break (`loops.while_uniform_iterations.infinite_with_conditional_break_vertex`): 28 words, Mesa's 24 and the cap's 4.
#[test]
fn deqp_loops2_vs_wh_uni_infinite_with_conditional_break_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_wh_uni_infinite_with_conditional_break.vert"),
        td!("deqp_loops2_vs_wh_uni_infinite_with_conditional_break.frag"),
        td!("deqp_loops2_vs_wh_uni_infinite_with_conditional_break.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f0c50080c08b02), // ICMP_OR.u32.eq.m1 r5, r2, u5.w1, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r1, r2, u5.w1, 0x0)
            CapEdit::Add(9, 0x00b4c1011141c045), // LSHIFT_OR.i32 r1, r5^, 0x0.b00, r1^
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x0090c100000b0004), // F16_TO_F32 r1, r4.h0 (Mesa: F16_TO_F32 r1, r3.h0)
            CapEdit::Fix(17, 0x0090c200100b0044), // F16_TO_F32 r2, r4^.h1 (Mesa: F16_TO_F32 r2, r3^.h1)
        ],
    );
}

/// deqp_vsloop2_do_dyn_double_continue (`loops.do_while_dynamic_iterations.double_continue_vertex`): 37 words, Mesa's 34 and the cap's 3.
/// On the shader NIR path (feature `mali-shader-nir`, snir/loop_cap.rs)
/// the words are Mesa's with the counter's three, every register from
/// the counter's on moved one up; the old walks also reuse the selects'
/// register and swap the latch's two `MKVEC.v2i16` (their edits), which
/// Mesa does not, so each path has its own edits.
#[test]
fn deqp_vsloop2_do_dyn_double_continue_is_mesa_26_2_1_with_the_loop_cap() {
    let edits: &[CapEdit] = if cfg!(mali_snir) {
        &[
            CapEdit::Add(8, 0x5110c400001000c0),  // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Add(13, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(14, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Fix(9, 0x00a0c500000a8b00), // IMUL.i32 r5, r0, u5.w1 (Mesa: IMUL.i32 r4, r0, u5.w1)
            CapEdit::Fix(10, 0x00f0c50080c04503), // ICMP_OR.u32.eq.m1 r5, r3, r5^, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(12, 0x00a0c600000a8c00), // IMUL.i32 r6, r0, u6.w0 (Mesa: IMUL.i32 r5, r0, u6.w0)
            CapEdit::Fix(15, 0x00f8c60280474603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, r7^ (Mesa: ICMP_OR.s32.ge.m1 r5, r3, r5^, 0x0)
            CapEdit::Fix(16, 0x00b9c7010c050201), // MUX.v2i16 r7, r1.h00, r2.h11, r5.h00 (Mesa: MUX.v2i16 r6, r1.h00, r2.h11, r4.h00)
            CapEdit::Fix(17, 0x00b9c80130050202), // MUX.v2i16 r8, r2.h11, r2.h00, r5.h00 (Mesa: MUX.v2i16 r7, r2.h11, r2.h00, r4.h00)
            CapEdit::Fix(18, 0x00b9c9010c050142), // MUX.v2i16 r9, r2^.h00, r1.h11, r5.h00 (Mesa: MUX.v2i16 r8, r2^.h00, r1.h11, r4.h00)
            CapEdit::Fix(19, 0x00b9c10130454141), // MUX.v2i16 r1, r1^.h11, r1^.h00, r5^.h00 (Mesa: MUX.v2i16 r1, r1^.h11, r1^.h00, r4^.h00)
            CapEdit::Fix(20, 0x501fc02000000346), // BRANCHZ.reconverge r6^.h0, offset:3 (Mesa: BRANCHZ.reconverge r5^.h0, offset:3)
            CapEdit::Fix(21, 0x00a1c20000054748), // MKVEC.v2i16 r2, r8^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r2, r7^.h0, r6^.h0)
            CapEdit::Fix(22, 0x00a1c10000054941), // MKVEC.v2i16 r1, r1^.h0, r9^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r8^.h0)
            CapEdit::Fix(23, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
            CapEdit::Fix(25, 0x0090c100000b0049), // F16_TO_F32 r1, r9^.h0 (Mesa: F16_TO_F32 r1, r8^.h0)
            CapEdit::Fix(26, 0x0090c200000b0048), // F16_TO_F32 r2, r8^.h0 (Mesa: F16_TO_F32 r2, r7^.h0)
        ]
    } else {
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8b00), // IMUL.i32 r5, r0, u5.w1 (Mesa: IMUL.i32 r4, r0, u5.w1)
            CapEdit::Fix(10, 0x00f0c50080c04503), // ICMP_OR.u32.eq.m1 r5, r3, r5^, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(12, 0x00a0c600000a8c00), // IMUL.i32 r6, r0, u6.w0 (Mesa: IMUL.i32 r5, r0, u6.w0)
            CapEdit::Add(13, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(14, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            CapEdit::Fix(15, 0x00f8c60280474603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, r7^ (Mesa: ICMP_OR.s32.ge.m1 r5, r3, r5^, 0x0)
            CapEdit::Fix(16, 0x00b9c7010c050201), // MUX.v2i16 r7, r1.h00, r2.h11, r5.h00 (Mesa: MUX.v2i16 r6, r1.h00, r2.h11, r4.h00)
            CapEdit::Fix(17, 0x00b9c80130050202), // MUX.v2i16 r8, r2.h11, r2.h00, r5.h00 (Mesa: MUX.v2i16 r7, r2.h11, r2.h00, r4.h00)
            CapEdit::Fix(18, 0x00b9c2010c050142), // MUX.v2i16 r2, r2^.h00, r1.h11, r5.h00 (Mesa: MUX.v2i16 r8, r2^.h00, r1.h11, r4.h00)
            CapEdit::Fix(19, 0x00b9c10130454141), // MUX.v2i16 r1, r1^.h11, r1^.h00, r5^.h00 (Mesa: MUX.v2i16 r1, r1^.h11, r1^.h00, r4^.h00)
            CapEdit::Fix(20, 0x501fc02000000346), // BRANCHZ.reconverge r6^.h0, offset:3 (Mesa: BRANCHZ.reconverge r5^.h0, offset:3)
            CapEdit::Fix(21, 0x00a1c10000054241), // MKVEC.v2i16 r1, r1^.h0, r2^.h0 (Mesa: MKVEC.v2i16 r2, r7^.h0, r6^.h0)
            CapEdit::Fix(22, 0x00a1c20000054748), // MKVEC.v2i16 r2, r8^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r8^.h0)
            CapEdit::Fix(23, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
            CapEdit::Fix(25, 0x0090c100000b0042), // F16_TO_F32 r1, r2^.h0 (Mesa: F16_TO_F32 r1, r8^.h0)
            CapEdit::Fix(26, 0x0090c200000b0048), // F16_TO_F32 r2, r8^.h0 (Mesa: F16_TO_F32 r2, r7^.h0)
        ]
    };
    check_deqp_vs_loop(
        td!("deqp_vsloop2_do_dyn_double_continue.vert"),
        td!("deqp_vsloop2_do_dyn_double_continue.frag"),
        td!("deqp_vsloop2_do_dyn_double_continue.expect.json"),
        edits,
    );
}

/// deqp_vsloop2_for_dyn_conditional_continue (`loops.for_dynamic_iterations.conditional_continue_vertex`): 37 words, Mesa's 34 and the cap's 3.
#[test]
fn deqp_vsloop2_for_dyn_conditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop2_for_dyn_conditional_continue.vert"),
        td!("deqp_vsloop2_for_dyn_conditional_continue.frag"),
        td!("deqp_vsloop2_for_dyn_conditional_continue.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8c00), // IMUL.i32 r5, r0, u6.w0 (Mesa: IMUL.i32 r4, r0, u6.w0)
            CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(12, 0x00f8c50280464503), // ICMP_OR.s32.ge.m1 r5, r3, r5^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(13, 0x501fc02000000a45), // BRANCHZ.reconverge r5^.h0, offset:10 (Mesa: BRANCHZ.reconverge r4^.h0, offset:10)
            CapEdit::Fix(14, 0x00a0c500000a8b00), // IMUL.i32 r5, r0, u5.w1 (Mesa: IMUL.i32 r4, r0, u5.w1)
            CapEdit::Fix(15, 0x00f0c50080c04503), // ICMP_OR.u32.eq.m1 r5, r3, r5^, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(16, 0x00b9c6010c050102), // MUX.v2i16 r6, r2.h00, r1.h11, r5.h00 (Mesa: MUX.v2i16 r5, r2.h00, r1.h11, r4.h00)
            CapEdit::Fix(17, 0x00b9c70130050101), // MUX.v2i16 r7, r1.h11, r1.h00, r5.h00 (Mesa: MUX.v2i16 r6, r1.h11, r1.h00, r4.h00)
            CapEdit::Fix(18, 0x00b9c8010c050241), // MUX.v2i16 r8, r1^.h00, r2.h11, r5.h00 (Mesa: MUX.v2i16 r7, r1^.h00, r2.h11, r4.h00)
            CapEdit::Fix(19, 0x00b9c20130454242), // MUX.v2i16 r2, r2^.h11, r2^.h00, r5^.h00 (Mesa: MUX.v2i16 r2, r2^.h11, r2^.h00, r4^.h00)
            CapEdit::Fix(20, 0x00a1c10000054647), // MKVEC.v2i16 r1, r7^.h0, r6^.h0 (Mesa: MKVEC.v2i16 r1, r6^.h0, r5^.h0)
            CapEdit::Fix(21, 0x00a1c20000054842), // MKVEC.v2i16 r2, r2^.h0, r8^.h0 (Mesa: MKVEC.v2i16 r2, r2^.h0, r7^.h0)
            CapEdit::Fix(23, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
        ],
    );
}

/// deqp_vsloop2_for_dyn_mixed_break_continue (`loops.for_dynamic_iterations.mixed_break_continue_vertex`): 38 words, Mesa's 35 and the cap's 3.
#[test]
fn deqp_vsloop2_for_dyn_mixed_break_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop2_for_dyn_mixed_break_continue.vert"),
        td!("deqp_vsloop2_for_dyn_mixed_break_continue.frag"),
        td!("deqp_vsloop2_for_dyn_mixed_break_continue.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8b00), // IMUL.i32 r5, r0, u5.w1 (Mesa: IMUL.i32 r4, r0, u5.w1)
            CapEdit::Fix(10, 0x00f0c60380c0c003), // ICMP_OR.u32.ne.m1 r6, r3, 0x0, 0x0 (Mesa: ICMP_OR.u32.ne.m1 r5, r3, 0x0, 0x0)
            CapEdit::Fix(11, 0x00f0c7009d06c803), // ICMP_AND.u32.eq.m1 r7, r3, 0x3020100.b3, r6 (Mesa: ICMP_AND.u32.eq.m1 r6, r3, 0x3020100.b3, r5)
            CapEdit::Add(12, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8c80480c0c004), // ICMP_OR.s32.lt.m1 r8, r4, 0x0, 0x0
            CapEdit::Fix(14, 0x00f8c50280484503), // ICMP_OR.s32.ge.m1 r5, r3, r5^, r8^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(15, 0x00b4c5011145c047), // LSHIFT_OR.i32 r5, r7^, 0x0.b00, r5^ (Mesa: LSHIFT_OR.i32 r4, r6^, 0x0.b00, r4^)
            CapEdit::Fix(16, 0x501fc02000000845), // BRANCHZ.reconverge r5^.h0, offset:8 (Mesa: BRANCHZ.reconverge r4^.h0, offset:8)
            CapEdit::Fix(17, 0x00b9c50130060201), // MUX.v2i16 r5, r1.h11, r2.h00, r6.h00 (Mesa: MUX.v2i16 r4, r1.h11, r2.h00, r5.h00)
            CapEdit::Fix(18, 0x00b9c7010c060101), // MUX.v2i16 r7, r1.h00, r1.h11, r6.h00 (Mesa: MUX.v2i16 r6, r1.h00, r1.h11, r5.h00)
            CapEdit::Fix(19, 0x00b9c80130064102), // MUX.v2i16 r8, r2.h11, r1^.h00, r6.h00 (Mesa: MUX.v2i16 r7, r2.h11, r1^.h00, r5.h00)
            CapEdit::Fix(20, 0x00b9c2010c464242), // MUX.v2i16 r2, r2^.h00, r2^.h11, r6^.h00 (Mesa: MUX.v2i16 r2, r2^.h00, r2^.h11, r5^.h00)
            CapEdit::Fix(21, 0x00a1c10000054547), // MKVEC.v2i16 r1, r7^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r1, r6^.h0, r4^.h0)
            CapEdit::Fix(22, 0x00a1c20000054842), // MKVEC.v2i16 r2, r2^.h0, r8^.h0 (Mesa: MKVEC.v2i16 r2, r2^.h0, r7^.h0)
            CapEdit::Fix(24, 0x501fc017fffff0c0), // BRANCHZ.eq.reconverge 0x0, offset:-16 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-14)
        ],
    );
}

/// deqp_vsloop2_for_dyn_unconditional_continue (`loops.for_dynamic_iterations.unconditional_continue_vertex`): 32 words, Mesa's 29 and the cap's 3.
#[test]
fn deqp_vsloop2_for_dyn_unconditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop2_for_dyn_unconditional_continue.vert"),
        td!("deqp_vsloop2_for_dyn_unconditional_continue.frag"),
        td!("deqp_vsloop2_for_dyn_unconditional_continue.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
            CapEdit::Fix(15, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(16, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(18, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(21, 0x0090c200000b0045), // F16_TO_F32 r2, r5^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
        ],
    );
}

/// deqp_vsloop2_wh_dyn_infinite_with_conditional_break (`loops.while_dynamic_iterations.infinite_with_conditional_break_vertex`): 33 words, Mesa's 29 and the cap's 4.
#[test]
fn deqp_vsloop2_wh_dyn_infinite_with_conditional_break_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop2_wh_dyn_infinite_with_conditional_break.vert"),
        td!("deqp_vsloop2_wh_dyn_infinite_with_conditional_break.frag"),
        td!("deqp_vsloop2_wh_dyn_infinite_with_conditional_break.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Add(14, 0x00b4c2011146c042), // LSHIFT_OR.i32 r2, r2^, 0x0.b00, r6^
            CapEdit::Fix(16, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(17, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(19, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(21, 0x0090c100000b0005), // F16_TO_F32 r1, r5.h0 (Mesa: F16_TO_F32 r1, r4.h0)
            CapEdit::Fix(22, 0x0090c200100b0045), // F16_TO_F32 r2, r5^.h1 (Mesa: F16_TO_F32 r2, r4^.h1)
        ],
    );
}

/// deqp_vsloop_do_dyn_infinite_with_conditional_break (`loops.do_while_dynamic_iterations.infinite_with_conditional_break_vertex`): 33 words, Mesa's 29 and the cap's 4.
#[test]
fn deqp_vsloop_do_dyn_infinite_with_conditional_break_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop_do_dyn_infinite_with_conditional_break.vert"),
        td!("deqp_vsloop_do_dyn_infinite_with_conditional_break.frag"),
        td!("deqp_vsloop_do_dyn_infinite_with_conditional_break.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Add(14, 0x00b4c2011146c042), // LSHIFT_OR.i32 r2, r2^, 0x0.b00, r6^
            CapEdit::Fix(16, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(17, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(19, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(21, 0x0090c100000b0005), // F16_TO_F32 r1, r5.h0 (Mesa: F16_TO_F32 r1, r4.h0)
            CapEdit::Fix(22, 0x0090c200100b0045), // F16_TO_F32 r2, r5^.h1 (Mesa: F16_TO_F32 r2, r4^.h1)
        ],
    );
}

/// deqp_vsloop_do_uni_double_continue (`loops.do_while_uniform_iterations.double_continue_vertex`): 31 words, Mesa's 28 and the cap's 3.
/// On the shader NIR path (feature `mali-shader-nir`, snir/loop_cap.rs)
/// the words are Mesa's with the counter's three, every register from
/// the counter's on moved one up; the old walks also reuse the selects'
/// register and swap the latch's two `MKVEC.v2i16` (their edits), which
/// Mesa does not, so each path has its own edits.
#[test]
fn deqp_vsloop_do_uni_double_continue_is_mesa_26_2_1_with_the_loop_cap() {
    let edits: &[CapEdit] = if cfg!(mali_snir) {
        &[
            CapEdit::Add(4, 0x5110c300001000c0),  // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(11, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Fix(5, 0x00f0c40080c08b02), // ICMP_OR.u32.eq.m1 r4, r2, u5.w1, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r3, r2, u5.w1, 0x0)
            CapEdit::Fix(6, 0x00b9c5010c040100), // MUX.v2i16 r5, r0.h00, r1.h11, r4.h00 (Mesa: MUX.v2i16 r4, r0.h00, r1.h11, r3.h00)
            CapEdit::Fix(7, 0x00b9c60130040101), // MUX.v2i16 r6, r1.h11, r1.h00, r4.h00 (Mesa: MUX.v2i16 r5, r1.h11, r1.h00, r3.h00)
            CapEdit::Fix(8, 0x00b9c7010c040041), // MUX.v2i16 r7, r1^.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r6, r1^.h00, r0.h11, r3.h00)
            CapEdit::Fix(9, 0x00b9c00130444040), // MUX.v2i16 r0, r0^.h11, r0^.h00, r4^.h00 (Mesa: MUX.v2i16 r0, r0^.h11, r0^.h00, r3^.h00)
            CapEdit::Fix(13, 0x00f8c10280418c02), // ICMP_OR.s32.ge.m1 r1, r2, u6.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u6.w0, 0x0)
            CapEdit::Fix(15, 0x00a1c10000054546), // MKVEC.v2i16 r1, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r1, r5^.h0, r4^.h0)
            CapEdit::Fix(16, 0x00a1c00000054740), // MKVEC.v2i16 r0, r0^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h0, r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
            CapEdit::Fix(19, 0x0090c100000b0047), // F16_TO_F32 r1, r7^.h0 (Mesa: F16_TO_F32 r1, r6^.h0)
            CapEdit::Fix(20, 0x0090c200000b0046), // F16_TO_F32 r2, r6^.h0 (Mesa: F16_TO_F32 r2, r5^.h0)
        ]
    } else {
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x00f0c40080c08b02), // ICMP_OR.u32.eq.m1 r4, r2, u5.w1, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r3, r2, u5.w1, 0x0)
            CapEdit::Fix(6, 0x00b9c5010c040100), // MUX.v2i16 r5, r0.h00, r1.h11, r4.h00 (Mesa: MUX.v2i16 r4, r0.h00, r1.h11, r3.h00)
            CapEdit::Fix(7, 0x00b9c60130040101), // MUX.v2i16 r6, r1.h11, r1.h00, r4.h00 (Mesa: MUX.v2i16 r5, r1.h11, r1.h00, r3.h00)
            CapEdit::Fix(8, 0x00b9c1010c040041), // MUX.v2i16 r1, r1^.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r6, r1^.h00, r0.h11, r3.h00)
            CapEdit::Fix(9, 0x00b9c00130444040), // MUX.v2i16 r0, r0^.h11, r0^.h00, r4^.h00 (Mesa: MUX.v2i16 r0, r0^.h11, r0^.h00, r3^.h00)
            CapEdit::Add(11, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c40280448c02), // ICMP_OR.s32.ge.m1 r4, r2, u6.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u6.w0, 0x0)
            CapEdit::Fix(14, 0x501fc02000000344), // BRANCHZ.reconverge r4^.h0, offset:3 (Mesa: BRANCHZ.reconverge r1^.h0, offset:3)
            CapEdit::Fix(15, 0x00a1c00000054140), // MKVEC.v2i16 r0, r0^.h0, r1^.h0 (Mesa: MKVEC.v2i16 r1, r5^.h0, r4^.h0)
            CapEdit::Fix(16, 0x00a1c10000054546), // MKVEC.v2i16 r1, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h0, r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
            CapEdit::Fix(19, 0x0090c100000b0041), // F16_TO_F32 r1, r1^.h0 (Mesa: F16_TO_F32 r1, r6^.h0)
            CapEdit::Fix(20, 0x0090c200000b0046), // F16_TO_F32 r2, r6^.h0 (Mesa: F16_TO_F32 r2, r5^.h0)
        ]
    };
    check_deqp_vs_loop(
        td!("deqp_vsloop_do_uni_double_continue.vert"),
        td!("deqp_vsloop_do_uni_double_continue.frag"),
        td!("deqp_vsloop_do_uni_double_continue.expect.json"),
        edits,
    );
}

/// deqp_vsloop_for_dyn_double_continue (`loops.for_dynamic_iterations.double_continue_vertex`): 37 words, Mesa's 34 and the cap's 3.
#[test]
fn deqp_vsloop_for_dyn_double_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop_for_dyn_double_continue.vert"),
        td!("deqp_vsloop_for_dyn_double_continue.frag"),
        td!("deqp_vsloop_for_dyn_double_continue.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8c00), // IMUL.i32 r5, r0, u6.w0 (Mesa: IMUL.i32 r4, r0, u6.w0)
            CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(12, 0x00f8c50280464503), // ICMP_OR.s32.ge.m1 r5, r3, r5^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(13, 0x501fc02000000a45), // BRANCHZ.reconverge r5^.h0, offset:10 (Mesa: BRANCHZ.reconverge r4^.h0, offset:10)
            CapEdit::Fix(14, 0x00a0c500000a8b00), // IMUL.i32 r5, r0, u5.w1 (Mesa: IMUL.i32 r4, r0, u5.w1)
            CapEdit::Fix(15, 0x00f0c50080c04503), // ICMP_OR.u32.eq.m1 r5, r3, r5^, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(16, 0x00b9c6010c050102), // MUX.v2i16 r6, r2.h00, r1.h11, r5.h00 (Mesa: MUX.v2i16 r5, r2.h00, r1.h11, r4.h00)
            CapEdit::Fix(17, 0x00b9c70130050101), // MUX.v2i16 r7, r1.h11, r1.h00, r5.h00 (Mesa: MUX.v2i16 r6, r1.h11, r1.h00, r4.h00)
            CapEdit::Fix(18, 0x00b9c8010c050241), // MUX.v2i16 r8, r1^.h00, r2.h11, r5.h00 (Mesa: MUX.v2i16 r7, r1^.h00, r2.h11, r4.h00)
            CapEdit::Fix(19, 0x00b9c20130454242), // MUX.v2i16 r2, r2^.h11, r2^.h00, r5^.h00 (Mesa: MUX.v2i16 r2, r2^.h11, r2^.h00, r4^.h00)
            CapEdit::Fix(20, 0x00a1c10000054647), // MKVEC.v2i16 r1, r7^.h0, r6^.h0 (Mesa: MKVEC.v2i16 r1, r6^.h0, r5^.h0)
            CapEdit::Fix(21, 0x00a1c20000054842), // MKVEC.v2i16 r2, r2^.h0, r8^.h0 (Mesa: MKVEC.v2i16 r2, r2^.h0, r7^.h0)
            CapEdit::Fix(23, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
        ],
    );
}

/// deqp_vsloop_for_uni_infinite_with_conditional_break (`loops.for_uniform_iterations.infinite_with_conditional_break_vertex`): 28 words, Mesa's 24 and the cap's 4.
#[test]
fn deqp_vsloop_for_uni_infinite_with_conditional_break_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_vsloop_for_uni_infinite_with_conditional_break.vert"),
        td!("deqp_vsloop_for_uni_infinite_with_conditional_break.frag"),
        td!("deqp_vsloop_for_uni_infinite_with_conditional_break.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f0c50080c08b02), // ICMP_OR.u32.eq.m1 r5, r2, u5.w1, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r1, r2, u5.w1, 0x0)
            CapEdit::Add(9, 0x00b4c1011141c045), // LSHIFT_OR.i32 r1, r5^, 0x0.b00, r1^
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x0090c100000b0004), // F16_TO_F32 r1, r4.h0 (Mesa: F16_TO_F32 r1, r3.h0)
            CapEdit::Fix(17, 0x0090c200100b0044), // F16_TO_F32 r2, r4^.h1 (Mesa: F16_TO_F32 r2, r3^.h1)
        ],
    );
}

/// deqp_loops2_vs_do_dyn_conditional_body (`loops.do_while_dynamic_iterations.conditional_body_vertex`): 37 words, Mesa's 34 and the cap's 3; the `if`'s
/// selects are the flattened `if`'s ([`super::nir`] `vs_join` at 16 bits).
/// On the shader NIR path (feature `mali-shader-nir`, snir/loop_cap.rs)
/// the words are Mesa's with the counter's three, every register from
/// the counter's on moved one up; the old walks also reuse the selects'
/// register and swap the latch's two `MKVEC.v2i16` (their edits), which
/// Mesa does not, so each path has its own edits.
#[test]
fn deqp_loops2_vs_do_dyn_conditional_body_is_mesa_26_2_1_with_the_loop_cap() {
    let edits: &[CapEdit] = if cfg!(mali_snir) {
        &[
            CapEdit::Add(8, 0x5110c400001000c0),  // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Fix(9, 0x00a0c500000a8b00), // IMUL.i32 r5, r0, u5.w1 (Mesa: IMUL.i32 r4, r0, u5.w1)
            CapEdit::Fix(10, 0x0110c60000000103), // IADD_IMM.i32 r6, r3, #0x1 (Mesa: IADD_IMM.i32 r5, r3, #0x1)
            CapEdit::Fix(13, 0x00f8c50280474506), // ICMP_OR.s32.ge.m1 r5, r6, r5^, r7^ (Mesa: ICMP_OR.s32.ge.m1 r4, r5, r4^, 0x0)
            CapEdit::Fix(15, 0x00b9c70130030102), // MUX.v2i16 r7, r2.h11, r1.h00, r3.h00 (Mesa: MUX.v2i16 r6, r2.h11, r1.h00, r3.h00)
            CapEdit::Fix(16, 0x00b9c8010c030202), // MUX.v2i16 r8, r2.h00, r2.h11, r3.h00 (Mesa: MUX.v2i16 r7, r2.h00, r2.h11, r3.h00)
            CapEdit::Fix(17, 0x00b9c90130034201), // MUX.v2i16 r9, r1.h11, r2^.h00, r3.h00 (Mesa: MUX.v2i16 r8, r1.h11, r2^.h00, r3.h00)
            CapEdit::Fix(19, 0x501fc02000000445), // BRANCHZ.reconverge r5^.h0, offset:4 (Mesa: BRANCHZ.reconverge r4^.h0, offset:4)
            CapEdit::Fix(20, 0x00a1c20000054748), // MKVEC.v2i16 r2, r8^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r2, r7^.h0, r6^.h0)
            CapEdit::Fix(21, 0x00a1c10000054941), // MKVEC.v2i16 r1, r1^.h0, r9^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r8^.h0)
            CapEdit::Fix(22, 0x0091c30000000046), // MOV.i32 r3, r6^ (Mesa: MOV.i32 r3, r5^)
            CapEdit::Fix(23, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
            CapEdit::Fix(25, 0x0090c100000b0049), // F16_TO_F32 r1, r9^.h0 (Mesa: F16_TO_F32 r1, r8^.h0)
            CapEdit::Fix(26, 0x0090c200000b0048), // F16_TO_F32 r2, r8^.h0 (Mesa: F16_TO_F32 r2, r7^.h0)
        ]
    } else {
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8b00), // IMUL.i32 r5, r0, u5.w1 (Mesa: IMUL.i32 r4, r0, u5.w1)
            CapEdit::Fix(10, 0x0110c60000000103), // IADD_IMM.i32 r6, r3, #0x1 (Mesa: IADD_IMM.i32 r5, r3, #0x1)
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c50280474506), // ICMP_OR.s32.ge.m1 r5, r6, r5^, r7^ (Mesa: ICMP_OR.s32.ge.m1 r4, r5, r4^, 0x0)
            CapEdit::Fix(15, 0x00b9c70130030102), // MUX.v2i16 r7, r2.h11, r1.h00, r3.h00 (Mesa: MUX.v2i16 r6, r2.h11, r1.h00, r3.h00)
            CapEdit::Fix(16, 0x00b9c8010c030202), // MUX.v2i16 r8, r2.h00, r2.h11, r3.h00 (Mesa: MUX.v2i16 r7, r2.h00, r2.h11, r3.h00)
            CapEdit::Fix(17, 0x00b9c20130034201), // MUX.v2i16 r2, r1.h11, r2^.h00, r3.h00 (Mesa: MUX.v2i16 r8, r1.h11, r2^.h00, r3.h00)
            CapEdit::Fix(19, 0x501fc02000000445), // BRANCHZ.reconverge r5^.h0, offset:4 (Mesa: BRANCHZ.reconverge r4^.h0, offset:4)
            CapEdit::Fix(20, 0x00a1c10000054241), // MKVEC.v2i16 r1, r1^.h0, r2^.h0 (Mesa: MKVEC.v2i16 r2, r7^.h0, r6^.h0)
            CapEdit::Fix(21, 0x00a1c20000054748), // MKVEC.v2i16 r2, r8^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r8^.h0)
            CapEdit::Fix(22, 0x0091c30000000046), // MOV.i32 r3, r6^ (Mesa: MOV.i32 r3, r5^)
            CapEdit::Fix(23, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
            CapEdit::Fix(25, 0x0090c100000b0042), // F16_TO_F32 r1, r2^.h0 (Mesa: F16_TO_F32 r1, r8^.h0)
            CapEdit::Fix(26, 0x0090c200000b0048), // F16_TO_F32 r2, r8^.h0 (Mesa: F16_TO_F32 r2, r7^.h0)
        ]
    };
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_do_dyn_conditional_body.vert"),
        td!("deqp_loops2_vs_do_dyn_conditional_body.frag"),
        td!("deqp_loops2_vs_do_dyn_conditional_body.expect.json"),
        edits,
    );
}

/// deqp_loops2_vs_do_uni_conditional_body (`loops.do_while_uniform_iterations.conditional_body_vertex`): 31 words, Mesa's 28 and the cap's 3; the `if`'s
/// selects are the flattened `if`'s ([`super::nir`] `vs_join` at 16 bits).
/// On the shader NIR path (feature `mali-shader-nir`, snir/loop_cap.rs)
/// the words are Mesa's with the counter's three, every register from
/// the counter's on moved one up; the old walks also reuse the selects'
/// register and swap the latch's two `MKVEC.v2i16` (their edits), which
/// Mesa does not, so each path has its own edits.
#[test]
fn deqp_loops2_vs_do_uni_conditional_body_is_mesa_26_2_1_with_the_loop_cap() {
    let edits: &[CapEdit] = if cfg!(mali_snir) {
        &[
            CapEdit::Add(4, 0x5110c300001000c0),  // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(11, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Fix(5, 0x00f8c40498c0c802), // ICMP_OR.s32.lt.m1 r4, r2, 0x3020100.b2, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r3, r2, 0x3020100.b2, 0x0)
            CapEdit::Fix(6, 0x00b9c50130040001), // MUX.v2i16 r5, r1.h11, r0.h00, r4.h00 (Mesa: MUX.v2i16 r4, r1.h11, r0.h00, r3.h00)
            CapEdit::Fix(7, 0x00b9c6010c040101), // MUX.v2i16 r6, r1.h00, r1.h11, r4.h00 (Mesa: MUX.v2i16 r5, r1.h00, r1.h11, r3.h00)
            CapEdit::Fix(8, 0x00b9c70130044100), // MUX.v2i16 r7, r0.h11, r1^.h00, r4.h00 (Mesa: MUX.v2i16 r6, r0.h11, r1^.h00, r3.h00)
            CapEdit::Fix(9, 0x00b9c0010c444040), // MUX.v2i16 r0, r0^.h00, r0^.h11, r4^.h00 (Mesa: MUX.v2i16 r0, r0^.h00, r0^.h11, r3^.h00)
            CapEdit::Fix(13, 0x00f8c10280418b02), // ICMP_OR.s32.ge.m1 r1, r2, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u5.w1, 0x0)
            CapEdit::Fix(15, 0x00a1c10000054546), // MKVEC.v2i16 r1, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r1, r5^.h0, r4^.h0)
            CapEdit::Fix(16, 0x00a1c00000054740), // MKVEC.v2i16 r0, r0^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h0, r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
            CapEdit::Fix(19, 0x0090c100000b0047), // F16_TO_F32 r1, r7^.h0 (Mesa: F16_TO_F32 r1, r6^.h0)
            CapEdit::Fix(20, 0x0090c200000b0046), // F16_TO_F32 r2, r6^.h0 (Mesa: F16_TO_F32 r2, r5^.h0)
        ]
    } else {
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x00f8c40498c0c802), // ICMP_OR.s32.lt.m1 r4, r2, 0x3020100.b2, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r3, r2, 0x3020100.b2, 0x0)
            CapEdit::Fix(6, 0x00b9c50130040001), // MUX.v2i16 r5, r1.h11, r0.h00, r4.h00 (Mesa: MUX.v2i16 r4, r1.h11, r0.h00, r3.h00)
            CapEdit::Fix(7, 0x00b9c6010c040101), // MUX.v2i16 r6, r1.h00, r1.h11, r4.h00 (Mesa: MUX.v2i16 r5, r1.h00, r1.h11, r3.h00)
            CapEdit::Fix(8, 0x00b9c10130044100), // MUX.v2i16 r1, r0.h11, r1^.h00, r4.h00 (Mesa: MUX.v2i16 r6, r0.h11, r1^.h00, r3.h00)
            CapEdit::Fix(9, 0x00b9c0010c444040), // MUX.v2i16 r0, r0^.h00, r0^.h11, r4^.h00 (Mesa: MUX.v2i16 r0, r0^.h00, r0^.h11, r3^.h00)
            CapEdit::Add(11, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c40280448b02), // ICMP_OR.s32.ge.m1 r4, r2, u5.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u5.w1, 0x0)
            CapEdit::Fix(14, 0x501fc02000000344), // BRANCHZ.reconverge r4^.h0, offset:3 (Mesa: BRANCHZ.reconverge r1^.h0, offset:3)
            CapEdit::Fix(15, 0x00a1c00000054140), // MKVEC.v2i16 r0, r0^.h0, r1^.h0 (Mesa: MKVEC.v2i16 r1, r5^.h0, r4^.h0)
            CapEdit::Fix(16, 0x00a1c10000054546), // MKVEC.v2i16 r1, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h0, r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
            CapEdit::Fix(19, 0x0090c100000b0041), // F16_TO_F32 r1, r1^.h0 (Mesa: F16_TO_F32 r1, r6^.h0)
            CapEdit::Fix(20, 0x0090c200000b0046), // F16_TO_F32 r2, r6^.h0 (Mesa: F16_TO_F32 r2, r5^.h0)
        ]
    };
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_do_uni_conditional_body.vert"),
        td!("deqp_loops2_vs_do_uni_conditional_body.frag"),
        td!("deqp_loops2_vs_do_uni_conditional_body.expect.json"),
        edits,
    );
}

/// deqp_loops2_vs_for_dyn_conditional_body (`loops.for_dynamic_iterations.conditional_body_vertex`): 36 words, Mesa's 33 and the cap's 3; the `if`'s
/// selects are the flattened `if`'s ([`super::nir`] `vs_join` at 16 bits).
#[test]
fn deqp_loops2_vs_for_dyn_conditional_body_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_dyn_conditional_body.vert"),
        td!("deqp_loops2_vs_for_dyn_conditional_body.frag"),
        td!("deqp_loops2_vs_for_dyn_conditional_body.expect.json"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8b00), // IMUL.i32 r5, r0, u5.w1 (Mesa: IMUL.i32 r4, r0, u5.w1)
            CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(12, 0x00f8c50280464503), // ICMP_OR.s32.ge.m1 r5, r3, r5^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(13, 0x501fc02000000945), // BRANCHZ.reconverge r5^.h0, offset:9 (Mesa: BRANCHZ.reconverge r4^.h0, offset:9)
            CapEdit::Fix(14, 0x00f8c50498c0c803), // ICMP_OR.s32.lt.m1 r5, r3, 0x3020100.b2, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r4, r3, 0x3020100.b2, 0x0)
            CapEdit::Fix(15, 0x00b9c60130050201), // MUX.v2i16 r6, r1.h11, r2.h00, r5.h00 (Mesa: MUX.v2i16 r5, r1.h11, r2.h00, r4.h00)
            CapEdit::Fix(16, 0x00b9c7010c050101), // MUX.v2i16 r7, r1.h00, r1.h11, r5.h00 (Mesa: MUX.v2i16 r6, r1.h00, r1.h11, r4.h00)
            CapEdit::Fix(17, 0x00b9c80130054102), // MUX.v2i16 r8, r2.h11, r1^.h00, r5.h00 (Mesa: MUX.v2i16 r7, r2.h11, r1^.h00, r4.h00)
            CapEdit::Fix(18, 0x00b9c2010c454242), // MUX.v2i16 r2, r2^.h00, r2^.h11, r5^.h00 (Mesa: MUX.v2i16 r2, r2^.h00, r2^.h11, r4^.h00)
            CapEdit::Fix(19, 0x00a1c10000054647), // MKVEC.v2i16 r1, r7^.h0, r6^.h0 (Mesa: MKVEC.v2i16 r1, r6^.h0, r5^.h0)
            CapEdit::Fix(20, 0x00a1c20000054842), // MKVEC.v2i16 r2, r2^.h0, r8^.h0 (Mesa: MKVEC.v2i16 r2, r2^.h0, r7^.h0)
            CapEdit::Fix(22, 0x501fc017fffff2c0), // BRANCHZ.eq.reconverge 0x0, offset:-14 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-12)
        ],
    );
}

/// deqp_loops2_vs_for_uni_conditional_body (`loops.for_uniform_iterations.conditional_body_vertex`): 31 words, Mesa's 28 and the cap's 3; the `if`'s
/// selects are the flattened `if`'s ([`super::nir`] `vs_join` at 16 bits).
#[test]
fn deqp_loops2_vs_for_uni_conditional_body_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_for_uni_conditional_body.vert"),
        td!("deqp_loops2_vs_for_uni_conditional_body.frag"),
        td!("deqp_loops2_vs_for_uni_conditional_body.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448b02), // ICMP_OR.s32.ge.m1 r4, r2, u5.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u5.w1, 0x0)
            CapEdit::Fix(8, 0x501fc02000000944), // BRANCHZ.reconverge r4^.h0, offset:9 (Mesa: BRANCHZ.reconverge r3^.h0, offset:9)
            CapEdit::Fix(9, 0x00f8c40498c0c802), // ICMP_OR.s32.lt.m1 r4, r2, 0x3020100.b2, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r3, r2, 0x3020100.b2, 0x0)
            CapEdit::Fix(10, 0x00b9c50130040100), // MUX.v2i16 r5, r0.h11, r1.h00, r4.h00 (Mesa: MUX.v2i16 r4, r0.h11, r1.h00, r3.h00)
            CapEdit::Fix(11, 0x00b9c6010c040000), // MUX.v2i16 r6, r0.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r5, r0.h00, r0.h11, r3.h00)
            CapEdit::Fix(12, 0x00b9c70130044001), // MUX.v2i16 r7, r1.h11, r0^.h00, r4.h00 (Mesa: MUX.v2i16 r6, r1.h11, r0^.h00, r3.h00)
            CapEdit::Fix(13, 0x00b9c1010c444141), // MUX.v2i16 r1, r1^.h00, r1^.h11, r4^.h00 (Mesa: MUX.v2i16 r1, r1^.h00, r1^.h11, r3^.h00)
            CapEdit::Fix(14, 0x00a1c00000054546), // MKVEC.v2i16 r0, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r0, r5^.h0, r4^.h0)
            CapEdit::Fix(15, 0x00a1c10000054741), // MKVEC.v2i16 r1, r1^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
        ],
    );
}

/// [`check_linked_capped`] of a `deqp_loops_*` reference (drawn with
/// `--uniform-values`): every region and fact against the expect.json, the
/// fragment program's words with the kept-loop cap's `edits`, an `int`
/// uniform's words gl_ref.py's integers (16 (k + 1) + c), a float's their
/// fp32 bits, a `bool`'s GL word (`~0` where its component is even, gl_ref.py
/// `uniform_components`) (docs/notes/mali-deqp-loops.md section 7,
/// "Comparing").
pub(super) fn check_deqp_loop(vs: &str, fs: &str, json: &str, edits: &[CapEdit]) {
    let (v, f) = compile_linked(vs, fs);
    let names = uniform_names(vs, fs);
    let ints = typed_uniform_names(vs, fs, &["int", "ivec"]);
    let bools = typed_uniform_names(vs, fs, &["bool", "bvec"]);
    let uv = |rows: &[(String, u16, u16)], d: u16| {
        let (name, first, _) = rows.iter().find(|r| d >= r.1 && d < r.1 + r.2).expect("a uniform row holds the dword");
        let k = names.iter().position(|n| n == name).expect("the uniform is declared");
        let x = 16 * (k as u32 + 1) + u32::from(d - first);
        if bools.contains(name) {
            if (d - first).is_multiple_of(2) {
                u32::MAX
            } else {
                0
            }
        } else if ints.contains(name) {
            x
        } else {
            (x as f32).to_bits()
        }
    };
    check_vs_stage_with(&v, json, VIEWPORT_64X64, &|d| uv(&v.uniforms, d));
    check_fs_stage_with(&f, json, VIEWPORT_64X64, edits, &|d| uv(&f.uniforms, d));
}

/// The uniforms `vs` and `fs` declare of a type starting with one of
/// `types` (`int`, `ivec`: [`uniform_names`]'s reading of the declarations).
fn typed_uniform_names(vs: &str, fs: &str, types: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for text in [vs, fs] {
        for stmt in text.split([';', '{', '}']) {
            let w: Vec<&str> = stmt.split_whitespace().collect();
            if w.first() != Some(&"uniform") {
                continue;
            }
            let skip = if matches!(w.get(1), Some(&("lowp" | "mediump" | "highp"))) { 3 } else { 2 };
            if !w.get(skip - 1).is_some_and(|t| types.iter().any(|p| t.starts_with(p))) {
                continue;
            }
            let names = w.get(skip..).unwrap_or(&[]).join(" ");
            out.extend(names.split(',').map(str::trim).filter(|n| !n.is_empty()).map(String::from));
        }
    }
    out
}

/// deqp_loops_fs_for_uni, a mediump kept loop (docs/notes/mali-deqp-loops.md
/// section 10), step 1 (lower-loops-1 draft): `for (mediump int ndx = 0; ndx < ui_three; ndx++) res = res.yzwx;`. The carried `res` is two 16-bit `vec2` phis (`res.xy` in r0, `res.zw` copied to r3 in the header), the body two `MKVEC.v2i16`, the colour's `vec4(res.rgb, 1.0)` the phis' halves.
#[test]
fn deqp_loops_fs_for_uni_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops_fs_for_uni.vert"),
        td!("deqp_loops_fs_for_uni.frag"),
        td!("deqp_loops_fs_for_uni.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w0, 0x0)
            CapEdit::Fix(10, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(11, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x48a1c10000058544), // MKVEC.v2i16.wait r1, r4^.h0, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h0, u2.w1.h0)
        ],
    );
}

/// deqp_loops_fs_select, a mediump kept loop (docs/notes/mali-deqp-loops.md
/// section 13): fs_for_uni's loop, its bound `ub_true ? ui_three : 0` the
/// header's `MOV.i32` of the int word and `CSEL.u32.eq` on the bool's word
/// (nir_fs.rs, the walk's `Bcsel` arm of a 32-bit uniform word and a
/// constant). The cap's compare takes r5, the select r1.
#[test]
fn deqp_loops_fs_select_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops_fs_select.vert"),
        td!("deqp_loops_fs_select.frag"),
        td!("deqp_loops_fs_select.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(8, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(9, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            CapEdit::Fix(10, 0x00f8c10280454102), // ICMP_OR.s32.ge.m1 r1, r2, r1^, r5^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, r1^, 0x0)
            CapEdit::Fix(12, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(13, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(15, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-9)
            CapEdit::Fix(18, 0x48a1c10000058644), // MKVEC.v2i16.wait r1, r4^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h0, u3.w0.h0)
        ],
    );
}

/// deqp_loops_fs_float_uni, a mediump kept loop (docs/notes/mali-deqp-loops.md
/// section 13): `for (mediump float ndx = 0.05; ndx < uf_one; ndx +=
/// uf_third)`, the fp16 counter one 16-bit phi of one lane, its start the
/// pre-header's `#0x2A66`, the head `FCMP_OR.v2f16.ge` (the inverse
/// compare of a 16-bit mask), the step `FADD.v2f16`. The float test takes
/// the cap's `LSHIFT_OR` (the counter r3, its compare r5).
#[test]
fn deqp_loops_fs_float_uni_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops_fs_float_uni.vert"),
        td!("deqp_loops_fs_float_uni.frag"),
        td!("deqp_loops_fs_float_uni.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200002a66c0), // IADD_IMM.i32 r2, 0x0, #0x2A66 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x2A66)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            CapEdit::Add(9, 0x00b4c1211145c041), // LSHIFT_OR.i32 r1, r1^.h0, 0x0.b00, r5^
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(17, 0x48a1c10000058644), // MKVEC.v2i16.wait r1, r4^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h0, u3.w0.h0)
        ],
    );
}

/// deqp_loops_fs_while_uni, a mediump kept loop (docs/notes/mali-deqp-loops.md
/// section 10), step 1 draft: the `while (i++ < N)` form, the same words as fs_for_uni.
#[test]
fn deqp_loops_fs_while_uni_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops_fs_while_uni.vert"),
        td!("deqp_loops_fs_while_uni.frag"),
        td!("deqp_loops_fs_while_uni.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w0, 0x0)
            CapEdit::Fix(10, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(11, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x48a1c10000058544), // MKVEC.v2i16.wait r1, r4^.h0, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h0, u2.w1.h0)
        ],
    );
}

/// deqp_loops_fs_dowhile_uni, a mediump kept loop (docs/notes/mali-deqp-loops.md
/// section 10), step 1 draft: the do-while, its counter's `IADD_IMM` before the test, the exit's pair rebuilt after the loop.
#[test]
fn deqp_loops_fs_dowhile_uni_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops_fs_dowhile_uni.vert"),
        td!("deqp_loops_fs_dowhile_uni.frag"),
        td!("deqp_loops_fs_dowhile_uni.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w0, 0x0)
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x00a1c00010050440), // MKVEC.v2i16 r0, r0^.h1, r4.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3.h0)
            CapEdit::Fix(17, 0x48a1c10010058544), // MKVEC.v2i16.wait r1, r4^.h1, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h1, u2.w1.h0)
        ],
    );
}

/// deqp_loops_fs_dowhile_if, a mediump kept loop (docs/notes/mali-deqp-loops.md
/// section 12): `do if (i < 2) res = res.yzwx; while (++i < ui_three);`, the
/// tail test the loop's terminator (nir_fs.rs `kept_loop`), the `if` four
/// `MUX.v2i16` in the reverse of lane order, as Mesa's pre-RA schedule has
/// them without the cap (sched.rs `schedule_capped`), the cap's step and
/// compare right before the tail test.
#[test]
fn deqp_loops_fs_dowhile_if_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops_fs_dowhile_if.vert"),
        td!("deqp_loops_fs_dowhile_if.frag"),
        td!("deqp_loops_fs_dowhile_if.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x00f8c40498c0c802), // ICMP_OR.s32.lt.m1 r4, r2, 0x3020100.b2, 0x0 (Mesa: r3)
            CapEdit::Fix(6, 0x00b9c50130040001), // MUX.v2i16 r5, r1.h11, r0.h00, r4.h00 (Mesa: r4, .., r3.h00)
            CapEdit::Fix(7, 0x00b9c6010c040101), // MUX.v2i16 r6, r1.h00, r1.h11, r4.h00 (Mesa: r5, .., r3.h00)
            CapEdit::Fix(8, 0x00b9c70130044100), // MUX.v2i16 r7, r0.h11, r1^.h00, r4.h00 (Mesa: r6, .., r3.h00)
            CapEdit::Fix(9, 0x00b9c0010c444040), // MUX.v2i16 r0, r0^.h00, r0^.h11, r4^.h00 (Mesa: r3^.h00)
            CapEdit::Add(11, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: .., 0x0)
            CapEdit::Fix(15, 0x00a1c10000054546), // MKVEC.v2i16 r1, r6^.h0, r5^.h0 (Mesa: r5^.h0, r4^.h0)
            CapEdit::Fix(16, 0x00a1c00000054740), // MKVEC.v2i16 r0, r0^.h0, r7^.h0 (Mesa: r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: offset:-11)
            CapEdit::Fix(20, 0x00a1c00000054740), // MKVEC.v2i16 r0, r0^.h0, r7^.h0 (Mesa: r6^.h0)
            CapEdit::Fix(21, 0x48a1c10000058546), // MKVEC.v2i16.wait r1, r6^.h0, u2.w1.h0 (Mesa: r5^.h0)
        ],
    );
}

/// deqp_loops_fs_101, a mediump counted loop of 101 passes, past Mesa's
/// unroll limit (docs/notes/mali-deqp-loops.md section 12): kept as the
/// do-while Mesa makes of it (nir_fs.rs `rotated_loop`), the counter's step
/// and the test on the stepped counter (the bound 101 pushed) before the
/// back edge's two `MKVEC.v2i16`; the cap's limit is the loop's own count
/// of head entries (0x66).
#[test]
fn deqp_loops_fs_101_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops_fs_101.vert"),
        td!("deqp_loops_fs_101.frag"),
        td!("deqp_loops_fs_101.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300000066c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x66
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: .., 0x0)
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: r3.h1)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: offset:-7)
            CapEdit::Fix(16, 0x00a1c00010050440), // MKVEC.v2i16 r0, r0^.h1, r4.h0 (Mesa: r3.h0)
            CapEdit::Fix(17, 0x48a1c10010058544), // MKVEC.v2i16.wait r1, r4^.h1, u2.w1.h0 (Mesa: r3^.h1)
        ],
    );
}

/// deqp_loops3_fs_for_highp_40, a highp counted loop of 40 passes past
/// Mesa's unroll limit (docs/notes/mali-deqp-loops.md section 12): the
/// do-while of `rotated_loop`, its `vec4` carried from the varying loaded
/// before the loop (the four `MOV.i32` of the phis' copies), the four
/// `FMA.f32` before the test on the stepped counter; the cap's limit 0x29.
#[test]
fn deqp_loops3_fs_for_highp_40_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops3_fs_for_highp_40.vert"),
        td!("deqp_loops3_fs_for_highp_40.frag"),
        td!("deqp_loops3_fs_for_highp_40.expect.json"),
        &[
            CapEdit::Fix(5, 0x0110c800000000c0), // IADD_IMM.i32 r8, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r8, 0x0, #0x0)
            CapEdit::Add(6, 0x5110c900000029c0), // IADD_IMM.i32.reconverge r9, 0x0, #0x29
            CapEdit::Add(12, 0x0110c9ffffffff49), // IADD_IMM.i32 r9, r9^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8ca0480c0c009), // ICMP_OR.s32.lt.m1 r10, r9, 0x0, 0x0
            CapEdit::Fix(14, 0x00f8ca02804a8408), // ICMP_OR.s32.ge.m1 r10, r8, u2.w0, r10^ (Mesa: r9, .., 0x0)
            CapEdit::Fix(15, 0x501fc0200000014a), // BRANCHZ.reconverge r10^.h0, offset:1 (Mesa: r9^.h0)
            CapEdit::Fix(16, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: offset:-8)
        ],
    );
}

/// deqp_gaps_loops_fs_kept_while, a mediump kept loop (docs/notes/mali-deqp-loops.md
/// section 12): `while (i < (ub_true ? 3 : 0))`, the bound's `CSEL.u32.eq` of
/// the bool uniform in the header, Mesa's words with the cap's. Drawn with
/// dEQP's own uniform values (tools/mali/deqp_ref.sh), not gl_ref.py's: the
/// bool's word is `~0`, the ints their names' numbers.
#[test]
fn deqp_gaps_loops_fs_kept_while_is_mesa_26_2_1_with_the_loop_cap() {
    let (vs, fs, json) = (
        td!("deqp_gaps_loops_fs_kept_while.vert"),
        td!("deqp_gaps_loops_fs_kept_while.frag"),
        td!("deqp_gaps_loops_fs_kept_while.expect.json"),
    );
    let (v, f) = compile_linked(vs, fs);
    let ints = ["ui_zero", "ui_one", "ui_two", "ui_three", "ui_four", "ui_five", "ui_six"];
    let uv = |rows: &[(String, u16, u16)], d: u16| {
        let (name, ..) = rows.iter().find(|r| d >= r.1 && d < r.1 + r.2).expect("a uniform row holds the dword");
        match ints.iter().position(|n| n == name) {
            Some(k) => k as u32,
            None => {
                assert_eq!(name, "ub_true");
                u32::MAX
            }
        }
    };
    check_vs_stage_with(&v, json, VIEWPORT_64X64, &|d| uv(&v.uniforms, d));
    check_fs_stage_with(
        &f,
        json,
        VIEWPORT_64X64,
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(8, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(9, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            CapEdit::Fix(10, 0x00f8c10280454102), // ICMP_OR.s32.ge.m1 r1, r2, r1^, r5^ (Mesa: .., 0x0)
            CapEdit::Fix(12, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: r3.h1)
            CapEdit::Fix(13, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: r3^.h0)
            CapEdit::Fix(15, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: offset:-9)
            CapEdit::Fix(18, 0x48a1c10000058644), // MKVEC.v2i16.wait r1, r4^.h0, u3.w0.h0 (Mesa: r3^.h0)
        ],
        &|d| uv(&f.uniforms, d),
    );
}

/// deqp_loops_fs_cond_break, a mediump kept loop (docs/notes/mali-deqp-loops.md
/// section 10), step 2: `if (i == ui_two) break;` after the head test is one terminator with it (`opt_loop_merge_terminators`): `ICMP_OR.u32.eq` then `LSHIFT_OR` into the head's mask.
#[test]
fn deqp_loops_fs_cond_break_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops_fs_cond_break.vert"),
        td!("deqp_loops_fs_cond_break.frag"),
        td!("deqp_loops_fs_cond_break.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418502), // ICMP_OR.s32.ge.m1 r1, r2, u2.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w1, 0x0)
            CapEdit::Fix(9, 0x00f0c50080c08402), // ICMP_OR.u32.eq.m1 r5, r2, u2.w0, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r4, r2, u2.w0, 0x0)
            CapEdit::Fix(10, 0x00b4c1011141c045), // LSHIFT_OR.i32 r1, r5^, 0x0.b00, r1^ (Mesa: LSHIFT_OR.i32 r1, r4^, 0x0.b00, r1^)
            CapEdit::Fix(12, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(13, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(15, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-9)
            CapEdit::Fix(18, 0x48a1c10000058644), // MKVEC.v2i16.wait r1, r4^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h0, u3.w0.h0)
        ],
    );
}

/// deqp_loops_fs_cond_continue, a mediump kept loop (docs/notes/mali-deqp-loops.md
/// section 10), step 2: `if (i == ui_two) continue;`, the rest of the body flattened into four `MUX.v2i16` on the `ICMP_OR.u32.eq` mask, no branch.
#[test]
fn deqp_loops_fs_cond_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops_fs_cond_continue.vert"),
        td!("deqp_loops_fs_cond_continue.frag"),
        td!("deqp_loops_fs_cond_continue.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448502), // ICMP_OR.s32.ge.m1 r4, r2, u2.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u2.w1, 0x0)
            CapEdit::Fix(8, 0x501fc02000000944), // BRANCHZ.reconverge r4^.h0, offset:9 (Mesa: BRANCHZ.reconverge r3^.h0, offset:9)
            CapEdit::Fix(9, 0x00f0c40080c08402), // ICMP_OR.u32.eq.m1 r4, r2, u2.w0, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r3, r2, u2.w0, 0x0)
            CapEdit::Fix(10, 0x00b9c5010c040001), // MUX.v2i16 r5, r1.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r4, r1.h00, r0.h11, r3.h00)
            CapEdit::Fix(11, 0x00b9c60130040000), // MUX.v2i16 r6, r0.h11, r0.h00, r4.h00 (Mesa: MUX.v2i16 r5, r0.h11, r0.h00, r3.h00)
            CapEdit::Fix(12, 0x00b9c7010c040140), // MUX.v2i16 r7, r0^.h00, r1.h11, r4.h00 (Mesa: MUX.v2i16 r6, r0^.h00, r1.h11, r3.h00)
            CapEdit::Fix(13, 0x00b9c10130444141), // MUX.v2i16 r1, r1^.h11, r1^.h00, r4^.h00 (Mesa: MUX.v2i16 r1, r1^.h11, r1^.h00, r3^.h00)
            CapEdit::Fix(14, 0x00a1c00000054546), // MKVEC.v2i16 r0, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r0, r5^.h0, r4^.h0)
            CapEdit::Fix(15, 0x00a1c10000054741), // MKVEC.v2i16 r1, r1^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
        ],
    );
}

/// deqp_loops_fs_double_continue, a mediump kept loop (docs/notes/mali-deqp-loops.md
/// section 10), step 2: a second, bare `continue` ending the body: the same words as fs_cond_continue.
#[test]
fn deqp_loops_fs_double_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops_fs_double_continue.vert"),
        td!("deqp_loops_fs_double_continue.frag"),
        td!("deqp_loops_fs_double_continue.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448502), // ICMP_OR.s32.ge.m1 r4, r2, u2.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u2.w1, 0x0)
            CapEdit::Fix(8, 0x501fc02000000944), // BRANCHZ.reconverge r4^.h0, offset:9 (Mesa: BRANCHZ.reconverge r3^.h0, offset:9)
            CapEdit::Fix(9, 0x00f0c40080c08402), // ICMP_OR.u32.eq.m1 r4, r2, u2.w0, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r3, r2, u2.w0, 0x0)
            CapEdit::Fix(10, 0x00b9c5010c040001), // MUX.v2i16 r5, r1.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r4, r1.h00, r0.h11, r3.h00)
            CapEdit::Fix(11, 0x00b9c60130040000), // MUX.v2i16 r6, r0.h11, r0.h00, r4.h00 (Mesa: MUX.v2i16 r5, r0.h11, r0.h00, r3.h00)
            CapEdit::Fix(12, 0x00b9c7010c040140), // MUX.v2i16 r7, r0^.h00, r1.h11, r4.h00 (Mesa: MUX.v2i16 r6, r0^.h00, r1.h11, r3.h00)
            CapEdit::Fix(13, 0x00b9c10130444141), // MUX.v2i16 r1, r1^.h11, r1^.h00, r4^.h00 (Mesa: MUX.v2i16 r1, r1^.h11, r1^.h00, r3^.h00)
            CapEdit::Fix(14, 0x00a1c00000054546), // MKVEC.v2i16 r0, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r0, r5^.h0, r4^.h0)
            CapEdit::Fix(15, 0x00a1c10000054741), // MKVEC.v2i16 r1, r1^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
        ],
    );
}

/// deqp_loops_fs_mixed, a mediump kept loop (docs/notes/mali-deqp-loops.md
/// section 10), step 2: `if (i == 0) continue; else if (i == 3) break;`: the break's terminator `iand(i == 3, i != 0)` (`ICMP_AND.u32.eq` of the `ne`), the head's compare after it, `LSHIFT_OR`; the selects on the `ne`.
#[test]
fn deqp_loops_fs_mixed_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops_fs_mixed.vert"),
        td!("deqp_loops_fs_mixed.frag"),
        td!("deqp_loops_fs_mixed.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x00f0c40380c0c002), // ICMP_OR.u32.ne.m1 r4, r2, 0x0, 0x0 (Mesa: ICMP_OR.u32.ne.m1 r3, r2, 0x0, 0x0)
            CapEdit::Fix(6, 0x00f0c5009d04c802), // ICMP_AND.u32.eq.m1 r5, r2, 0x3020100.b3, r4 (Mesa: ICMP_AND.u32.eq.m1 r4, r2, 0x3020100.b3, r3)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c60480c0c003), // ICMP_OR.s32.lt.m1 r6, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c60280468402), // ICMP_OR.s32.ge.m1 r6, r2, u2.w0, r6^ (Mesa: ICMP_OR.s32.ge.m1 r5, r2, u2.w0, 0x0)
            CapEdit::Fix(10, 0x00b4c5011146c045), // LSHIFT_OR.i32 r5, r5^, 0x0.b00, r6^ (Mesa: LSHIFT_OR.i32 r4, r4^, 0x0.b00, r5^)
            CapEdit::Fix(11, 0x501fc02000000845), // BRANCHZ.reconverge r5^.h0, offset:8 (Mesa: BRANCHZ.reconverge r4^.h0, offset:8)
            CapEdit::Fix(12, 0x00b9c50130040100), // MUX.v2i16 r5, r0.h11, r1.h00, r4.h00 (Mesa: MUX.v2i16 r4, r0.h11, r1.h00, r3.h00)
            CapEdit::Fix(13, 0x00b9c6010c040000), // MUX.v2i16 r6, r0.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r5, r0.h00, r0.h11, r3.h00)
            CapEdit::Fix(14, 0x00b9c70130044001), // MUX.v2i16 r7, r1.h11, r0^.h00, r4.h00 (Mesa: MUX.v2i16 r6, r1.h11, r0^.h00, r3.h00)
            CapEdit::Fix(15, 0x00b9c1010c444141), // MUX.v2i16 r1, r1^.h00, r1^.h11, r4^.h00 (Mesa: MUX.v2i16 r1, r1^.h00, r1^.h11, r3^.h00)
            CapEdit::Fix(16, 0x00a1c00000054546), // MKVEC.v2i16 r0, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r0, r5^.h0, r4^.h0)
            CapEdit::Fix(17, 0x00a1c10000054741), // MKVEC.v2i16 r1, r1^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r6^.h0)
            CapEdit::Fix(19, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
        ],
    );
}

/// deqp_loops_fs_inf_break, a mediump kept loop (docs/notes/mali-deqp-loops.md
/// section 10), step 2: `for (;;) { res = res.yzwx; if (i == ui_one) break; i++; }`, the lone `if (c) break;` the loop's terminator, the test as it is (`ICMP_OR.u32.eq`), the cap OR-ed by a `LSHIFT_OR`.
#[test]
fn deqp_loops_fs_inf_break_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_loop(
        td!("deqp_loops_fs_inf_break.vert"),
        td!("deqp_loops_fs_inf_break.frag"),
        td!("deqp_loops_fs_inf_break.expect.json"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            CapEdit::Add(9, 0x00b4c1011145c041), // LSHIFT_OR.i32 r1, r1^, 0x0.b00, r5^
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(17, 0x00a1c00010050440), // MKVEC.v2i16 r0, r0^.h1, r4.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3.h0)
            CapEdit::Fix(18, 0x48a1c10010058544), // MKVEC.v2i16.wait r1, r4^.h1, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h1, u2.w1.h0)
        ],
    );
}

/* ---- run-time vec4 array reads (#33) -------------------------------- */

/// The vec4 uniform arrays read at an int uniform's run-time index
/// (docs/notes/mali-uniform-types.md, mali-int-uniforms.md; plan #154
/// intbool-2): each pair through the link ([`check_linked_for`]: a varying
/// of such a read is convergent, loaded flat), every uniform word unset.
const UNITYPE_POPULATION: [(&str, &str, &str, &str); 3] = [
    /* case 100 (idxtex): the vertex stage's `vcols[vidx].rg`, `LSHIFT_OR`
     * by the table's byte 4, `LD_PKA.i64` after the look-up at the constant
     * coordinate (`TEX_SINGLE .32.rg.2d.zero`, both staging words the
     * FAU's 0.25 moved); the fragment stage's `fcols[fidx].ba`, `IADD_IMM
     * #0x8` then `LD_PKA.i64`, its look-up `.ba`, the flat `v_col.rg` loaded
     * after `ATEST` */
    ("100", td!("unitype_100.vert"), td!("unitype_100.frag"), td!("unitype_100.expect.json")),
    /* case 116 (uniidxe): the vertex stage's read is dead (uniidx_d.frag
     * reads no varying); the fragment stage's is uniidx_d's */
    ("116", td!("unitype_116.vert"), td!("unitype_116.frag"), td!("unitype_116.expect.json")),
    /* 116's vertex shader under a fragment shader that reads `v_color`:
     * `LD_PKA.i128` of the element, each lane stored `ffma(x, 0.0, x)`,
     * loaded flat */
    (
        "116v",
        include_str!("../../../../tools/shaders/es100/uniidx_e.vert"),
        td!("unitype_116v.frag"),
        td!("unitype_116v.expect.json"),
    ),
];

fn check_unitype(name: &str) {
    let (_, vs, fs, json) = UNITYPE_POPULATION.iter().find(|c| c.0 == name).expect("a member");
    check_linked_for(name, vs, fs, json);
}

#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn case_100_idxtex_is_byte_equal_to_mesa_26_2_1() {
    check_unitype("100");
}

#[test]
fn case_116_uniidxe_is_byte_equal_to_mesa_26_2_1() {
    check_unitype("116");
}

#[test]
fn unitype_116v_is_byte_equal_to_mesa_26_2_1() {
    check_unitype("116v");
}

/* ---- case 166: uniform arrays past the 32-row table (#33) ----------- */

/// Case 166 (fshprobe), its three fragment arms under one position-only
/// vertex shader (docs/notes/mali-ubo-rows.md): a mediump `vec4 u_p[64]`
/// (A) and `u_p[70]` (B), one block row an element (64 and 70 rows, past
/// the old 32), every read element pushed, none loaded; `vec4 u_w[4]` and
/// 16 samplers (C). The shim set no uniform value.
const UNITYPE_166_POPULATION: [(&str, &str, &str); 3] = [
    ("166a", td!("unitype_166a.frag"), td!("unitype_166a.expect.json")),
    ("166b", td!("unitype_166b.frag"), td!("unitype_166b.expect.json")),
    ("166c", td!("unitype_166c.frag"), td!("unitype_166c.expect.json")),
];

/// Arm `name` of case 166 against its reference: every region and fact,
/// no block kept for the frame (Mesa's `ubo_mask` bit 0 clear), so a later
/// change cannot start loading one.
fn check_unitype_166(name: &str) {
    let (_, fs, json) = UNITYPE_166_POPULATION.iter().find(|c| c.0 == name).expect("a member");
    check_program_for(name, td!("unitype_166.vert"), fs, json, false);
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("the fragment shader compiles");
    assert!(f.info.ubo.is_empty(), "{name}: a loaded block");
}

#[test]
fn unitype_166a_is_byte_equal_to_mesa_26_2_1() {
    check_unitype_166("166a");
}

#[test]
fn unitype_166b_is_byte_equal_to_mesa_26_2_1() {
    check_unitype_166("166b");
}

#[test]
fn unitype_166c_is_byte_equal_to_mesa_26_2_1() {
    check_unitype_166("166c");
}

/// The layout's rows: one per element of a mediump vec4 array (64 and 70
/// for case 166's arms, the element's two fp16 words at `2e`), up to
/// select.rs `MAX_LAYOUT_ROWS`; past it is the table's own refusal, not
/// the FAU's `UboFallback` (which a load of fp16 halves past the FAU keeps).
#[test]
fn a_mediump_array_takes_one_layout_row_an_element_up_to_the_table() {
    let rows = |src: &str| {
        store::with_scratch(|s| {
            let l = codegen::lower_source(SHC_STAGE_FRAGMENT, src.as_bytes(), &[], s).expect("the front end takes it");
            let text = s.alloc_str(src).expect("room");
            let prec = super::FsPrecision::of(&l.module, text, s).expect("the precision");
            let f = super::nir_fs::walk(&l.module, s, prec).expect("the walk");
            let ubo = super::select::UboLayout::fs16(&l.module, &f.nir, &|_| false)?;
            Ok::<_, MaliError>((ubo.rows(), ubo.bytes(), ubo.as_slice().iter().map(|r| r.word).collect::<Vec<_>>()))
        })
        .expect("the scratch arena is free")
    };
    let (n, bytes, words) = rows(td!("unitype_166a.frag")).expect("64 rows");
    assert_eq!((n, bytes, words[63]), (64, 512, 126));
    let (n, bytes, words) = rows(td!("unitype_166b.frag")).expect("70 rows");
    assert_eq!((n, bytes, words[69]), (70, 560, 138));
    let (n, _, _) = rows("precision mediump float; uniform vec4 a[255]; void main(){ gl_FragColor = a[0] + a[254]; }")
        .expect("255 rows");
    assert_eq!(n, 255);
    let two = "precision mediump float; uniform vec4 a[200]; uniform vec4 b[100];
               void main(){ gl_FragColor = a[199] + b[99]; }";
    assert_eq!(rows(two).err(), Some(MaliError::UboRowsFull));
    assert_eq!(gap(SHC_STAGE_FRAGMENT, two), MaliError::UboRowsFull);
    /* a block the program loads keeps every row of its layout for the
     * frame (once 32: `loaded_blocks_of_more_than_32_rows_are_kept`) */
    let loaded = "precision mediump float; uniform vec4 c[40]; uniform int i; void main(){ gl_FragColor = c[i]; }";
    assert_eq!(compile_alone(SHC_STAGE_FRAGMENT, loaded).expect("compiles").info.ubo.len(), 41);
    assert_eq!(gap(SHC_STAGE_VERTEX, &fp16_uniforms_past_the_fau()), MaliError::UboFallback);
}

/// A block the program loads from a run-time array index keeps every row of
/// its layout for the frame (select.rs `MAX_UBO_ROWS`, once 32 and then
/// `UboRowsFull`): a mediump `vec4 c[40]` read at `c[i]` (41 rows, one an
/// element and `i`), and a vertex shader of 40 float uniforms beside a
/// `float w[4]` read at `w[i]` (42 rows: the vertex layout makes one row a
/// uniform, or a struct member as dEQP-GLES2 light_amount's lights).
#[test]
fn loaded_blocks_of_more_than_32_rows_are_kept() {
    let fs = "precision mediump float; uniform vec4 c[40]; uniform int i; void main(){ gl_FragColor = c[i]; }";
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("compiles");
    assert_eq!(f.info.ubo.len(), 41);
    let decls: String = (0..40).map(|k| format!("uniform float u{k}; ")).collect();
    let sum: String = (0..40).map(|k| format!(" + u{k}")).collect();
    let vs = format!(
        "{decls}uniform float w[4]; uniform int i; attribute vec4 p; void main(){{ gl_Position = p * (w[i]{sum}); }}"
    );
    let v = compile_alone(SHC_STAGE_VERTEX, &vs).expect("compiles");
    assert_eq!(v.info.ubo.len(), 42);
    /* one block from word 0 up, as the frame takes it (frame.rs check_draw) */
    let mut next = 0;
    for r in v.info.ubo {
        assert_eq!(r.word, next);
        next += r.words();
    }
    assert_eq!(next, 45);
}

/* ---- 2D array textures (#33) ---------------------------------------- */

/// Case 42 (es3array): `textureSize` of a `sampler2DArray` (`LD_PKA.i64` of
/// the descriptor, `U16_TO_U32` of its halves plus one, `ICMP_OR.v2u16`
/// null test, `CSEL`), a look-up at `vec3(uv, layer)` (`TEX_SINGLE .rgb
/// .2d.array_enable.computed`, the layer `F16_TO_F32` of its half) and a
/// `texelFetch` at `int(layer)` (`TEX_FETCH .a.2d.array_enable`), the
/// colour `vec4(t.rgb, f.a)`. The shim set no uniform value.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn case_42_es3array_is_byte_equal_to_mesa_26_2_1() {
    check_program_for(
        "42",
        include_str!("../../../../tools/shaders/es300/cube.vert"),
        include_str!("../../../../tools/shaders/es300/array.frag"),
        td!("intbig_case42.expect.json"),
        false,
    );
}

/// The same program recorded for the texture study with gl_ref.py's
/// uniform values (texmore_206_array, `--uniform-values --levels 3`).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn texmore_206_array_is_byte_equal_to_mesa_26_2_1() {
    check_program(td!("texmore_206_array.vert"), td!("texmore_206_array.frag"), td!("texmore_206_array.expect.json"));
}

/// Case 46 (es3size): `textureSize` of a 2D texture and of a 2D array in a
/// highp shader with no look-up (nir_fs.rs `Fs::tex_size`; docs/notes/
/// mali-texture-lookups.md 2): the 2D texture's size flattened to `CSEL`s
/// of the null test, the array's kept as a branch around the layer count's
/// `LD_PKA.i16` at byte 0x38, the two descriptors at indices 0 and 1, each
/// integer `S32_TO_F32` then `FMA` by the pushed 1/255. The fragment shader
/// reads no varying, so the program's vertex shader has no varying program.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn texmore_46_is_byte_equal_to_mesa_26_2_1() {
    check_program_for("46", td!("texmore_46.vert"), td!("texmore_46.frag"), td!("texmore_46.expect.json"), false);
}

/// Case 48 (es3vol): a `highp sampler3D` read by `texture` (`TEX_SINGLE
/// .32.r.3d.computed`), `textureLod(.., 0.0)` (`.3d.zero`) and `texelFetch`
/// (`TEX_FETCH .32.b.3d` at `ivec3(0, 0, int(zz * float(sz.z)))`), its
/// `textureSize` read at the depth alone (`LD_PKA.i16` of the null test's
/// half, the branch around the depth's `LD_PKA.i16` at byte 0x1C); the
/// look-ups in the colour constructor's order, the grafted `a` and `f`
/// after the `texture` named first (nir_fs.rs `order_keys`). Drawn with
/// `--uniform-values` (`zz` = 32).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn texmore_48_is_byte_equal_to_mesa_26_2_1() {
    check_program(td!("texmore_48.vert"), td!("texmore_48.frag"), td!("texmore_48.expect.json"));
}

/// Case 206's volume: the program of texmore_48 over a 3-level chain
/// (`--levels 3`; the same words, the descriptors differ).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn texmore_206_vol_is_byte_equal_to_mesa_26_2_1() {
    check_program(td!("texmore_206_vol.vert"), td!("texmore_206_vol.frag"), td!("texmore_206_vol.expect.json"));
}

/* ---- chains and algebraic folds (plan #154 chains, #33) -------------- */

/// One reference pair of tools/mali/testdata by its name: (name, VS, FS,
/// expect.json).
macro_rules! pair {
    ($n:literal) => {
        (
            $n,
            include_str!(concat!("../../../../tools/mali/testdata/", $n, ".vert")),
            include_str!(concat!("../../../../tools/mali/testdata/", $n, ".frag")),
            include_str!(concat!("../../../../tools/mali/testdata/", $n, ".expect.json")),
        )
    };
}

/// The uniform words Mesa pushes (select.rs `UboLayout::load_of`, fau.rs
/// `push_ubo`), each pair through the link ([`check_linked`]) against its
/// drm-shim reference drawn with `--uniform-values`: a load from its first
/// word up to the last one read, split where its offset's alignment is
/// smaller than its bytes, and an array element's or a matrix column's
/// words each alone. A highp vec4 at byte 0 read at `.z` (three words), at
/// byte 4 after a float (bytes 8-15), at byte 8 after a vec2 (bytes
/// 16-23); a vec4 array's `u[1].z`; a vec3's `.y`; `.y` and `.w`; case
/// 80's chain (lanes y-w of `u_k`, four words); mediump lanes z and w in a
/// sum, a look-up's product, a discard's compare and a kept branch's
/// (issue #4569 b: `u2.w1`, not `u2.w0`); and the vertex stage's: a vec4's
/// `.z`, one after a float and one after a vec2, a mat4's `m[1].z` alone, a
/// whole column with `m[0].x`, an array element's `.z`.
const UNILOAD_POPULATION: [(&str, &str, &str, &str); 18] = [
    pair!("uniload_fs_vec4z"),
    pair!("uniload_fs_float_vec4z"),
    pair!("uniload_fs_vec2_vec4w"),
    pair!("uniload_fs_array_z"),
    pair!("uniload_fs_vec3y"),
    pair!("uniload_fs_vec4yw"),
    pair!("uniload_fs_chain80"),
    pair!("uniload_fs16_vec4zw"),
    pair!("uniload_fs16_tex_vec4w"),
    pair!("uniload_fs16_discard_w"),
    pair!("uniload_fs16_discard_vuw"),
    pair!("uniload_fs16_branch_w"),
    pair!("uniload_vs_vec4z"),
    pair!("uniload_vs_float_vec4z"),
    pair!("uniload_vs_vec2_vec4w"),
    pair!("uniload_vs_mat4z"),
    pair!("uniload_vs_mat4col"),
    pair!("uniload_vs_array_z"),
];

#[test]
fn the_uniform_loads_push_mesa_s_words() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in UNILOAD_POPULATION {
        let r = std::panic::catch_unwind(|| {
            check_linked(vs, fs, json);
        });
        if let Err(e) = r {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), UNILOAD_POPULATION.len(), failed.join("\n"));
}

/// A `-0.0` constant (issue #4569 a), each pair through the link against
/// its drm-shim reference (`--uniform-values`): in a compare it is `0.0`
/// (glsl.rs `neg_zero_compares`, nir_opt_algebraic.py:771-776), on either
/// side of `<`, `<=`, `>`, `>=` and `==` in a discard, against a uniform,
/// in a highp discard and select, in a vertex select and around a kept
/// branch, `-0.0 == x` turned round to `x == 0.0`. A sum with it is the
/// other value (:237), and stored it stays `-0.0` (mediump and highp):
/// guards.
const NEGZERO_POPULATION: [(&str, &str, &str, &str); 15] = [
    pair!("negzero_discard_lt"),
    pair!("negzero_discard_le"),
    pair!("negzero_discard_gt"),
    pair!("negzero_discard_ge"),
    pair!("negzero_discard_eq"),
    pair!("negzero_discard_first_eq"),
    pair!("negzero_discard_first_lt"),
    pair!("negzero_discard_uniform"),
    pair!("negzero_highp_discard"),
    pair!("negzero_highp_select"),
    pair!("negzero_vs_select"),
    pair!("negzero_branch"),
    pair!("negzero_sum"),
    pair!("negzero_store"),
    pair!("negzero_highp_store"),
];

#[test]
fn a_negative_zero_is_mesa_s_in_every_route() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in NEGZERO_POPULATION {
        let r = std::panic::catch_unwind(|| {
            check_linked(vs, fs, json);
        });
        if let Err(e) = r {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), NEGZERO_POPULATION.len(), failed.join("\n"));
}

/// A product with a negated literal (issue #4575), each pair through the
/// link against its drm-shim reference (`--uniform-values`): `x * -c` is
/// `fneg(fmul(c, x))` (glsl.rs `Tree::neg_products`,
/// nir_opt_algebraic.py:2387): mediump by -3.0, -2.0, -0.5 and -0.0 (the
/// colour's lanes -0.0), then by a uniform; highp alone and in a sum; the
/// vertex stage's position by -3.0 alone and in a sum, a varying by -2.0;
/// and a negated position's lanes, whose fneg moves into the viewport
/// transform (nir.rs `Nir::alu`). Guards that were equal: `* -1.0` (an
/// fneg), a constant vector with a negative lane, `-x * 3.0`, a negated w.
/// The literal first, `-3.0 * a2` (negmul_first: the operand moved over the
/// fneg's place, glsl.rs `Tree::hoist_operand`).
const NEGMUL_POPULATION: [(&str, &str, &str, &str); 20] = [
    pair!("negmul_mediump"),
    pair!("negmul_mediump_two"),
    pair!("negmul_mediump_half"),
    pair!("negmul_mediump_zero"),
    pair!("negmul_then_uniform"),
    pair!("negmul_highp"),
    pair!("negmul_highp_sum"),
    pair!("negmul_vs"),
    pair!("negmul_vs_sum"),
    pair!("negmul_vs_varying"),
    pair!("negmul_vs_neg"),
    pair!("negmul_vs_negxy"),
    pair!("negmul_vs_xy"),
    pair!("negmul_vs_w"),
    pair!("negmul_mediump_one"),
    pair!("negmul_mediump_vector"),
    pair!("negmul_mediump_negvalue"),
    pair!("negmul_vs_negw"),
    pair!("negmul_first"),
    /* a product of a product, `(a2 * 3.0) * u` (glsl.rs `Tree::neg_chain`) */
    pair!("negmul_three"),
];

#[test]
fn a_product_with_a_negated_literal_is_mesa_s() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in NEGMUL_POPULATION {
        let r = std::panic::catch_unwind(|| {
            check_linked(vs, fs, json);
        });
        if let Err(e) = r {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), NEGMUL_POPULATION.len(), failed.join("\n"));
    /* the vertex stage's literal first: `fmul(fneg(a), b)` gives
     * `fneg(fmul(a, b))` for either order of the operands
     * (nir_opt_algebraic.py:2387, a commutative match), so `-3.0 *
     * a_position` is negmul_vs's `a_position * -3.0` word for word */
    let (_, _, fs, json) = pair!("negmul_vs");
    check_linked("attribute highp vec4 a_position; void main() { gl_Position = -3.0 * a_position; }", fs, json);
}

/// The negated-literal products that compiled on main to words that are
/// not Mesa's and have no transcription yet, refused by name: a mediump
/// sum (`a2 * -3.0 + 0.25`, the fused negation's operand form). Its
/// reference is kept.
#[test]
fn a_negated_literal_product_without_a_transcription_is_refused() {
    let (name, vs, fs, json) = pair!("negmul_mediump_sum");
    refused_or_compared(name, vs, fs, json);
}

/// A mediump discard that compares two varying lanes, of one varying
/// (`v.y < v.x`, `v.y >= v.x`) or of two (`v.x < w.x`): Mesa compares the
/// fp32 lanes (`DISCARD.f32.lt r1^, r0^`, 8 words), ours narrowed both
/// and compared the halves (10 words) on main. Refused by name until the
/// rule is transcribed (issue #4569 c); the references are kept. A highp
/// shader's (no narrowing) is byte-equal.
#[test]
fn a_mediump_discard_of_two_varying_lanes_is_refused() {
    for (name, vs, fs, json) in
        [pair!("discard16_two_lanes"), pair!("discard16_two_lanes_ge"), pair!("discard16_two_varyings")]
    {
        refused_or_compared(name, vs, fs, json);
    }
    let (_, vs, fs, json) = pair!("discard_highp_two_lanes");
    check_linked(vs, fs, json);
}

/// A compare of a negated value with a constant (glsl.rs
/// `Tree::neg_compares`, nir_opt_algebraic.py:765-770): `-x < c` is `-c <
/// x`, `-x == c` is `x == -c`. Each pair through the link against its
/// drm-shim reference (`--uniform-values`): mediump discards of a varying
/// lane on either side, of a uniform lane and with `==` (refused on main,
/// as `DiscardForm`), highp discards with `<` and `>=` and a highp select
/// (other words on main), and `if (-u.x > 0.5)` around a kept branch
/// (other words on main).
const NEGCMP_POPULATION: [(&str, &str, &str, &str); 8] = [
    pair!("negcmp_discard"),
    pair!("negcmp_discard_first"),
    pair!("negcmp_discard_uniform"),
    pair!("negcmp_discard_eq"),
    pair!("negcmp_highp_discard"),
    pair!("negcmp_highp_discard_ge"),
    pair!("negcmp_highp_select"),
    pair!("negcmp_branch"),
];

#[test]
fn a_compare_of_a_negated_value_with_a_constant_is_mesa_s() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in NEGCMP_POPULATION {
        let r = std::panic::catch_unwind(|| {
            check_linked(vs, fs, json);
        });
        if let Err(e) = r {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), NEGCMP_POPULATION.len(), failed.join("\n"));
    /* the literal read by another value too (`vec4(0.5)`): it cannot be
     * negated in place, and main's words were not Mesa's */
    let (name, vs, fs, json) = pair!("negcmp_vs_shared");
    refused_or_compared(name, vs, fs, json);
}

/// A product with a negated literal read by `clamp(x, 0.0, 1.0)` alone:
/// Mesa's guard on the fneg rule is `is_used_by_non_fsat`
/// (nir_search_helpers.h:477-492), and with the `fsat`'s `fmax` still in
/// the program the rule fires, but nir_opt_algebraic.py:1105 turns
/// `fsat(fneg(fmul(a, b)))` back into `fsat(fmul(fneg(a), b))`: the product
/// as written (glsl.rs `Tree::fsat_of`). `clamp(a2 * -2.0, ..)`,
/// `clamp(a2 * -1.0, ..)` and `min(max(a2 * -3.0, 0.0), 1.0)` (highp) are
/// byte-equal
/// (the first two were refused at 72d17d74f, equal on main). Refused
/// ([`MaliError::ArithConstant`]): `max(min(.., 1.0), 0.0)`, whose words
/// left alone are not Mesa's, and a second product of the same literal
/// read by more than the clamp (one value in Mesa).
#[test]
fn a_negated_literal_product_read_by_fsat_alone_is_left_as_written() {
    for (name, vs, fs, json) in [pair!("negsat_clamp"), pair!("negsat_clamp_one"), pair!("negsat_maxmin")] {
        let r = std::panic::catch_unwind(|| check_linked(vs, fs, json));
        assert!(r.is_ok(), "{name}");
    }
    for (name, vs, fs, json) in [pair!("negsat_minmax"), pair!("negsat_twice")] {
        refused_or_compared(name, vs, fs, json);
    }
}

/// A negated vector literal whose lanes differ and one of which is 0.0 or
/// 1.0 (`a2 * -vec2(1.0, 2.0)`, `a2 * -vec2(0.0, 2.0)`): in a highp
/// fragment shader Mesa folds those lanes and ours does not (other words at
/// 72d17d74f and on main), refused ([`MaliError::ArithConstant`]); in a
/// mediump fragment shader and in the vertex stage the rewrite is
/// byte-equal, as is a highp vector without such a lane.
#[test]
fn a_negated_vector_literal_with_a_lane_mesa_folds_is_refused_where_it_differs() {
    for (name, vs, fs, json) in [pair!("negmul_highp_lanes_one"), pair!("negmul_highp_lanes_zero")] {
        refused_or_compared(name, vs, fs, json);
    }
    for (name, vs, fs, json) in [
        pair!("negmul_mediump_lanes_one"),
        pair!("negmul_mediump_lanes_zero"),
        pair!("negmul_vs_lanes"),
        pair!("negmul_highp_vector"),
    ] {
        let r = std::panic::catch_unwind(|| check_linked(vs, fs, json));
        assert!(r.is_ok(), "{name}");
    }
}

/// A `-0.0` constant two compares read (`vec2(-0.0).x` in `<`, then
/// `vec2(-0.0).y == a2.y`): each compare decides on the constant as
/// written, so the `==` still turns round to `a2.y == 0.0`
/// (glsl.rs `Tree::neg_zero_compares`; at 72d17d74f the first rewrote the
/// constant in place and the second missed its turn). Byte-equal. A
/// `-0.0` one compare reads through a variable (`const float z = -0.0;`, a
/// local, a local also stored to the colour) is the compare's 0.0, as
/// copy propagation hands it to the rule: byte-equal (plan #377, constop).
/// A `const vec2` two compares read is refused by name
/// ([`MaliError::NegZeroShared`]): its compares stand otherwise than Mesa's.
#[test]
fn a_shared_negative_zero_turns_each_compare_or_is_refused() {
    for (name, vs, fs, json) in [
        pair!("negzero_shared_lt_eq"),
        pair!("negzero_shared_eq_eq"),
        pair!("negzero_const"),
        pair!("negzero_local_store"),
        pair!("negzero_local"),
    ] {
        let r = std::panic::catch_unwind(|| check_linked(vs, fs, json));
        assert!(r.is_ok(), "{name}");
    }
    let (name, vs, fs, json) = pair!("negzero_const_vector");
    refused_or_compared(name, vs, fs, json);
}

/// A mediump fragment shader's `mat2` and `mat3` uniforms are laid out one
/// row a column (select.rs `UboLayout::fs16`, deqp_unitype_fsmat2_mediump
/// and deqp_unitype_fsmat3_mediump: a mat2 column one fp16 word, a mat3's
/// two, its third half alone with a zero pad half): a column's aligned pair
/// is one word of the push.
#[test]
fn a_mediump_fragment_matrix_uniform_is_laid_out_one_row_a_column() {
    for t in ["mat2", "mat3"] {
        let src = format!(
            "precision mediump float; uniform {t} m; varying vec2 a2; void main() {{ gl_FragColor = vec4(a2 + m[1].xy, 0.0, 1.0); }}"
        );
        assert!(compile_alone(SHC_STAGE_FRAGMENT, &src).is_ok(), "{t}");
    }
}

/// The products the `fsat` guard does not take, outside its measured
/// forms (a highp fragment shader's product of one or two lanes): refused
/// as [`MaliError::ArithConstant`], as at 72d17d74f. Each compiled at
/// 4f08f41e5 with other words than Mesa 26.2.1's, or was refused under
/// another name: a vertex position's clamp (28 words, Mesa 27: Mesa drops
/// the 1/w clamp's `FMAX`), its `.xy` (refused as `PositionLane`), a highp
/// vec3 (Mesa loads the varying as v4, ours v3), and a product stored to a
/// local that two clamps read (Mesa folds the clamp into the `FMA`).
#[test]
fn a_negated_literal_clamp_outside_the_measured_forms_is_refused() {
    for (name, vs, fs, json) in
        [pair!("negsat_vs_clamp"), pair!("negsat_vs_clamp_xy"), pair!("negsat_vec3"), pair!("negsat_local")]
    {
        refused_or_compared(name, vs, fs, json);
    }
}

/// A `-0.0` that folds from other values in a compare: `-z` of a local
/// `float z = 0.0` is the local itself, +0.0, as Mesa's rule makes it
/// (glsl.rs `Tree::plus_zero`; byte-equal, highp select and mediump
/// discard, both `0x0.neg` at 4f08f41e5). A product of literals that folds
/// to -0.0 (`-1.0 * 0.0`) is the compare's 0.0 too: byte-equal (plan #377,
/// constop). A vector of -0.0 lanes (`lessThan(a2, vec2(-0.0, -0.0))`) has
/// no +0.0 at the compare: refused ([`MaliError::NegZeroShared`]), other
/// words at 4f08f41e5.
#[test]
fn a_negative_zero_folded_from_other_values_is_mesa_s_or_refused() {
    for (name, vs, fs, json) in
        [pair!("negzero_neg_local"), pair!("negzero_neg_local_mediump"), pair!("negzero_folded")]
    {
        let r = std::panic::catch_unwind(|| check_linked(vs, fs, json));
        assert!(r.is_ok(), "{name}");
    }
    let (name, vs, fs, json) = pair!("negzero_vector");
    refused_or_compared(name, vs, fs, json);
}

/// A `-x` in a compare whose `x` the -0.0 rule folds exactly since it
/// computes NIR's constant folding (glsl.rs `Tree::exact_lane`):
/// `-abs(0.0)`, `-min(0.0, 1.0)`, `-float(k)` of a `const int`. NIR folds
/// each to -0.0 and nir_opt_algebraic.py:771-776 makes it 0.0: Mesa's
/// words.
#[test]
fn a_negated_operand_the_zero_rule_folds_exactly_is_mesa_s() {
    for (name, vs, fs, json) in [pair!("negzero_abs"), pair!("negzero_min"), pair!("negzero_int")] {
        let r = std::panic::catch_unwind(|| check_linked(vs, fs, json));
        assert!(r.is_ok(), "{name}");
    }
}

/// A `-x` in a compare whose `x` is a local stored in an unrolled loop:
/// the -0.0 rule cannot fold it. NIR folds it to -0.0 and
/// nir_opt_algebraic.py:771-776 makes it 0.0; at c43649b30 it kept
/// `0x0.neg`. Refused by name ([`MaliError::NegZeroShared`]): the rule
/// passes only operands it can fold or can show are no constant.
#[test]
fn a_negated_operand_the_zero_rule_cannot_fold_is_refused() {
    let (name, vs, fs, json) = pair!("negzero_loop_store");
    refused_or_compared(name, vs, fs, json);
}

/// The `-x` compares the -0.0 rule folds since it reads `float()` of a
/// literal (`-float(false)`) and a local's reaching store in `main`'s own
/// block (a local stored twice, highp and mediump; a lane stored twice):
/// Mesa's words, the compare against `0x0`.
#[test]
fn a_negated_operand_folded_through_a_reaching_store_is_mesa_s() {
    for (name, vs, fs, json) in [
        pair!("negzero_bool"),
        pair!("negzero_two_stores"),
        pair!("negzero_two_stores_mediump"),
        pair!("negzero_lane_two_stores"),
    ] {
        let r = std::panic::catch_unwind(|| check_linked(vs, fs, json));
        assert!(r.is_ok(), "{name}");
    }
}

/// A local an unrolled loop stores from itself (`z = -z;`, `z = z *
/// -1.0;`, once or three times, highp and mediump): Mesa unrolls the loop,
/// folds `z` to -0.0 and compares with 0.0 (nir_opt_algebraic.py:771-776).
/// glsl.rs `Tree::fold` runs the local's stores to a fixed point, so the
/// self-read is what the earlier stores make (0.0, then -0.0), and the
/// compare is refused by name ([`MaliError::NegZeroShared`]); at eb11186b0
/// the self-read was taken as no constant and each kept `0x0.neg`.
#[test]
fn a_loop_carried_negative_zero_is_refused() {
    for (name, vs, fs, json) in [
        pair!("negzero_loop_neg1"),
        pair!("negzero_loop_neg3"),
        pair!("negzero_loop_mul"),
        pair!("negzero_loop_neg1_mediump"),
    ] {
        refused_or_compared(name, vs, fs, json);
    }
}

/// A compare of a value that may fold to a constant (a select with a 0.0
/// arm, `a2.y > 0.5 ? a2.x : 0.0`) with `-0.0`. At eb11186b0 the "compare
/// of two constants" skip took it and kept `0x0.neg` (12 words, Mesa 11);
/// the skip now needs two constant expressions. With the operand made 0.0
/// it is still not Mesa's: Mesa folds the select into the compare
/// (`FCMP_AND.f32.lt.m1`), a rule not transcribed, so the -0.0 rule
/// refuses a compare whose other side may fold ([`MaliError::NegZeroShared`]).
#[test]
fn a_compare_of_a_maybe_constant_with_negative_zero_is_refused() {
    let (name, vs, fs, json) = pair!("negzero_select_zero");
    refused_or_compared(name, vs, fs, json);
}

/// The chain and fold population (docs/notes/mali-rebalance.md,
/// docs/notes/mali-algebraic-folds.md), each pair through the link
/// ([`check_linked`]) against its drm-shim reference: (name, VS, FS,
/// expect.json, drawn with `--uniform-values`). The chains of case 63
/// (matattr3/4: no rebalance, the matrix columns are array dereferences),
/// case 189's mods (the constant swap, `(8 * q) * b`) with its twin and
/// the two minimal references (`x * 1.0` dropped in NIR, `8 * q * b` kept),
/// the folds (a constant times a product with a constant, a dot product
/// by 1.0 and -1.0, the non-±1 control), case 192's programs whole,
/// sel_u_rebalance (a rebalanced constructor lane) and case 189's matrix
/// products by a constant vector (`vec3(0.5)` and `vec3(0.5, 0.5, 1.0)`:
/// the distributive law, the add-chain reassociation, nir_fs.rs `MatSum`).
const CHAIN_POPULATION: [(&str, &str, &str, &str, bool); 18] = [
    (
        "chain_matattr3",
        td!("chain_matattr3.vert"),
        td!("chain_matattr3.frag"),
        td!("chain_matattr3.expect.json"),
        false,
    ),
    (
        "chain_matattr4",
        td!("chain_matattr4.vert"),
        td!("chain_matattr4.frag"),
        td!("chain_matattr4.expect.json"),
        false,
    ),
    (
        "varyconst_63_matattr",
        td!("varyconst_63_matattr.vert"),
        td!("varyconst_63_matattr.frag"),
        td!("varyconst_63_matattr.expect.json"),
        false,
    ),
    (
        "chain_mulone_fs_mods",
        td!("chain_mulone_fs_mods.vert"),
        td!("chain_mulone_fs_mods.frag"),
        td!("chain_mulone_fs_mods.expect.json"),
        false,
    ),
    (
        "chain_min_mulone",
        td!("chain_min_mulone.vert"),
        td!("chain_min_mulone.frag"),
        td!("chain_min_mulone.expect.json"),
        false,
    ),
    (
        "chain_min_reassoc",
        td!("chain_min_reassoc.vert"),
        td!("chain_min_reassoc.frag"),
        td!("chain_min_reassoc.expect.json"),
        false,
    ),
    (
        "algfold_189_mods",
        td!("algfold_189_mods.vert"),
        td!("algfold_189_mods.frag"),
        td!("algfold_189_mods.expect.json"),
        true,
    ),
    (
        "algfold_constmul",
        td!("algfold_constmul.vert"),
        td!("algfold_constmul.frag"),
        td!("algfold_constmul.expect.json"),
        true,
    ),
    (
        "algfold_constfma",
        td!("algfold_constfma.vert"),
        td!("algfold_constfma.frag"),
        td!("algfold_constfma.expect.json"),
        true,
    ),
    (
        "algfold_constfma_ctl",
        td!("algfold_constfma_ctl.vert"),
        td!("algfold_constfma_ctl.frag"),
        td!("algfold_constfma_ctl.expect.json"),
        true,
    ),
    (
        "algfold_192_predlive",
        td!("algfold_192_predlive.vert"),
        td!("algfold_192_predlive.frag"),
        td!("algfold_192_predlive.expect.json"),
        true,
    ),
    (
        "algfold_192_coord",
        td!("algfold_192_coord.vert"),
        td!("algfold_192_coord.frag"),
        td!("algfold_192_coord.expect.json"),
        true,
    ),
    (
        "fsout_192_uni",
        include_str!("../../../../tools/shaders/gltest/position_only.vert"),
        include_str!("../../../../tools/shaders/gltest/predlive_fs_uni.frag"),
        td!("fsout_192_uni.expect.json"),
        true,
    ),
    (
        "fsout_192_coord",
        include_str!("../../../../tools/shaders/gltest/position_only.vert"),
        include_str!("../../../../tools/shaders/gltest/predlive_fs_coord.frag"),
        td!("fsout_192_coord.expect.json"),
        true,
    ),
    ("sel_u_rebalance", SEL_U_REBALANCE, TRI_FS, td!("sel_u_rebalance.expect.json"), true),
    (
        "algfold_189_half",
        td!("algfold_189_half.vert"),
        td!("algfold_189_half.frag"),
        td!("algfold_189_half.expect.json"),
        true,
    ),
    (
        "algfold_189_mulone",
        td!("algfold_189_mulone.vert"),
        td!("algfold_189_mulone.frag"),
        td!("algfold_189_mulone.expect.json"),
        true,
    ),
    /* `fneg(fneg(a))` is `a`, then the two adjacent scalar uniforms are one
     * vec2 load converted by one `V2F32_TO_V2F16` (nir_fs.rs
     * `uniform_vector`) */
    ("algfold_negneg", td!("algfold_negneg.vert"), td!("algfold_negneg.frag"), td!("algfold_negneg.expect.json"), true),
];

#[test]
fn the_chain_population_is_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json, values) in CHAIN_POPULATION {
        let r = std::panic::catch_unwind(|| {
            if values {
                check_linked(vs, fs, json);
            } else {
                check_linked_for(name, vs, fs, json);
            }
        });
        if let Err(e) = r {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), CHAIN_POPULATION.len(), failed.join("\n"));
}

/// The `attributes` table of an expect.json (`pan_ref_diff.py extract
/// --attributes`): each Attribute record's (format, buffer index).
fn attribute_records(json: &str) -> Vec<(String, u32)> {
    let t = after(json, "attributes").expect("an attributes table");
    let t = &t[..t.find(']').expect("the table's end")];
    t.split('}')
        .filter_map(|r| {
            let format = after(r, "format")?.split('"').nth(1)?.to_string();
            let buffer = after(r, "buffer")?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
            Some((format, buffer))
        })
        .collect()
}

/// Case 63 matattr (docs/notes/mali-builtin-inputs.md, "Case 63 matattr:
/// one attribute record per matrix column"): the mat4 pair drawn with every
/// column location bound (gl_ref.py `--mat-columns`). Both programs, and
/// one attribute record per column location read: record `i` is location
/// `i` and Mesa's Buffer index `i`, its format the column's four floats.
#[test]
fn other_63_matattr_is_byte_equal_to_mesa_26_2_1() {
    let json = td!("other_63_matattr.expect.json");
    let (v, _) = compile_linked(td!("other_63_matattr.vert"), td!("other_63_matattr.frag"));
    check_linked_for("other_63_matattr", td!("other_63_matattr.vert"), td!("other_63_matattr.frag"), json);
    assert_eq!(v.info.attributes, [(0, 0), (1, 1), (2, 2), (3, 3), (4, 4)]);
    /* `a_pos` and the mat4's columns are all four floats wide */
    let ours: Vec<(String, u32)> =
        v.info.attributes.iter().map(|&(_, rec)| ("RGBA32F RGBA".to_string(), u32::from(rec))).collect();
    assert_eq!(ours, attribute_records(json));
    assert_eq!(after(json, "attribute_buffers").expect("a buffer table").matches("\"size\"").count(), ours.len());
}

/// The attribute records of vertex stage `v` against Mesa's draw `json`:
/// numbered in location order, and as many Attribute descriptors as Mesa's
/// (the frame builder builds one per record up to the highest,
/// src/mali/backend.rs `vertex_attributes`). The old path lists every
/// record, so they are 0, 1, ... A program of the shader NIR path (feature
/// `mali-shader-nir`) lists the records its loads read: a record Mesa
/// numbers whose load a late fold removed (`vsattr_latefold*`) is a gap
/// below the highest, which the frame builder fills as Mesa's descriptor.
fn assert_attribute_records(name: &str, v: &Stage, json: &str) {
    let mut records = v.info.attributes.clone();
    records.sort_unstable();
    let recs: Vec<u8> = records.iter().map(|&(_, rec)| rec).collect();
    if v.info.program == 0 {
        let want: Vec<u8> = (0..records.len() as u8).collect();
        assert_eq!(recs, want, "{name}: records by location");
    } else {
        assert!(recs.windows(2).all(|w| w[0] < w[1]), "{name}: records by location: {recs:?}");
    }
    let descriptors = recs.last().map_or(0, |&r| usize::from(r) + 1);
    assert_eq!(descriptors, attribute_records(json).len(), "{name}: Mesa's Attribute descriptors");
}

/// The attribute index of a vertex shader's loads is Mesa's
/// (docs/notes/mali-builtin-inputs.md, "Attribute records"): the
/// locations a load reads where Mesa numbers them (`nir_recompute_io_bases`,
/// before the back end's late folds) are numbered in location order, and
/// attribute record `i` is the `i`-th of them. tools/mali/testdata/vsattr_*,
/// each drawn on the Mesa 26.2.1 drm-shim with `--uniform-values --attributes`
/// (gl_ref.py binds every declared attribute in declaration order):
/// - an unread attribute before (`_before`), between (`_between`) and
///   after (`_after`) the read ones, and two of them (`_twoholes`);
/// - an attribute read only by a local nothing uses (`_deadlocal`) and
///   only on a comma's discarded side (`_comma`);
/// - every attribute read (`_allread`);
/// - a mat2 of which only column 1 is read (`_matcol`, `--mat-columns`:
///   column 0's location is a hole);
/// - ES 3.00 locations against the declaration order and with holes
///   (`_es3_order`: `p` at 3 and `b` at 1 are records 1 and 0). gl_ref.py
///   cannot bind ES 1.00 attributes in another order;
/// - an attribute whose only use is a product by a vector of zeros of both
///   signs (`_latefold*`): its load goes in the back end, after the
///   numbering, so it keeps its record and its descriptor and the next
///   attribute's index counts it. A product by one zero in every lane
///   (`_earlyfold_negvec`, `vec4(-0.0)`) goes before the numbering: no
///   record. `_latefold_negfactor`, `((-d) * vec4(0.0, -0.0, 0.0, 0.0)) *
///   (-b)`: at the numbering the product is not an `fneg`, so the
///   product by `-b` is no `fmul(fneg(a), fneg(b))`;
/// - a constant times a vector of zeros of both signs (`_constfactor`):
///   no late fold, a constant reads no location.
///
/// Each program is the shim's to the byte along the draw's linked path,
/// and has as many attribute records as Mesa's draw has Attribute
/// descriptors.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn vertex_attribute_indices_count_the_locations_mesa_numbers() {
    let refs = testdata_references("vsattr_");
    assert!(!refs.is_empty());
    let mut failed = Vec::new();
    for (name, vs, fs, json) in &refs {
        if let Err(e) = try_compile_linked(vs, fs) {
            failed.push(format!("{name}: refused, {e:?}"));
            continue;
        }
        let Ok((v, _)) = std::panic::catch_unwind(|| check_linked(vs, fs, json)) else {
            failed.push(format!("{name}: not the shim's words"));
            continue;
        };
        assert_attribute_records(name, &v, json);
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// A late fold (the `vsattr_latefold*` of
/// [`vertex_attribute_indices_count_the_locations_mesa_numbers`]) that
/// makes a varying lane a lane of uniforms or a lane equal to another,
/// which our link then takes out of the vertex shader, is refused only
/// where the attribute numbering depends on it: that lane of the walk
/// without the late folds reads a location no output lane of the walk with
/// them reads (nir/build.rs `build`; docs/notes/mali-builtin-inputs.md,
/// "Attribute records"). A lane it makes a constant is stored and loaded,
/// the numbering the walk's without the late folds.
/// - Compiled, `d` read only in a lane made a constant: dEQP
///   `random.basic_expression.vertex.96` (`vec4(.., d, ..) * vec4(0.5,
///   -0.0, b, a)`): every lane stored, the constants too
///   (tests/mali_deqp_a/mali_deqp_attrnum.rs, basic_expression.vertex.19 byte-equal).
/// - Refused, `d` read only in such a lane: `u + d * vec4(0.0, -0.0, 0.0,
///   0.0)` (a lane of uniforms, which our link makes flat) and `w = b + d *
///   ..` after `v = b` (equal to `v`, so our link reads `w` from `v`). Mesa
///   keeps each lane a computed varying of its own and counts `d` (measured
///   on its drm-shim: a smooth `MOV` of the uniform, `w` stored apart).
/// - The factor of the folded zero is a uniform (`vslate_uniform`;
///   `vslate_v12`, the shape of dEQP `random.basic_expression.vertex.12`),
///   or an attribute the shader also reads in another lane, in
///   gl_Position or in gl_PointSize. No location depends on the fold, so
///   the program is the one the first walk gives: compiled (alone and
///   linked), with Mesa's
///   attribute records. A lane the fold makes a constant from an
///   attribute's lane is no constant to the link: stored computed and
///   loaded, as Mesa (gm2_arithconst_4; the zero lane of `b * vec4(1.0,
///   1.0, 0.0, 1.0)` below). Of a uniform's lane the fragment words are
///   not Mesa's (the propagated lane).
/// - `d`'s late fold beside a lane that a fold of two constants makes a
///   constant (`vslate_constlane`'s `w`): `d` is counted, and `w`'s lanes
///   refuse nothing, because no location depends on them.
#[test]
fn a_late_fold_is_refused_only_where_the_attribute_numbering_depends_on_it() {
    let linked = |vs: &str, fs: &str| try_compile_linked(vs, fs).map(|(v, _)| v);
    let fs = "precision mediump float; varying mediump vec4 v; void main() { gl_FragColor = v; }";
    let vertex_96 = "attribute vec4 p; const float e = -6.5 - float(7.0) * -1.0; attribute float d; \
        float c = float(float(-7.625)) + float(float(7.5)); attribute float a; attribute float b; \
        varying mediump vec4 v; void main() { gl_Position = p; \
        v = vec4(float(e) * 2.0, (float(d)), c * 2.0, float(c)); v = (v) * (vec4(0.5, -0.0, b, a)); }";
    let v = linked(vertex_96, fs).unwrap_or_else(|e| panic!("vertex.96: refused, {e:?}"));
    let (_, var) = vs_regions(&v);
    assert_eq!(var.iter().filter(|w| text(**w).starts_with("STORE")).count(), 4, "vertex.96: lanes stored");
    if let Err(e) = compile_alone(SHC_STAGE_VERTEX, vertex_96) {
        panic!("vertex.96 alone: refused, {e:?}");
    }
    for (decl, body, fs) in [
        ("uniform highp vec4 u;", "v = u + d * vec4(0.0, -0.0, 0.0, 0.0);", fs),
        (
            "attribute highp vec4 b; varying mediump vec4 w;",
            "v = b; w = b + d * vec4(0.0, -0.0, 0.0, 0.0);",
            "precision mediump float; varying vec4 v; varying vec4 w; void main(){ gl_FragColor = v + w; }",
        ),
    ] {
        let vs = format!(
            "attribute highp vec4 p; attribute highp vec4 d; varying mediump vec4 v; {decl} \
             void main(){{ gl_Position = p; {body} }}"
        );
        linked_refused_or_compiles(&vs, fs);
    }
    for read in [
        "gl_Position = p; v = b * vec4(1.0, 1.0, 0.0, 1.0);",
        "gl_Position = p + b; v = vec4(p.x, p.y, b.z, p.w) * vec4(1.0, 1.0, 0.0, 1.0);",
        "gl_Position = p; gl_PointSize = b.z; v = vec4(p.x, p.y, b.z, p.w) * vec4(1.0, 1.0, 0.0, 1.0);",
    ] {
        let vs =
            format!("attribute highp vec4 p; attribute highp vec4 b; varying mediump vec4 v; void main(){{ {read} }}");
        let v = linked(&vs, fs).unwrap_or_else(|e| panic!("{read}: refused, {e:?}"));
        let (_, var) = vs_regions(&v);
        assert_eq!(var.iter().filter(|w| text(**w).starts_with("STORE")).count(), 4, "{read}: the zero lane stored");
    }
    let refs = testdata_references("vslate_");
    assert!(!refs.is_empty());
    for (name, vs, fs, json) in &refs {
        /* the shader alone too, as `glCompileShader` builds it */
        if let Err(e) = compile_alone(SHC_STAGE_VERTEX, vs) {
            panic!("{name}: alone: refused, {e:?}");
        }
        let v = linked(vs, fs).unwrap_or_else(|e| panic!("{name}: refused, {e:?}"));
        assert_attribute_records(name, &v, json);
    }
}

/// `Nir::attribute_record` counts locations, not loads: `Nir::load` keeps
/// one node per location, but a second node of one location (pushed here
/// by hand) is still one bit of Mesa's `inputs` (nir_recompute_io_bases.c
/// sets a bit per location read), so the record above it stays 1.
#[test]
fn an_attribute_record_counts_each_location_read_once() {
    use super::nir::{Kind, Nir, NirNode, Val};
    let r = store::with_scratch(|s| {
        let mut vs = Nir::new(s).expect("a graph");
        let nd = NirNode { kind: Kind::Input { loc: 0, comps: 4 }, src: [Val::Undef; 3], bits: 32, width: 1 };
        for _ in 0..2 {
            vs.push_node(nd).expect("a node");
        }
        vs.load(Kind::Input { loc: 3, comps: 4 }).expect("the attribute");
        vs.counted = vs.inputs_read().expect("the locations");
        (vs.counted, vs.attribute_record(0), vs.attribute_record(3))
    })
    .expect("the scratch arena is free");
    assert_eq!(r, (0b1001, Ok(0), Ok(1)));
}

/// The corpus sources the chain references draw are the references'
/// own (byte copies).
#[test]
fn the_corpus_chain_sources_are_the_references() {
    let pairs = [
        (include_str!("../../../../tools/shaders/es100/matattr3.vert"), td!("chain_matattr3.vert")),
        (include_str!("../../../../tools/shaders/es100/matattr4.vert"), td!("chain_matattr4.vert")),
        (include_str!("../../../../tools/shaders/gltest/mulone_fs_mods.frag"), td!("chain_mulone_fs_mods.frag")),
    ];
    for (tree, reference) in pairs {
        assert_eq!(tree, reference);
    }
}

/// Case 184 (depchain: 48 `x*u_b+u_c` steps in 1, 2 and 4 chains, gl_test's
/// dep1/2/4_fs on position_only2.vert) against its drm-shim references
/// (`intbig_case184_dep*`, docs/notes/mali-int-and-size.md): dep4's final
/// `(x + y + z + w) * 0.25` is GLSL's rebalanced `(x + y) + (z + w)`, two
/// `FADD`s before the third.
#[test]
fn case_184_programs_are_byte_equal_to_mesa_26_2_1() {
    let vs = include_str!("../../../../tools/shaders/gltest/position_only2.vert");
    for (name, fs, json) in [
        ("dep1", include_str!("../../../../tools/shaders/gltest/dep1_fs.frag"), td!("intbig_case184_dep1.expect.json")),
        ("dep2", include_str!("../../../../tools/shaders/gltest/dep2_fs.frag"), td!("intbig_case184_dep2.expect.json")),
        ("dep4", include_str!("../../../../tools/shaders/gltest/dep4_fs.frag"), td!("intbig_case184_dep4.expect.json")),
    ] {
        check_offarm(name, vs, fs, json);
    }
}

/// The IR of `src` after the GLSL passes (glsl.rs).
fn glsl_passes_of(stage: u32, src: &str) -> Vec<ir::Op> {
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let l = codegen::lower_source(stage, src.as_bytes(), &[], s).expect("the front end takes it");
        match super::glsl::passes(&l.module, false, &|_| false, s).expect("the passes take it") {
            Some((instrs, _)) => instrs.to_vec(),
            None => l.module.instrs.to_vec(),
        }
    })
    .expect("the scratch arena is free")
}

/// The ALU operation and sources of value `v`.
fn alu_at(ir: &[ir::Op], v: ir::ValueId) -> Option<(AluOp, [ir::Src; 3])> {
    match ir.get(v.0 as usize) {
        Some(ir::Op::Alu(a, s)) => Some((*a, *s)),
        _ => None,
    }
}

/// `do_rebalance_tree`'s DSW on a left-leaning sum of four variables:
/// `((x + y) + z) + w` becomes `(x + y) + (z + w)`, the operand of a product
/// (dep4's last line); a whole right-hand side keeps its order (the
/// visitor does not handle it: opt_rebalance_tree.cpp:151-163); a sum with
/// two constants is no reduction (:208-217) and meets the constant swap.
#[test]
fn glsl_rebalances_the_trees_it_takes() {
    let fs = "precision highp float; uniform float a, b, c, d; void main(){ float x = a; float y = b; float z = c; \
              float w = d; x = x * a; y = y * b; z = z * c; w = w * d; float r = (x + y + z + w) * 0.25; \
              gl_FragColor = vec4(r, r, r, 1.0); }";
    let ir = glsl_passes_of(SHC_STAGE_FRAGMENT, fs);
    let (_, [sum, _, _]) = (0..ir.len())
        .filter_map(|i| alu_at(&ir, ir::ValueId(i as u32)))
        .find(|(a, s)| *a == AluOp::Fmul && matches!(ir[s[1].val.0 as usize], ir::Op::ConstF32(_)))
        .expect("the product by 0.25");
    let (op, [l, r, _]) = alu_at(&ir, sum.val).expect("the sum");
    assert_eq!(op, AluOp::Fadd);
    for half in [l, r] {
        let (op, [p, q, _]) = alu_at(&ir, half.val).expect("each half a sum");
        assert_eq!(op, AluOp::Fadd);
        assert!(matches!(ir[p.val.0 as usize], ir::Op::LoadLocal { .. }));
        assert!(matches!(ir[q.val.0 as usize], ir::Op::LoadLocal { .. }));
    }
    let _k = store::test_keep();
    store::with_scratch(|s| {
        /* stored whole: unchanged, compiled in the source's order */
        let whole = "precision highp float; uniform float a, b, c, d; void main(){ float s = a + b + c + d; \
                     gl_FragColor = vec4(s, s, s, 1.0); }";
        let l = codegen::lower_source(SHC_STAGE_FRAGMENT, whole.as_bytes(), &[], s).expect("the front end");
        assert!(super::glsl::passes(&l.module, false, &|_| false, s).expect("the passes").is_none());
        /* two constants: no rebalance; the swap makes them meet */
        let two = "precision highp float; uniform float a, b; void main(){ float s = (a + 1.0 + b + 2.0) * a; \
                   gl_FragColor = vec4(s, s, s, 1.0); }";
        let l = codegen::lower_source(SHC_STAGE_FRAGMENT, two.as_bytes(), &[], s).expect("the front end");
        let (instrs, _) = super::glsl::passes(&l.module, false, &|_| false, s)
            .expect("the passes")
            .expect("the constants reassociated");
        assert!(instrs.iter().any(|o| *o == ir::Op::ConstF32([3.0f32.to_bits(); 4])), "{instrs:?}");
    })
    .expect("the scratch arena is free");
}

/// Case 80's chain (other_80_matdyn.frag, docs/notes/mali-remaining-families.md
/// F1) without its run-time indexed reads: five terms read from matrix
/// locals, which the front end splits into one local per column.
const CHAIN_80: &str = "precision highp float; uniform vec4 u_k; void main() { \
                        mat2 m = mat2(u_k.x, u_k.y, u_k.z, u_k.w); mat2 s = m + m; mat2 d = 4.0 - m; \
                        mat2 q = 2.0 / m; mat2 n = -m; mat2 p = m++; \
                        float r = (s[1][1] + d[1][0] + q[0][1] + n[1][0] + 4.0 * p[1][0]) / 16.0; \
                        gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }";

/// A matrix local's column is an `ir_dereference_array`, which ends
/// `is_reduction` (opt_rebalance_tree.cpp:219-226): case 80's five-term
/// sum keeps the source's left-to-right order, `((((s11 + d10) + q01) +
/// n10) + 4 * p10) * (1 / 16)`, every leaf a column's load. A local of one
/// slot is still a leaf the tree takes ([`glsl_rebalances_the_trees_it_takes`]),
/// a second declaration of a name too (a shadow is no slot of the first).
#[test]
fn glsl_leaves_a_chain_of_matrix_local_columns_in_order() {
    let ir = glsl_passes_of(SHC_STAGE_FRAGMENT, CHAIN_80);
    let (_, [sum, _, _]) = (0..ir.len())
        .filter_map(|i| alu_at(&ir, ir::ValueId(i as u32)))
        .find(|(a, s)| *a == AluOp::Fmul && ir[s[1].val.0 as usize] == ir::Op::ConstF32([0.0625f32.to_bits(); 4]))
        .expect("the product by 1 / 16");
    let load = |s: ir::Src| matches!(ir[s.val.0 as usize], ir::Op::LoadLocal { index: None, .. });
    /* the last term, 4 * p10, then two sums whose right term is a load */
    let (op, [mut acc, last, _]) = alu_at(&ir, sum.val).expect("the sum");
    assert_eq!(op, AluOp::Fadd);
    assert!(alu_at(&ir, last.val).is_some_and(|(a, [k, p, _])| a == AluOp::Fmul
        && matches!(ir[k.val.0 as usize], ir::Op::ConstF32(_))
        && load(p)));
    for _ in 0..2 {
        let (op, [l, r, _]) = alu_at(&ir, acc.val).expect("a sum on the left");
        assert_eq!(op, AluOp::Fadd);
        assert!(load(r), "{ir:?}");
        acc = l;
    }
    /* s11 + d10: two loads */
    let (op, [l, r, _]) = alu_at(&ir, acc.val).expect("the first sum");
    assert_eq!(op, AluOp::Fadd);
    assert!(load(l) && load(r));
    /* a shadow of a one-slot local: a reduction (rebalanced) */
    let shadow = "precision highp float; uniform float a, b, c, d; void main(){ float x = a; x = x * a; \
                  { float x = b; float y = c; float z = d; float w = a; x = x * b; y = y * c; z = z * d; \
                  w = w * a; float r = (x + y + z + w) * 0.25; gl_FragColor = vec4(r, r, r, 1.0); } }";
    let ir = glsl_passes_of(SHC_STAGE_FRAGMENT, shadow);
    let (_, [sum, _, _]) = (0..ir.len())
        .filter_map(|i| alu_at(&ir, ir::ValueId(i as u32)))
        .find(|(a, s)| *a == AluOp::Fmul && ir[s[1].val.0 as usize] == ir::Op::ConstF32([0.25f32.to_bits(); 4]))
        .expect("the product by 0.25");
    let (_, [l, r, _]) = alu_at(&ir, sum.val).expect("the sum");
    assert!(alu_at(&ir, l.val).is_some_and(|(a, _)| a == AluOp::Fadd), "rebalanced: {ir:?}");
    assert!(alu_at(&ir, r.val).is_some_and(|(a, _)| a == AluOp::Fadd), "rebalanced: {ir:?}");
}

/// Mesa runs `do_rebalance_tree` after `lower_precision`
/// (glsl_parser_extras.cpp:2491, :2597-2610), and an `f2fmp` or `f2f32` in
/// a tree is an expression of another operation, so the tree is no
/// reduction (opt_rebalance_tree.cpp:201-257). Mesa's NIR of each pair,
/// drawn on the drm-shim (tools/mali/deqp_ref.sh; probes q8, q8h and q9 of
/// docs/notes/mali-precision-frontend.md section 5): `a + b + c + d` of
/// highp attributes is `(a + b) + (c + d)` at 32 bits (attr32); of mediump
/// uniforms, fp16 storage, `(a + b) + (c + d)` at 16 bits (uni16); of four
/// mediump varyings in a mediump fragment shader, each read narrowed,
/// `((a + b) + c) + d` (fsvary); of four mediump attributes, each read
/// narrowed, `((a + b) + c) + d` at 16 bits (attr16, probe q8: the vertex
/// walk's fp16 sum of attribute lanes, alu16.rs `vs_attr_sum16`). These
/// four are byte-equal.
#[test]
fn glsl_rebalances_only_a_tree_without_a_conversion() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in
        [pair!("prec_rebal_attr32"), pair!("prec_rebal_uni16"), pair!("prec_rebal_fsvary"), pair!("prec_rebal_attr16")]
    {
        if let Err(e) = std::panic::catch_unwind(|| check_program(vs, fs, json)) {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "differ:\n{}", failed.join("\n"));
}

/// The probe trees the passes leave as Mesa's. attr16 (q8): four mediump
/// attributes, `((a + b) + c) + d`, each read narrowed, at 16 bits, now
/// byte-equal (the test above). local16 (q9): four 16-bit locals, read
/// twice each, `(ma + mb) + (mc + md)` at 16 bits, and `ma * mb` a 32-bit
/// `fmul` of the attributes (the late mediump rule), whose words still
/// differ: the vertex walk builds its sums at 32 bits. Pinned so that a fix
/// of the walk moves it to the test above.
#[test]
fn glsl_leaves_the_probe_trees_mesa_s_but_the_walk_differs() {
    /* the sum's root: its last `fadd`, which no `fadd` reads */
    let root = |src: &str| {
        let ir = glsl_passes_of(SHC_STAGE_VERTEX, src);
        let sum = (0..ir.len())
            .rev()
            .map(|i| ir::ValueId(i as u32))
            .find(|&v| alu_at(&ir, v).is_some_and(|(a, _)| a == AluOp::Fadd))
            .expect("the sum");
        (ir, sum)
    };
    let (ir, sum) = root(td!("prec_rebal_attr16.vert"));
    let input = |s: ir::Src| matches!(ir[s.val.0 as usize], ir::Op::LoadInput { .. });
    let (_, [l, r, _]) = alu_at(&ir, sum).expect("the sum");
    assert!(input(r), "d last: {ir:?}");
    let (_, [l, r, _]) = alu_at(&ir, l.val).expect("(a + b) + c");
    assert!(input(r), "c next: {ir:?}");
    let (_, [l, r, _]) = alu_at(&ir, l.val).expect("a + b");
    assert!(input(l) && input(r), "{ir:?}");
    let (ir, sum) = root(td!("prec_rebal_local16.vert"));
    let (op, [l, r, _]) = alu_at(&ir, sum).expect("the sum");
    assert_eq!(op, AluOp::Fadd);
    for half in [l, r] {
        assert!(alu_at(&ir, half.val).is_some_and(|(a, _)| a == AluOp::Fadd), "rebalanced: {ir:?}");
    }
    let (name, vs, fs, json) = pair!("prec_rebal_local16");
    /* the shader NIR path (feature `mali-shader-nir`) takes the program and
     * builds the sums at 16 bits, as Mesa: byte-equal there */
    if cfg!(mali_snir) {
        check_program(vs, fs, json);
    }
    /* the vertex walk's own words */
    let _old = OldPathAlone::hold();
    let Err(e) = std::panic::catch_unwind(|| check_program(vs, fs, json)) else {
        panic!("{name}: byte-equal now; move it to the test above")
    };
    let m = e.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(m.starts_with("vs.varying: "), "{name}: {m}");
}

/// #12009: a value of no known class that no output reads asks no
/// precision question. In `acos(atan(v))` of the mediump varying `v`,
/// which holds a constant, `atan(v)` is not known to vary, so the front end
/// records no class for acos's argument (lower.rs `full_width_args`). In
/// prec_dead_unknown_vs the value goes to `b`, which `b = p` replaces
/// before any read: Mesa's `nir_lower_vars_to_ssa` leaves the first store
/// no use and `nir_opt_dce` drops it with both calls (the pair is Mesa's,
/// drawn on the drm-shim with tools/mali/deqp_ref.sh), and the vertex walk
/// builds nothing for it (nir.rs `vs_ir_live`). Where an output reads the
/// value it stays refused: stored as it is, after a store of one lane, after
/// a store in an `if`, or copied before the store that replaces it.
#[test]
fn a_dead_value_of_no_known_class_is_not_refused() {
    let (_, vs, fs, json) = pair!("prec_dead_unknown_vs");
    check_program(vs, fs, json);
    let head = "attribute vec4 p; varying mediump vec4 v; void main(){ gl_Position = p; \
                v = atan(vec4(0.0, 1.0, 0.0, 1.5)); vec4 b = acos(atan(v)); ";
    for tail in ["v = b; }", "b.x = 0.5; v = b; }", "if (p.x > 0.0) b = p; v = b; }", "vec4 c = b; b = p; v = c; }"] {
        refused_or_compiles(SHC_STAGE_VERTEX, &format!("{head}{tail}"));
    }
}

/// The chain's program in NIR's order (docs/notes/mali-remaining-families.md
/// F1, other_80_matdyn.expect.json words 42-51): `4 - z` first, then
/// `s11`, `frcp(y)` and `ffma(2.0, rcp, ..)`, `- z`, `ffma(4.0, z, ..)` and
/// the product by 1 / 16. `s11 = w + w` is `fmul(w, 2.0)`
/// (nir_opt_algebraic.py:274), fused: `FMA.f32 .., u3.w0, 0x40000000, ..`
/// (case 80's word 43 reads `u3.w1`). The `FRCP` stands before it here, as
/// in Mesa's NIR (`%5 = frcp` before `%14 = ffma`); in the whole case the
/// scheduler puts it after, which the population pins byte for byte. (FAU
/// words differ from case 80's: this shader reads no `u_c` or `u_i`, and
/// pushes `u_k` whole from its x, which it does not read: Mesa's words,
/// uniload_fs_chain80.expect.json in [`UNILOAD_POPULATION`].)
#[test]
fn the_matrix_local_chain_compiles_in_the_source_order() {
    let f = compile_alone(SHC_STAGE_FRAGMENT, CHAIN_80).expect("the chain compiles");
    let code = trim(&f.code);
    let ops: Vec<String> = code.iter().take(7).map(|&w| text(w)).collect();
    assert_eq!(
        ops,
        [
            "FADD.f32.discard r0, 0x44000000.h1, u3.w0.neg",
            "FRCP.f32 r1, u2.w1",
            "FMA.f32 r0, u3.w1, 0x40000000, r0^",
            "FMA.f32 r0, 0x40000000, r1^, r0^",
            "FADD.f32 r0, r0^, u3.w0.neg",
            "FMA.f32 r0, 0x44000000.h1, u3.w0, r0^",
            "FMA.f32 r0, r0^, u4.w0, 0x0.neg",
        ]
    );
}

/// Case 80 matdyn and its two parts, each drawn on Mesa 26.2.1's drm-shim
/// (docs/notes/mali-indexed-locals.md section 8): the array read and
/// written at a run-time index (`arr[j] = arr[i] * 0.5`, `arr[i] +
/// arr[2]`: the `ilt` read tree with the product folded into its
/// constants, the store tree's `inot`/`iand`/`ior` masks), the matrix
/// column and the vector lanes (`p[i]`, `col[i - 1]`, `v[j]`), and the
/// whole case.
const INDEXLOCAL_POPULATION: [(&str, &str, &str, &str); 3] = [
    (
        "indexlocal_array",
        td!("indexlocal_array.vert"),
        td!("indexlocal_array.frag"),
        td!("indexlocal_array.expect.json"),
    ),
    (
        "indexlocal_lanes",
        td!("indexlocal_lanes.vert"),
        td!("indexlocal_lanes.frag"),
        td!("indexlocal_lanes.expect.json"),
    ),
    ("other_80_matdyn", td!("other_80_matdyn.vert"), td!("other_80_matdyn.frag"), td!("other_80_matdyn.expect.json")),
];

/// Every program of [`INDEXLOCAL_POPULATION`] and its facts, through the
/// link, to the byte.
#[test]
fn the_indexed_local_population_is_byte_equal_to_mesa_26_2_1() {
    for (name, vs, fs, json) in INDEXLOCAL_POPULATION {
        check_linked_for(name, vs, fs, json);
    }
}

/// `arr[i] * 0.5` over the constants `(0.125, 0.25, 0.5)` is a select of
/// the products (nir_opt_algebraic.py:1032 on the inner select, then the
/// outer): `CSEL`s of 0.0625, 0.125 and 0.25 and no `FMA` by 0.5
/// (indexlocal_array.expect.json words 1-4). The store tree's `inot` of
/// `ilt(j, 1)`, read three times, is no `ige` (:742 needs one use): a
/// `.not` source, `LSHIFT_OR.i32 r5, 0x0, 0x0.b00, r4.not` (word 9).
#[test]
fn the_constant_read_tree_takes_the_product_and_the_shared_inot_stays() {
    let f = compile_alone(SHC_STAGE_FRAGMENT, td!("indexlocal_array.frag")).expect("the array part compiles");
    let ops: Vec<String> = trim(&f.code).iter().map(|&w| text(w)).collect();
    assert!(ops.iter().all(|o| !o.starts_with("FMA")), "{ops:#?}");
    assert!(ops.iter().any(|o| o == "LSHIFT_OR.i32 r5, 0x0, 0x0.b00, r4.not"), "{ops:#?}");
    let consts: Vec<u32> =
        f.info.fau.iter().filter_map(|w| if let FauWord::Constant(c) = w { Some(*c) } else { None }).collect();
    for k in [0.0625f32, 0.125, 0.25, 0.5] {
        assert!(consts.contains(&k.to_bits()), "{k} pushed: {consts:x?}");
    }
}

/// Case 80's corpus line is the reference's source (unitype_80.frag and
/// other_80_matdyn.frag are byte copies of it), so the corpus compiles it.
#[test]
fn the_corpus_matdyn_source_is_the_reference() {
    let corpus = include_str!("../../../../tools/shaders/es100/matdyn.frag");
    assert_eq!(corpus, td!("other_80_matdyn.frag"));
    assert_eq!(corpus, td!("unitype_80.frag"));
}

/// `do_algebraic`'s `reassociate_constant` (opt_algebraic.cpp:175-216) on
/// mulone_fs_mods' third lane, `((u_b * 1.0) * u_q) * 8.0`: the 8.0 swaps
/// with u_b, the operand beside the 1.0 (`reassociate_operands`), and the
/// two constants fold: `(8.0 * u_q) * u_b` (chain_mulone_fs_mods.expect.json,
/// `FMA 0x48000000.h1, u3.w0, ..` then `* u3.w1`).
#[test]
fn glsl_reassociates_a_constant_into_the_product_beside_another() {
    let ir = glsl_passes_of(SHC_STAGE_FRAGMENT, td!("chain_mulone_fs_mods.frag"));
    let eight = |s: ir::Src| ir[s.val.0 as usize] == ir::Op::ConstF32([8.0f32.to_bits(); 4]);
    let uniform =
        |s: ir::Src, d: u16| matches!(ir[s.val.0 as usize], ir::Op::LoadUniform { dword_off, .. } if dword_off == d);
    /* u_x u_q u_a u_b at dwords 0 1 2 3 */
    let lane = (0..ir.len()).filter_map(|i| alu_at(&ir, ir::ValueId(i as u32))).find(|(a, [x, y, _])| {
        *a == AluOp::Fmul
            && uniform(*y, 3)
            && alu_at(&ir, x.val).is_some_and(|(b, [p, q, _])| b == AluOp::Fmul && eight(p) && uniform(q, 1))
    });
    assert!(lane.is_some(), "(8.0 * u_q) * u_b: {ir:?}");
}

/// Case 189's matrix products by a constant vector (mulone_fs_one,
/// `mat3(..) * vec3(0.5, 0.5, 1.0)`, and mulone_fs_half, `* vec3(0.5)`)
/// are the chain references' own sources (byte copies), so the corpus
/// lines compile to the words [`CHAIN_POPULATION`] pins (nir_fs.rs
/// `MatSum`: the scalar sums as NIR's rules leave them).
#[test]
fn the_corpus_matrix_products_by_a_constant_are_the_references() {
    assert_eq!(include_str!("../../../../tools/shaders/gltest/mulone_fs_one.frag"), td!("algfold_189_mulone.frag"));
    assert_eq!(include_str!("../../../../tools/shaders/gltest/mulone_fs_half.frag"), td!("algfold_189_half.frag"));
}

/// The `if`s Mesa flattens (docs/notes/mali-control-flow.md, "flatten"):
/// `nir_opt_peephole_select` turns each into `bcsel_pan`s of the compare at
/// the join, so the program has no branch. Case 68 armselect (two locals,
/// each written by one side: `MUX.v2i16` of the uniforms' aligned pairs,
/// the `* 0.5` sum factored away) and case 74's two fragment shaders
/// (gl_FragColor written on both sides, or before the `if` and on one:
/// one-lane `MUX.v2i16` of constants packed by `MKVEC.v2i16`), and case 71
/// deadloop (the dead `unused()` call and `waste` dropped, the loop's test
/// and run-time `break` one terminator `fge(i, fmin(n, 8.0))`, eight
/// guarded passes flattened into a ladder of `FCMP_OR.v2f16` and
/// `MUX.v2i16`, the compares of two passes paired), each pair drawn with
/// `--uniform-values` (the fragment FAU words named by value). Byte-equal
/// to the shim in both stages (nir_fs.rs `walk_if16`, the `Bcsel` pairs of
/// `vectorise`; for 71 `merged_bound`, `guarded16`, `vectorize16` and
/// nir.rs `invert_ladder`, `bcsel_fadd16`, `move_compares`).
const CFLOW_FLATTEN: [(&str, &str, &str, &str); 5] = [
    (
        "cflow_142_unibranch",
        td!("cflow_142_unibranch.vert"),
        td!("cflow_142_unibranch.frag"),
        td!("cflow_142_unibranch.expect.json"),
    ),
    (
        "cflow_68_armselect",
        td!("cflow_68_armselect.vert"),
        td!("cflow_68_armselect.frag"),
        td!("cflow_68_armselect.expect.json"),
    ),
    (
        "cflow_74_ifoutput",
        td!("cflow_74_ifoutput.vert"),
        td!("cflow_74_ifoutput.frag"),
        td!("cflow_74_ifoutput.expect.json"),
    ),
    (
        "cflow_74_ifoutput2",
        td!("cflow_74_ifoutput2.vert"),
        td!("cflow_74_ifoutput2.frag"),
        td!("cflow_74_ifoutput2.expect.json"),
    ),
    (
        "cflow_71_deadloop",
        td!("cflow_71_deadloop.vert"),
        td!("cflow_71_deadloop.frag"),
        td!("cflow_71_deadloop.expect.json"),
    ),
];

#[test]
fn the_flattened_ifs_are_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json) in CFLOW_FLATTEN {
        let r = std::panic::catch_unwind(|| {
            let (v, f) = compile_linked(vs, fs);
            check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
            check_fs_stage(&f, vs, fs, json, VIEWPORT_64X64);
            assert!(!f.info.can_discard, "{name}: no discard");
        });
        if let Err(e) = r {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), CFLOW_FLATTEN.len(), failed.join("\n"));
}

/// The corpus lines the flatten makes `ok` are the references' own
/// sources (byte copies), so they compile to the words
/// [`CFLOW_FLATTEN`] pins.
#[test]
fn the_corpus_flattened_if_sources_are_the_references() {
    assert_eq!(include_str!("../../../../tools/shaders/es100/ifoutput.frag"), td!("cflow_74_ifoutput.frag"));
    assert_eq!(include_str!("../../../../tools/shaders/es100/ifoutput2.frag"), td!("cflow_74_ifoutput2.frag"));
    assert_eq!(include_str!("../../../../tools/shaders/gl_test_es100/armselect.frag"), td!("cflow_68_armselect.frag"));
    assert_eq!(include_str!("../../../../tools/shaders/es100/deadloop.frag"), td!("cflow_71_deadloop.frag"));
    assert_eq!(include_str!("../../../../tools/shaders/es100/unibranch.frag"), td!("cflow_142_unibranch.frag"));
}

/// The `if`s Mesa keeps as blocks with a branch in a mediump shader
/// (docs/notes/mali-control-flow.md, the "branch" part): case 148
/// texbranch, drawn with `--uniform-values` (cflow_148_texbranch) and
/// without (alu_texbranch, plan #153's study-alu reference of the same
/// pair). A two-sided `if` with a look-up in each arm (`BRANCHZ.eq
/// .reconverge r0.h0` to the else arm, the then arm's jump over it, each
/// arm's texel copied for the join's phi by `U16_TO_U32`), a one-sided one
/// (the empty arm's `IADD_IMM.i32.reconverge r0, 0x0, #0x0` for the
/// join's 0.0), both conditions one `FCMP_OR.v2f16.lt.m1` of the uniform's
/// pair, then the 24 passes `complex_unroll` makes of the loop, each a
/// kept guard (`BRANCHZ.eq.reconverge r2.h0, offset:501`, the compares
/// paired two passes at a time, `.h1` testing the second), two look-ups at
/// fp16 coordinates of two lanes converted by `F16_TO_F32` each, and the
/// sum's phis coalesced into one register down the ladder of joins
/// ([`CFLOW_BRANCH`]; nir_fs.rs `kept16`, `walk_if`'s regions at mediump,
/// `revector_coords`, `branch_forms`). Byte-equal to the shim in both
/// stages; the fragment program needs helpers (the look-ups' level).
const CFLOW_BRANCH: [(&str, &str, &str, &str, bool); 2] = [
    (
        "cflow_148_texbranch",
        td!("cflow_148_texbranch.vert"),
        td!("cflow_148_texbranch.frag"),
        td!("cflow_148_texbranch.expect.json"),
        true,
    ),
    ("alu_texbranch", td!("alu_texbranch.vert"), td!("alu_texbranch.frag"), td!("alu_texbranch.expect.json"), false),
];

#[test]
fn the_kept_branches_are_byte_equal_to_mesa_26_2_1() {
    let mut failed = Vec::new();
    for (name, vs, fs, json, values) in CFLOW_BRANCH {
        let r = std::panic::catch_unwind(|| {
            let (v, f) = compile_linked(vs, fs);
            if values {
                check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
                check_fs_stage(&f, vs, fs, json, VIEWPORT_64X64);
            } else {
                check_program_for(name, vs, fs, json, false);
            }
            assert!(!f.info.can_discard, "{name}: no discard");
            assert!(f.info.helper_threads, "{name}: the look-ups need helpers");
            let n = trim(&f.code).iter().filter(|w| text(**w).starts_with("BRANCHZ.")).count();
            assert_eq!(n, 30, "{name}: 26 conditional branches and 4 jumps");
        });
        if let Err(e) = r {
            let m = e.downcast_ref::<String>().cloned().unwrap_or_else(|| format!("{:?}", e.downcast_ref::<&str>()));
            failed.push(format!("{name}: {m}"));
        }
    }
    assert!(failed.is_empty(), "{} of {} differ:\n{}", failed.len(), CFLOW_BRANCH.len(), failed.join("\n"));
}

/// The corpus line the kept branches make `ok` is the reference's own
/// source (a byte copy), so it compiles to the words [`CFLOW_BRANCH`] pins.
#[test]
fn the_corpus_kept_branch_source_is_the_reference() {
    assert_eq!(include_str!("../../../../tools/shaders/es100/texbranch.frag"), td!("cflow_148_texbranch.frag"));
}

/// Case 70 loopcarry (docs/notes/mali-constant-products.md): each unrolled
/// pass's `(acc * 2.0) * 0.5` is `acc` (nir_opt_algebraic.py:2406, the
/// constants folded to 1.0, then :292), so the program is case 71
/// deadloop's. Drawn without `--uniform-values`: both IDVS programs and the
/// 29 fragment words with every fact, through the link.
#[test]
fn case_70_loopcarry_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs, json) =
        (td!("fsarith_70_loopcarry.vert"), td!("fsarith_70_loopcarry.frag"), td!("fsarith_70_loopcarry.expect.json"));
    assert_eq!(include_str!("../../../../tools/shaders/es100/loopcarry.frag"), fs);
    assert_eq!(td!("alu_loopcarry.frag"), fs);
    /* the premise: Mesa's fragment program of 70 is 71's, word for word */
    let words = |j: &str| region(j, "fs.fragment").expect("fs.fragment").words;
    assert_eq!(words(json), words(td!("cflow_71_deadloop.expect.json")));
    assert_eq!(words(json), words(td!("alu_loopcarry.expect.json")));
    check_linked_for("70", vs, fs, json);
}

/// The fold of a constant times a product with a constant (nir_fs.rs `Fs::op`) on
/// case 70's loop with other constants: a folded constant other than 1.0
/// leaves a product per pass that pairs with no other lane (refused), a
/// product not exact in fp16 kept as two products (deqp_constop_op_degrees:
/// Mesa keeps both multiplies; here the unrolled pass's then meets the
/// `ffma` rule), and the shapes with no reference
/// still refused: the folded
/// `-1.0`'s fneg, which the unrolled ladder does not take, and the sum
/// twin (nir_opt_algebraic.py:2410).
#[test]
fn the_fp16_constant_products_fold_as_mesa_s() {
    let base = td!("fsarith_70_loopcarry.frag");
    let with =
        |a: &str, b: &str| base.replace("acc * 2.0;", &format!("acc {a};")).replace("t * 0.5;", &format!("t {b};"));
    let ops = |src: &str| -> Vec<&'static str> {
        let f = compile_alone(SHC_STAGE_FRAGMENT, src).expect("compiles");
        trim(&f.code).iter().map(|w| isa::decode(*w).expect("decodes").op.info().mnemonic).collect()
    };
    let fma = |v: &[&str]| v.iter().filter(|m| m.starts_with("FMA")).count();
    /* case 70: one FMA (`u_k * (3.0, 2.0)`), no product left in the passes */
    let p = ops(&with("* 2.0", "* 0.5"));
    assert_eq!((p.len(), fma(&p)), (29, 1), "{p:?}");
    /* `* 3.0 * 0.5` is `* 1.5`: each pass's `k * 1.5` pairs with no other
     * lane; main made 37 words of it, Mesa makes 34
     * (deadloop_loopcarry_mul3.expect.json): refused
     * ([`an_unrolled_pass_s_lone_fp16_product_is_refused`]) */
    refused_or_compiles(SHC_STAGE_FRAGMENT, &with("* 3.0", "* 0.5"));
    refused_or_compiles(SHC_STAGE_FRAGMENT, &with("* 0.1", "* 0.3"));
    refused_or_compiles(SHC_STAGE_FRAGMENT, &with("* 2.0", "* -0.5"));
    refused_or_compiles(SHC_STAGE_FRAGMENT, &with("+ 2.0", "+ 0.5"));
}

/// Case 71's deadloop with its bound's product in other forms. A pair of
/// products by 2.0 (`ceil(u_k.x * 2.0)` beside each pass's `u_k.y * 2.0`)
/// is the late rule's `fadd(a, a)` in both halves (`FADD.v2f16 r0, u2.w0,
/// u2.w0`, nir_fs.rs `late_rules16`): byte-equal. A product that pairs with
/// no other lane (the bound's lane in the uniform's second word, `u_k.z`;
/// the constant first, `3.0 * u_k.x`; case 70's loop with `acc * 3.0`)
/// compiled on main to words that are not Mesa's (the sums placed after
/// the compares; 37 words against 34): refused by name until Mesa's order
/// of those passes is transcribed. Issue #4569 (`ceil(u_k.z * 3.0)`).
#[test]
fn an_unrolled_pass_s_lone_fp16_product_is_refused() {
    let (_, vs, fs, json) = pair!("deadloop_mul2");
    check_linked(vs, fs, json);
    for (name, vs, fs, json) in
        [pair!("deadloop_lane_z"), pair!("deadloop_const_first"), pair!("deadloop_loopcarry_mul3")]
    {
        refused_or_compared(name, vs, fs, json);
    }
}

/// Case 218 shadowcmp (docs/notes/mali-fragcoord-fp16-ops.md): a mediump
/// ES 3.00 shader's arithmetic on the highp gl_FragCoord, an island of
/// fp32 in the fp16 shader (nir_fs.rs `Fs::fc32`): `step(32.0,
/// gl_FragCoord.x)` as `FCMP_OR.f32.ge.m1`, `x - 32.0 * right` as the
/// select of the negated constants (`CSEL.u32.eq r3, r2, 0x0, u3.w1,
/// r3^` then `FADD.f32`), the products `FMA.f32 .., 0x0.neg`, the floors
/// `FROUND.f32.rtn`, the narrowing to the mediump `b` at its assignment
/// (`FADD.f32 rN.h0` twice, after both floors), then fp16 vectors on it
/// (`MKVEC.v2i16`, `FADD_IMM.v2f16 #0x38003800`, `FMA.v2f16 ..
/// 0x34000000.h11`), two `sampler2DShadow` look-ups (`TEX_SINGLE .. .16.r
/// .2d.shadow.computed` of the widened lanes and the pushed reference
/// 0.5, `sr_count:3`), the select of the texels on `step`'s own mask
/// (`MUX.v2i16 .., r2^.h00`) and the colour `(r, r, r, 1.0)`. Both IDVS
/// programs (no varying program) and every fact, through the link, with
/// the FAU words in Mesa's order (the transform, 32.0, -0.0, -32.0,
/// 0.125, 0.0625, 0.5, the two handles, the fp16 1.0 pair).
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn case_218_shadowcmp_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs, json) = (
        td!("fsarith_218_shadowcmp.vert"),
        td!("fsarith_218_shadowcmp.frag"),
        td!("fsarith_218_shadowcmp.expect.json"),
    );
    check_linked_for("218", vs, fs, json);
    let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("the fragment shader compiles");
    assert!(f.info.helper_threads, "the look-ups' level needs helpers");
    let shadow = trim(&f.code).iter().filter(|w| text(**w).contains(".shadow.")).count();
    assert_eq!(shadow, 2, "two shadow look-ups");
    /* the shapes beside the reference's stay refused: a computed reference,
     * and a highp shader's shadow look-up */
    let computed = fs.replace("vec3((b + 0.5) / 4.0, 0.5)", "vec3((b + 0.5) / 4.0, b.x)");
    refused_or_compiles(SHC_STAGE_FRAGMENT, &computed);
    let highp = fs.replace("precision mediump float;", "precision highp float;");
    refused_or_compiles(SHC_STAGE_FRAGMENT, &highp);
}

/// es300/layersunused (docs/notes/mali-alu-ops.md's `step` row, reference
/// fsarith_layersunused.*): a highp shader's `tint * step(bias, v_xy.x)`.
/// `step`'s `!(x < edge)` is the inverse compare (nir_fs.rs `Fs::lane32`,
/// the `Bnot` arm case 218 brought: `FCMP_OR.f32.ge.m1`), and the
/// product of its `b2f` with each uniform lane the select `CSEL.u32.eq r,
/// m, 0x0, 0x0, u.wN` ([`b2f_products`]); the unused `sampler2DArray`
/// leaves no instruction. Both stages, every fact.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn es300_layersunused_step_is_byte_equal_to_mesa_26_2_1() {
    let (vs, fs, json) =
        (td!("fsarith_layersunused.vert"), td!("fsarith_layersunused.frag"), td!("fsarith_layersunused.expect.json"));
    assert_eq!(include_str!("../../../../tools/shaders/es300/layersunused.frag"), fs);
    check_program_for("layersunused", vs, fs, json, false);
}

/* ---- attribute records: an unread attribute between read ones --------- */

/// A record's attribute row as the tests read it: `(name, location, vi_reg)`.
type AttribRowOf = (String, u8, u8);

/// The record's attribute rows and its `(location, record)` pairs
/// (docs/notes/mali-attribute-records.md).
fn attribute_rows(vs: &str) -> (Vec<AttribRowOf>, Vec<(u8, u8)>) {
    let _k = store::test_keep();
    store::with_scratch(|s| {
        codegen::compile_linked_blocks(SHC_STAGE_VERTEX, vs.as_bytes(), 0, &[], s, store::keep()).map(|(sh, _)| {
            let rows = sh.attribs[..sh.num_attribs as usize]
                .iter()
                .map(|a| {
                    let name: Vec<u8> = a.name.iter().map(|&b| b as u8).take_while(|&b| b != 0).collect();
                    (String::from_utf8_lossy(&name).into_owned(), a.location, a.vi_reg)
                })
                .collect();
            (rows, MaliShader::of(&sh).expect("a Mali record").attributes.to_vec())
        })
    })
    .expect("the scratch arena is free")
    .expect("the vertex shader compiles")
}

/// A matrix attribute whose read columns are not column 0 is one row at its
/// base location, `vi_reg` the base (the GL core stages column k at
/// `vi_reg + k`); two columns read leave one row, not two; an unread `vec4`
/// between read ones has no row. Every location a record reads lies in the
/// column range of a row's `vi_reg`, so the back end finds a staged
/// attribute for each (`vertex_attributes`, NOT_BUILT_ATTRIBUTE_RECORDS
/// before this). The rows' GL locations are the active attributes' run from
/// 0, in declaration order: an attribute with no row takes none (#11307).
#[test]
fn attribute_rows_cover_the_matrix_columns_read() {
    let _serial = store::test_lock();
    const HEAD: &str = "attribute vec4 a_pos;\nattribute vec4 a_tail;\nvarying vec4 v_c;\n";
    let mat2 =
        format!("{HEAD}attribute mat2 a_m;\nvoid main() {{ gl_Position = a_pos; v_c = vec4(a_m[1], a_tail.xy); }}\n");
    let mat3 = format!(
        "{HEAD}attribute mat3 a_m;\nvoid main() {{ gl_Position = a_pos; v_c = vec4(a_m[1] + a_m[2], a_tail.x); }}\n"
    );
    let vec4s = "attribute vec4 a0;\nattribute vec4 a1;\nattribute vec4 a2;\nvarying vec4 v_c;\nvoid main() { gl_Position = a0; v_c = a2; }\n";
    let cases: [(&str, &[(&str, u8)]); 3] = [
        (&mat2, &[("a_pos", 1), ("a_m", 2), ("a_tail", 1)]),
        (&mat3, &[("a_pos", 1), ("a_m", 3), ("a_tail", 1)]),
        (vec4s, &[("a0", 1), ("a2", 1)]),
    ];
    for (vs, want) in cases {
        let (rows, records) = attribute_rows(vs);
        let mut names: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
        names.sort_unstable();
        let mut want_names: Vec<&str> = want.iter().map(|w| w.0).collect();
        want_names.sort_unstable();
        assert_eq!(names, want_names, "one row per attribute read:\n{vs}");
        let cols = |name: &str| want.iter().find(|w| w.0 == name).expect("a named row").1;
        let mut next = 0;
        for (name, loc, _) in &rows {
            assert_eq!(*loc, next, "{name}: the GL locations run from 0 over the rows:\n{vs}");
            next += cols(name);
        }
        for &(loc, rec) in &records {
            let covered = rows.iter().any(|(name, _, base)| (*base..base + cols(name)).contains(&loc));
            assert!(covered, "record {rec} reads location {loc}, which no row's vi_reg covers: {rows:?}\n{vs}");
        }
    }
}

/// The rows of a vertex shader whose reads sit under `if`s: a read in the
/// side of an `if` its constant condition does not take is no read, as
/// Mesa's compile drops that side (`do_if_simplification`); a read under a
/// condition of a uniform stays one even if the side never runs (the static
/// use of #11239). `(name, GL location, vi_reg)`, in declaration order.
#[test]
fn a_read_in_a_side_a_constant_condition_does_not_take_is_no_row() {
    let _serial = store::test_lock();
    let vs = "attribute vec4 a0;\nattribute vec4 a1;\nattribute vec4 a2;\nattribute vec4 a3;\n\
        attribute vec4 a4;\nattribute vec4 a5;\nuniform float u;\n\
        void main() {\n vec4 c = a0;\n if (0 != 0) { c += a1; }\n if (u == 0.0) { c += a2; }\n\
         if (1.0 < 2.0 && !(3 > 4)) { c += a3; }\n if (2.0 < 1.0) { c += a4; }\n if (false) { c += a5; }\n\
         gl_Position = c;\n}\n";
    let (rows, _) = attribute_rows(vs);
    let want = [("a0", 0, 0), ("a2", 1, 2), ("a3", 2, 3)];
    let want: Vec<AttribRowOf> = want.iter().map(|&(n, l, v)| (n.to_string(), l, v)).collect();
    assert_eq!(rows, want);
}

/* ---- the ES 2.0 magnification switch of a vertex look-up --------------- */

/// The reference's vertex cube look-up (dEQP-GLES2 texture.vertex.cube,
/// tools/mali/testdata/pan_tex_ref/vcube.vert) compiled with the given
/// `mag_switch` key, as a sampler-state variant is
/// (`online_sampler_variant`): the program's instructions, as text.
fn vcube_code(mag_switch: u32) -> Vec<String> {
    let vs = include_str!("../../../../tools/mali/testdata/pan_tex_ref/vcube.vert");
    let key = crate::shaderc::LodKey { mag_switch, ..crate::shaderc::LodKey::NONE };
    let old = crate::shaderc::set_compile_lod_key(key);
    let s = compile_alone(SHC_STAGE_VERTEX, vs);
    crate::shaderc::set_compile_lod_key(old);
    trim(&s.expect("vcube.vert compiles").code).iter().map(|w| text(*w)).collect()
}

/// ES 2.0 3.7.8 (docs/notes/mali-cube-textures.md, section (k)): with the
/// key, the explicit level `u_lod` reaches the look-up through the remap
/// `lod <= 0.5 ? -1.0 : lod`, a compare and a select the vertex stage
/// takes; without it the program is the front end's, no compare. The key
/// of a binding the look-up does not use changes nothing.
#[test]
fn a_keyed_vertex_cube_look_up_switches_to_magnification_at_one_half() {
    let _serial = store::test_lock();
    let plain = vcube_code(0);
    let keyed = vcube_code(1);
    assert_eq!(vcube_code(1 << 3), plain, "a key of another binding");
    assert_ne!(keyed, plain, "the remap is missing");
    let has = |code: &[String], what: &str| code.iter().any(|t| t.contains(what));
    assert!(!has(&plain, "CMP") && !has(&plain, "CSEL"), "{plain:#?}");
    assert!(has(&keyed, "CMP") || has(&keyed, "CSEL"), "no compare or select for c = 0.5:\n{keyed:#?}");
}

/// The tests' switch of [`super::vertex_cubes_as_layers`]: 0 the build's
/// own answer, 1 the six-layer read, 2 the cube look-up. Set under
/// `store::test_lock` and put back to 0 ([`vcube_layers`]).
pub(super) static CUBE_LAYERS: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// A vertex stage reads a cube with the cube look-up while this lives,
/// whatever the build reports: [`CUBE_LAYERS`] 2 under `store::test_lock`,
/// 0 again on drop. For the tests that compare a vertex cube look-up with
/// Mesa 26.2.1's program: a build that reports ES 2.0 reads a vertex cube as
/// six array layers instead (`cube_noseam`), and
/// `a_vertex_cube_look_up_reads_the_face_as_an_array_layer` pins that read.
struct VertexCubeLookUp {
    _serial: store::Serial,
}

impl VertexCubeLookUp {
    fn hold() -> Self {
        let _serial = store::test_lock();
        CUBE_LAYERS.store(2, core::sync::atomic::Ordering::Relaxed);
        Self { _serial }
    }
}

impl Drop for VertexCubeLookUp {
    fn drop(&mut self) {
        /* before the lock: the fields drop after this body */
        CUBE_LAYERS.store(0, core::sync::atomic::Ordering::Relaxed);
    }
}

/// The reference's vertex cube look-up compiled with the cube read as six
/// array layers (`layers`, docs/notes/mali-cube-noseam.md) or as a cube,
/// whatever the build reports: the program's instructions as text, and the
/// record.
fn vcube_layers(layers: bool) -> (Vec<String>, Info) {
    let vs = include_str!("../../../../tools/mali/testdata/pan_tex_ref/vcube.vert");
    CUBE_LAYERS.store(if layers { 1 } else { 2 }, core::sync::atomic::Ordering::Relaxed);
    let s = compile_alone(SHC_STAGE_VERTEX, vs);
    CUBE_LAYERS.store(0, core::sync::atomic::Ordering::Relaxed);
    let s = s.expect("vcube.vert compiles");
    (trim(&s.code).iter().map(|w| text(*w)).collect(), s.info)
}

/// The six-layer read of a vertex cube (`cube_noseam`,
/// docs/notes/mali-cube-noseam.md): the look-up keeps the face sequence
/// (`CUBEFACE1`, `CUBEFACE2_V9`, `CUBE_SSEL`, `CUBE_TSEL`), drops the `MUX`
/// that packs the face above S, takes the face's layer `u2f32(face >> 29)`
/// (`RSHIFT_OR`, `U32_TO_F32`) and reads a 2D array at that layer and the
/// explicit level, four staging words as Mesa stages a `sampler2DArray`
/// `textureLod` (`TEX_SINGLE ... .2d.array_enable.explicit`, pan_shc on
/// Mesa 26.2.1). The record names the look-up's descriptor in
/// `cube_layers`. As a cube the program is the plain cube look-up,
/// `cube_layers` 0, and the build's own answer is one of the two: the
/// six-layer read in a build that reports ES 2.0, the cube otherwise.
#[test]
fn a_vertex_cube_look_up_reads_the_face_as_an_array_layer() {
    let _serial = store::test_lock();
    let (plain, pi) = vcube_layers(false);
    let (keyed, ki) = vcube_layers(true);
    let has = |code: &[String], what: &str| code.iter().any(|t| t.contains(what));
    let tex = |code: &[String]| code.iter().find(|t| t.contains("TEX_SINGLE")).cloned().unwrap_or_default();
    assert!(has(&plain, "MUX") && tex(&plain).contains(".cube.explicit"), "{plain:#?}");
    assert_eq!((pi.cube_samplers, pi.cube_layers), (1, 0));
    for op in ["CUBEFACE1", "CUBEFACE2", "CUBE_SSEL", "CUBE_TSEL", "RSHIFT_OR", "U32_TO_F32"] {
        assert!(has(&keyed, op), "no {op}:\n{keyed:#?}");
    }
    assert!(!has(&keyed, "MUX"), "the face is still packed above S:\n{keyed:#?}");
    let t = tex(&keyed);
    /* the staging operand, after the destination: S, T, the layer, the level */
    let staged = t.split(", @").nth(1).and_then(|x| x.split(',').next()).map(|x| x.split(':').count());
    assert!(t.contains(".2d.array_enable.explicit") && staged == Some(4), "{t}\n{keyed:#?}");
    assert_eq!((ki.cube_samplers, ki.cube_layers), (1, 1));
    /* the build's own answer */
    assert_eq!(super::vertex_cubes_as_layers(), crate::REPORT_ES2);
    let vs = include_str!("../../../../tools/mali/testdata/pan_tex_ref/vcube.vert");
    let own = compile_alone(SHC_STAGE_VERTEX, vs).expect("vcube.vert compiles");
    let own: Vec<String> = trim(&own.code).iter().map(|w| text(*w)).collect();
    assert_eq!(own, if crate::REPORT_ES2 { keyed } else { plain });
}

/// The look-up the six-layer read of a vertex cube ends in is Mesa's 2D-array
/// look-up at an explicit level: Mesa 26.2.1's own compiler (pan_shc,
/// tools/mali/README-pan_shc.md) on `vcube_layers.vert`, a vertex
/// `textureLod(sampler2DArray, vec3, float)`, writes
/// `TEX_SINGLE.slot1.reserved.32.2d.array_enable.explicit` with four
/// staging registers (S, T, the fp32 layer as the coordinate's third lane,
/// the 8.8 level) and four results
/// (tools/mali/testdata/pan_tex_ref/vcube_layers.pan_shc.disasm). The layered
/// vcube.vert's look-up has the same operation, modifiers and operand
/// shapes; the registers are the allocator's.
#[test]
fn the_layered_vertex_cube_look_up_is_mesa_s_array_look_up() {
    let _serial = store::test_lock();
    let disasm = include_str!("../../../../tools/mali/testdata/pan_tex_ref/vcube_layers.pan_shc.disasm");
    let mesa = disasm
        .lines()
        .find_map(|l| l.split_once("    ").map(|(_, t)| t.trim()).filter(|t| t.starts_with("TEX_SINGLE")))
        .expect("the reference's TEX_SINGLE");
    let (layered, _) = vcube_layers(true);
    let ours = layered.iter().find(|t| t.starts_with("TEX_SINGLE")).expect("the layered TEX_SINGLE");
    /* the mnemonic, then per operand its register count */
    let shape = |t: &str| -> (String, Vec<usize>) {
        let (op, rest) = t.split_once(' ').unwrap_or((t, ""));
        (op.to_string(), rest.split(", ").map(|o| o.split(':').count()).collect())
    };
    assert_eq!(shape(ours), shape(mesa), "ours: {ours}\nMesa's: {mesa}");
    assert_eq!(shape(mesa).1, [4, 4, 2], "{mesa}");
}

/// The dEQP `uniform_api` compare chain's shader objects (glCompileShader:
/// `v_vtxOut` still a varying, `v_vtxOut * compare_vecN(..)` the select of
/// the varying's lane, nir_fs.rs `lane_tree`) compile; the program's
/// fragment shader, compiled for its vertex shader's constant `v_vtxOut`,
/// is compared in tests/mali_deqp_d/mali_deqp_mixprec.rs.
#[test]
fn the_compare_chain_shader_objects_compile() {
    let cases = [
        td!("deqp_mixprec_cmpf.frag"),
        td!("deqp_mixprec_cmpv2.frag"),
        td!("deqp_mixprec_cmpv3.frag"),
        td!("deqp_mixprec_cmpv4.frag"),
        td!("deqp_mixprec_cmpmat2.frag"),
        td!("deqp_mixprec_cmptex.frag"),
    ];
    for fs in cases {
        if let Err(e) = compile_alone(SHC_STAGE_FRAGMENT, fs) {
            panic!("{fs}: {e:?}");
        }
    }
}

/* ---- the product route ------------------------------------------------ */

/// The entry point of the product route that refused a program
/// ([`link_records`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RouteStep {
    /// glCompileShader of the vertex shader (`compile`).
    Vertex,
    /// glCompileShader of the fragment shader (`compile`).
    Fragment,
    /// glLinkProgram's vertex shader for the fragment shader
    /// (`compile_vs_linked` with no map).
    VsLinked,
    /// glLinkProgram's `link` (with `link_shaders_mali`).
    Link,
}

impl RouteStep {
    /// The step's name in the route's TSV (tools/mali/route.sh).
    fn name(self) -> &'static str {
        match self {
            RouteStep::Vertex => "vs",
            RouteStep::Fragment => "fs",
            RouteStep::VsLinked => "vs_linked",
            RouteStep::Link => "link",
        }
    }
}

/// A program the product route refused: the step, its return code and the
/// log the entry point wrote.
#[derive(Clone, Debug)]
pub(crate) struct Refused {
    pub step: RouteStep,
    pub rc: i32,
    pub log: String,
}

impl Refused {
    /// Refused by the Mali code generator with `e`: the log carries the
    /// error's own message (backend.rs `report`).
    pub(crate) fn is(&self, e: MaliError) -> bool {
        self.log.contains(e.message())
    }
}

/// The program of `vs` and `fs` through the back end's entry points, in the
/// order the GL core calls them (src/gl/shader.rs glCompileShader, then
/// src/gl/program.rs glLinkProgram: `link_vs_for_fs`, then `link`):
/// `compile` of the vertex shader, `compile` of the fragment shader,
/// `compile_vs_linked` with no attribute map (1 keeps the vertex shader's
/// own record), then `link`, which may replace the fragment record. What it
/// returns is what the product draws.
///
/// Ok: the program's vertex record, its fragment record, and the fragment
/// shader object's own record (the link may have replaced it). The three
/// live in the keep region until the caller releases them
/// (`backend::release`), and the caller holds `store::test_lock` from
/// before this call until then: a test that wants the region at rest takes
/// that lock (store.rs `femtovgs_thirty_programs_fit_when_each_lifetime_has_its_end`).
/// [`linked`] does both; src/shaderc/online/backend_tests.rs's Mali tests hold
/// the lock for the whole test.
pub(crate) fn link_records(vs: &str, fs: &str) -> Result<[crate::shaderc::ShcShader; 3], Refused> {
    use crate::shaderc::online::backend::{release, retain, SHC_ONLINE};
    use crate::shaderc::ShcShader;
    /* one program at a time, as the GL core links (each entry takes the
     * same lock again, nested) */
    let _serial = store::test_lock();
    let (vsrc, fsrc) = (format!("{vs}\0"), format!("{fs}\0"));
    let mut log = [0 as core::ffi::c_char; 512];
    let refused = |step, rc, log: &[core::ffi::c_char; 512]| {
        let b: Vec<u8> = log.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
        Refused { step, rc, log: String::from_utf8_lossy(&b).into_owned() }
    };
    let (compile, vs_linked, link) = (
        SHC_ONLINE.compile.expect("the back end compiles"),
        SHC_ONLINE.compile_vs_linked.expect("the back end builds the program's vertex shader"),
        SHC_ONLINE.link.expect("the back end links"),
    );
    let (mut v, mut f) = (ShcShader::ZERO, ShcShader::ZERO);
    // SAFETY: NUL-terminated sources, real outputs, a log of the announced size.
    let rc = unsafe { compile(SHC_STAGE_VERTEX, vsrc.as_ptr().cast(), &mut v, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err(refused(RouteStep::Vertex, rc, &log));
    }
    // SAFETY: as above.
    let rc = unsafe { compile(SHC_STAGE_FRAGMENT, fsrc.as_ptr().cast(), &mut f, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        release(&v);
        return Err(refused(RouteStep::Fragment, rc, &log));
    }
    /* the shader object keeps its record; the program holds its own copy,
     * which the link may replace (glLinkProgram retains both stages) */
    let object = f;
    retain(&object);
    let mut pv = ShcShader::ZERO;
    // SAFETY: a NUL-terminated source, the program's fragment shader, a
    // real output and a log of the announced size.
    let rc = unsafe { vs_linked(vsrc.as_ptr().cast(), core::ptr::null(), &f, &mut pv, log.as_mut_ptr(), log.len()) };
    match rc {
        0 => {
            release(&v);
            v = pv;
        }
        1 => {}
        _ => {
            for sh in [&v, &f, &object] {
                release(sh);
            }
            return Err(refused(RouteStep::VsLinked, rc, &log));
        }
    }
    // SAFETY: two distinct valid shaders and a log of the announced size.
    let rc = unsafe { link(&v, &mut f, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        for sh in [&v, &f, &object] {
            release(sh);
        }
        return Err(refused(RouteStep::Link, rc, &log));
    }
    Ok([v, f, object])
}

/// The records of [`link_records`] and `store::test_lock`, held together:
/// dropped, the records are released, then the lock. So no record is in
/// the keep region outside the lock, and none is left there.
pub(crate) struct Linked {
    /// The program's vertex record, its fragment record and the fragment
    /// shader object's own record, as [`link_records`] returns them.
    pub(crate) records: [crate::shaderc::ShcShader; 3],
    _serial: store::Serial,
}

impl Drop for Linked {
    fn drop(&mut self) {
        /* before the lock: the fields drop after this body */
        for sh in &self.records {
            crate::shaderc::online::backend::release(sh);
        }
    }
}

/// [`link_records`] under `store::test_lock`, the records released with
/// the lock when the result is dropped ([`Linked`]).
pub(crate) fn linked(vs: &str, fs: &str) -> Result<Linked, Refused> {
    let _serial = store::test_lock();
    link_records(vs, fs).map(|records| Linked { records, _serial })
}

/// [`linked`] as the tests read it: the program's vertex and fragment
/// stages, copied out, every record released.
fn link_stages(vs: &str, fs: &str) -> Result<(Stage, Stage), Refused> {
    let l = linked(vs, fs)?;
    let [v, f, _] = &l.records;
    Ok((stage_of(v), stage_of(f)))
}

/* ---- the product route, measured (tools/mali/route.sh) ---------------- */

/// A program's verdict on the product route ([`link_stages`]) against its
/// drm-shim reference.
#[derive(Debug)]
enum RouteVerdict {
    /// Both stages are the reference's: words, facts and FAU words.
    Equal,
    /// Compiled, not the reference's: the first difference.
    Differ(String),
    /// Refused by name on the route.
    Refused(Refused),
    /// Compiled, and there is no reference to compare it with.
    NoRef,
}

/// The FNV-1a hash of `bytes`: a digest that is the same in every build
/// (std's hasher is not), so two TSVs of two trees compare.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// The digest of what the reference compares of a program: each stage's
/// words, work registers, preload, FAU words and varying program.
fn route_digest(v: &Stage, f: &Stage) -> String {
    let facts =
        |s: &Stage| format!("{:?}", (&s.code, s.info.work_reg_count, s.info.preload, &s.info.fau, s.info.secondary));
    format!("{:016x}", fnv1a(format!("{}|{}", facts(v), facts(f)).as_bytes()))
}

/// The first line of a panic's message.
fn panic_line(e: &(dyn std::any::Any + Send)) -> String {
    let m = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
    m.unwrap_or_default().lines().next().unwrap_or("").to_string()
}

/// Program `v`, `f` (of `vs`, `fs`) against the reference `json`: None when
/// both stages are its own, else the first difference. The uniform words
/// of a reference are its draw's, which tools/mali/drm_shim_ref.sh makes
/// either with `--uniform-values` ([`uniform_value`]) or with every uniform
/// 0 (the older references): each stage is compared both ways and passes
/// when one matches. The words, the facts and the FAU layout are the same
/// under both; only the uniform words' values differ.
fn route_differs(v: &Stage, f: &Stage, vs: &str, fs: &str, json: &str) -> Option<String> {
    let names = uniform_names(vs, fs);
    let uv_v = |d: u16| uniform_value(&names, &v.uniforms, d);
    let uv_f = |d: u16| uniform_value(&names, &f.uniforms, d);
    let zero = |_: u16| 0;
    let vp = VIEWPORT_64X64;
    let either = |a: &dyn Fn(), b: &dyn Fn()| -> Option<String> {
        let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(a)).err()?;
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(b)).err().map(|_| panic_line(&*first))
    };
    let vs_d = either(&|| check_vs_stage_with(v, json, vp, &uv_v), &|| check_vs_stage_with(v, json, vp, &zero));
    let fs_d =
        either(&|| check_fs_stage_with(f, json, vp, &[], &uv_f), &|| check_fs_stage_with(f, json, vp, &[], &zero));
    /* each fragment read at its vertex output's offset is the link's own
     * rule (link_shaders_mali pairs the stages by name, or refuses) */
    vs_d.map(|d| format!("vs: {d}")).or(fs_d.map(|d| format!("fs: {d}")))
}

/// The product route's verdict on program `vs`, `fs` against `json` (None:
/// no reference), and the digest of what it compiled.
fn route_verdict(vs: &str, fs: &str, json: Option<&str>) -> (RouteVerdict, Option<String>) {
    match link_stages(vs, fs) {
        Err(r) => (RouteVerdict::Refused(r), None),
        Ok((v, f)) => {
            let digest = Some(route_digest(&v, &f));
            let verdict = match json.map(|j| route_differs(&v, &f, vs, fs, j)) {
                None => RouteVerdict::NoRef,
                Some(None) => RouteVerdict::Equal,
                Some(Some(d)) => RouteVerdict::Differ(d),
            };
            (verdict, digest)
        }
    }
}

/// One TSV row of tools/mali/route.sh: the name, EQUAL / DIFFER / REFUSED
/// / NOREF, the digest of the compiled program (`-` when refused), and the
/// detail: the first difference, or the refusing step, its return code
/// and its log.
fn route_row(name: &str, verdict: &RouteVerdict, digest: Option<&str>) -> String {
    let flat = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let (word, detail) = match verdict {
        RouteVerdict::Equal => ("EQUAL", "-".to_string()),
        RouteVerdict::Differ(d) => ("DIFFER", flat(d)),
        RouteVerdict::Refused(r) => ("REFUSED", format!("{} ({}): {}", r.step.name(), r.rc, flat(&r.log))),
        RouteVerdict::NoRef => ("NOREF", "-".to_string()),
    };
    format!("{name}\t{word}\t{}\t{detail}", digest.unwrap_or("-"))
}

/// The program pairs of directory `dir`: each `<name>.vert` beside a
/// `<name>.frag`, sorted by name.
fn route_names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("a readable directory")
        .flatten()
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".vert")).map(String::from))
        .filter(|n| dir.join(format!("{n}.frag")).is_file())
        .collect();
    names.sort();
    names
}

/// The row of pair `name` of `dir`, against `<name>.expect.json` when the
/// directory has it.
fn route_dir_row(dir: &std::path::Path, name: &str) -> String {
    let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}")));
    let (vs, fs) = (read("vert").expect("the vertex shader"), read("frag").expect("the fragment shader"));
    let json = read("expect.json").ok();
    let (verdict, digest) = route_verdict(&vs, &fs, json.as_deref());
    route_row(name, &verdict, digest.as_deref())
}

/// The measure of tools/mali/route.sh: with YAKOGL_MALI_ROUTE_DIR set,
/// every pair of that directory through the product route, one row each
/// (`route\t<row>`, [`route_row`]); YAKOGL_MALI_ROUTE_SHARD=k/n takes the
/// k-th of n shares of the sorted names (the script runs the shares at
/// once). Without it, the self-test: a program equal to its reference, the
/// same program against another's reference, one with none, one the
/// route refuses at the fragment compile, each with its verdict, and the
/// directory read.
#[test]
fn the_product_route_is_measured_against_the_references() {
    if let Some(dir) = std::env::var_os("YAKOGL_MALI_ROUTE_DIR") {
        let dir = std::path::PathBuf::from(dir);
        let (k, n) = std::env::var("YAKOGL_MALI_ROUTE_SHARD")
            .ok()
            .and_then(|s| s.split_once('/').and_then(|(k, n)| Some((k.parse::<usize>().ok()?, n.parse().ok()?))))
            .unwrap_or((0, 1));
        for name in route_names(&dir).iter().skip(k).step_by(n.max(1)) {
            println!("route\t{}", route_dir_row(&dir, name));
        }
        return;
    }
    let (equal, digest) = route_verdict(TV_VS, TV_FS, Some(TV_26));
    assert!(matches!(equal, RouteVerdict::Equal), "{equal:?}");
    let (other, other_digest) = route_verdict(TV_VS, TV_FS, Some(TRI_26));
    assert!(matches!(other, RouteVerdict::Differ(ref d) if d.starts_with("vs: ")), "{other:?}");
    assert_eq!(digest, other_digest, "one program, one digest");
    let (noref, tri) = route_verdict(TRI_VS, TRI_FS, None);
    assert!(matches!(noref, RouteVerdict::NoRef), "{noref:?}");
    assert_ne!(tri, digest, "two programs, two digests");
    /* the fragment compile's refusal is the test's own, so the verdict
     * does not depend on which shapes are lowered */
    let (refused, none) = {
        let _r = InjectedRefusals::hold(&[], &[Some(MaliError::TexCoord)]);
        route_verdict(TRI_VS, TRI_FS, Some(TRI_26))
    };
    match &refused {
        RouteVerdict::Refused(r) => {
            assert_eq!(r.step, RouteStep::Fragment);
            assert!(r.is(MaliError::TexCoord), "{r:?}");
        }
        v => panic!("not refused: {v:?}"),
    }
    assert_eq!(none, None);
    let row = route_row("x", &refused, None);
    assert!(row.starts_with("x\tREFUSED\t-\tfs (-95): online shaderc: "), "{row}");
    assert_eq!(row.matches('\t').count(), 3, "four fields: {row}");
    let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    let names = route_names(&dir);
    assert!(names.iter().any(|n| n == "tri") && names.iter().any(|n| n == "tri_varying"), "{names:?}");
    let row = route_dir_row(&dir, "tri_varying");
    assert_eq!(row, format!("tri_varying\tEQUAL\t{}\t-", digest.expect("a digest")));
}

/* ---- the program's vertex shader stores what its fragment shader reads -- */

/// A program's vertex shader stores only the varyings its fragment shader
/// reads, as Mesa's link leaves it (nir_opt_varyings.c
/// `remove_dead_varyings`; docs/notes/mali-product-route.md), through the
/// back end's entry points: a varying the fragment shader does not declare
/// (route_unread_last, issue #6509's pair), one it declares and does not
/// read (route_declared_unread), one of two it reads in part
/// (route_unread_part), none read at all, so no varying program
/// (route_none_read), and a varying the fragment shader reads in `e * 0.0`,
/// which our back end folds away and Mesa's link keeps (route_folded_read:
/// its store stays). What Mesa's pre-link optimisations make dead is
/// removed too: a varying read only into a local nothing reads
/// (route_dead_local, `program_reads`' liveness) and one multiplied by a
/// constant that is one zero in every lane (route_zero_product, 0.0;
/// route_zero_negative, -0.0: nir_opt_algebraic.py:277-278). A constant
/// with zeros of both signs is no such product, so the varying stays
/// (route_zero_mixed_pairs, route_zero_mixed_swizzle). Each program is the
/// drm-shim's to the byte.
#[test]
fn a_program_s_vertex_shader_stores_only_what_its_fragment_shader_reads_as_mesa_26_2_1() {
    let cases = [
        (
            "route_unread_last",
            td!("route_unread_last.vert"),
            td!("route_unread_last.frag"),
            td!("route_unread_last.expect.json"),
        ),
        (
            "route_declared_unread",
            td!("route_declared_unread.vert"),
            td!("route_declared_unread.frag"),
            td!("route_declared_unread.expect.json"),
        ),
        (
            "route_unread_part",
            td!("route_unread_part.vert"),
            td!("route_unread_part.frag"),
            td!("route_unread_part.expect.json"),
        ),
        (
            "route_none_read",
            td!("route_none_read.vert"),
            td!("route_none_read.frag"),
            td!("route_none_read.expect.json"),
        ),
        (
            "route_folded_read",
            td!("route_folded_read.vert"),
            td!("route_folded_read.frag"),
            td!("route_folded_read.expect.json"),
        ),
        (
            "route_dead_local",
            td!("route_dead_local.vert"),
            td!("route_dead_local.frag"),
            td!("route_dead_local.expect.json"),
        ),
        (
            "route_zero_product",
            td!("route_zero_product.vert"),
            td!("route_zero_product.frag"),
            td!("route_zero_product.expect.json"),
        ),
        (
            "route_zero_negative",
            td!("route_zero_negative.vert"),
            td!("route_zero_negative.frag"),
            td!("route_zero_negative.expect.json"),
        ),
        (
            "route_zero_mixed_pairs",
            td!("route_zero_mixed_pairs.vert"),
            td!("route_zero_mixed_pairs.frag"),
            td!("route_zero_mixed_pairs.expect.json"),
        ),
        (
            "route_zero_mixed_swizzle",
            td!("route_zero_mixed_swizzle.vert"),
            td!("route_zero_mixed_swizzle.frag"),
            td!("route_zero_mixed_swizzle.expect.json"),
        ),
    ];
    for (name, vs, fs, json) in cases {
        let (v, f) = link_stages(vs, fs).unwrap_or_else(|r| panic!("{name}: refused: {r:?}"));
        check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
        check_fs_stage(&f, vs, fs, json, VIEWPORT_64X64);
        /* the layout lists what is stored, and only that */
        let generic: Vec<_> = v.info.varyings.iter().filter(|s| s.section == Section::Generic).collect();
        assert!(generic.iter().all(|s| s.mask != 0 && s.comps != 0), "{name}: {generic:?}");
    }
    /* none read: no varying program (the frame builder's reading of the
     * record is src/mali/program_tests.rs's) */
    let (v, _) = link_stages(td!("route_none_read.vert"), td!("route_none_read.frag")).expect("links");
    assert!(v.info.secondary.is_none());
}

/// A vertex shader alone is built without a lane equal to an earlier one
/// and without its constant lanes: the link's fragment shader reads
/// neither (`nir::build`). In `d = vec4(1.0, n, m, m)` the lanes `d.z` and
/// `d.w` are equal; without `d.w` and the constant `d.x`, the lane `d.y` is
/// a uniform alone (the shape of dEQP `random.basic_expression.combined.86`),
/// laid out after the interpolated `m` (nir.rs `fill`,
/// deqp_posvary_flat_lane_vec4_v86), so the vertex shader compiles.
/// `vec4(m, m, n, e)` is the same with no constant lane. The program's
/// fragment shader, compiled with the moved lane, reads its colour in an
/// order no reference draws: that refusal is the program's. The first
/// one's fragment shader, a scalar flat lane and one interpolated lane
/// converted at their first read, links since plan #402's lower-mixprec3
/// (nir_fs.rs `Conversions::lazy`).
#[test]
fn a_vertex_shader_refused_without_its_equal_lanes_reports_that_refusal() {
    let fs = "precision mediump float; varying mediump vec4 d; void main() { gl_FragColor = d; }";
    for (body, want) in [("d = vec4(1.0, n, m, m);", None), ("d = vec4(m, m, n, e);", Some(MaliError::ColourForm))] {
        let vs = format!(
            "attribute vec4 p; attribute float m; attribute float e; uniform mediump float n; \
             varying mediump vec4 d; void main() {{ gl_Position = p; {body} }}"
        );
        assert!(compile_alone(SHC_STAGE_VERTEX, &vs).is_ok(), "{body}: the code generator");
        match (linked(&vs, fs), want) {
            (Err(r), Some(want)) => {
                assert!(r.step == RouteStep::VsLinked, "{body}: {r:?}");
                assert!(MaliError::GAPS.iter().any(|e| r.is(*e)), "{body}: refused by no gap: {r:?}");
                if !r.is(want) {
                    println!("{body}: refused by another gap than {want:?}: {}", r.log);
                }
            }
            (Err(r), None) => panic!("{body}: {r:?}"),
            (Ok(_), Some(_)) => println!("{body}: the program links"),
            (Ok(_), None) => {}
        }
    }
}

/// A fragment shader that reads a varying the vertex shader does not
/// declare. There is no vertex shader to build for that read
/// ([`super::reads_at_vertex_locations`] gives none and the shader's own
/// record is kept), and the link refuses the pair by GLSL ES 1.00 section
/// 4.3.5: where the read's fragment location is one of the vertex shader's
/// varyings', where it is beyond them, and where the vertex shader has no
/// varying.
#[test]
fn a_fragment_varying_the_vertex_shader_does_not_declare_is_the_link_s_refusal() {
    for (vs, fs) in [
        (
            "varying vec4 v; varying vec4 w; void main() { gl_Position = p; v = b; w = d; }",
            "varying vec4 u; void main() { gl_FragColor = u; }",
        ),
        (
            "varying vec4 v; varying vec4 w; void main() { gl_Position = p; v = b; w = d; }",
            "varying vec4 w; varying vec4 u; void main() { gl_FragColor = u + w; }",
        ),
        (
            "varying vec4 v; void main() { gl_Position = p; v = b; }",
            "varying vec4 v; varying vec4 x; varying vec4 y; varying vec4 u; void main() { gl_FragColor = u; }",
        ),
        ("void main() { gl_Position = p + b + d; }", "varying vec4 u; void main() { gl_FragColor = u; }"),
    ] {
        let vs = format!("attribute vec4 p; attribute vec4 b; attribute vec4 d; {vs}");
        let fs = format!("precision mediump float; {fs}");
        match linked(&vs, &fs) {
            Err(r) => assert!(
                r.step == RouteStep::Link
                    && r.log.contains("fragment varying 'u' is not declared in the vertex shader"),
                "{fs}: {r:?}"
            ),
            Ok(_) => panic!("{fs}: the program links"),
        }
    }
}

/// [`super::mesa_invariant`] on the front end's outputs. Under `#pragma
/// STDGL invariant(all)` alone a declared output (a vertex shader's
/// varying) is invariant in Mesa and a built-in is not; an `invariant`
/// statement makes either one invariant; with neither, none is. No program
/// shows the declared output under the pragma today: a fragment shader of
/// GLSL ES 1.00 declares no output, and a vertex shader under the pragma
/// is refused whole (nir.rs `build`, by the specification's meaning). So
/// the rule is pinned here, on the declarations.
#[test]
fn the_invariant_all_pragma_makes_a_declared_output_invariant_and_no_built_in() {
    const MAIN: &str = "void main() { gl_Position = p; v = b; }";
    let _k = store::test_keep();
    let invariant = |src: &str, name: &str| {
        store::with_scratch(|s| {
            let v = codegen::lower_source(SHC_STAGE_VERTEX, src.as_bytes(), &[], s).expect("the shader lowers");
            let d = v.module.outputs.iter().find(|d| d.name == name).unwrap_or_else(|| panic!("no output {name}"));
            super::mesa_invariant(d)
        })
        .expect("the scratch arena is free")
    };
    let plain = format!("attribute vec4 p; attribute vec4 b; varying vec4 v; {MAIN}");
    let pragma = format!("#pragma STDGL invariant(all)\n{plain}");
    let declared =
        format!("attribute vec4 p; attribute vec4 b; invariant gl_Position; invariant varying vec4 v; {MAIN}");
    for (what, src, position, varying) in
        [("neither", &plain, false, false), ("the pragma", &pragma, false, true), ("declared", &declared, true, true)]
    {
        assert_eq!(invariant(src, "gl_Position"), position, "{what}: gl_Position");
        assert_eq!(invariant(src, "v"), varying, "{what}: v");
    }
}

/// One vertex shader in programs that are alive at once, as GL programs
/// that share a vertex shader object: each program's vertex record is
/// built for its own fragment shader's reads, whatever was linked before
/// it and is still held. The record key holds the count of the reads and
/// each read's location and lanes (backend.rs `FsReads::key`). The
/// fragment shaders read, of fsload_hp_var2's vertex shader (`a` and `b`),
/// `a` whole, `b` whole, the lane `a.y` and the lane `a.x` (highp, so
/// Mesa's link keeps the lane alone: fsload_highp, fsload_highp_varying),
/// and nothing: every two differ in the location, the lanes or the count
/// only. Each program linked while another is held is the program linked
/// alone, and no two of them have the same vertex shader.
#[test]
fn a_vertex_shader_in_two_live_programs_is_built_for_each_program_s_reads() {
    const VS: &str = td!("fsload_hp_var2.vert");
    const A_WHOLE: &str = "precision mediump float;
varying vec4 a;
void main() {
    gl_FragColor = a;
}
";
    const B_WHOLE: &str = "precision mediump float;
varying vec4 b;
void main() {
    gl_FragColor = b;
}
";
    each_live_program_has_its_own_vertex_shader(
        VS,
        &[
            ("a whole", A_WHOLE),
            ("b whole", B_WHOLE),
            ("a.y", td!("fsload_highp.frag")),
            ("a.x", td!("fsload_highp_varying.frag")),
            ("nothing", td!("route_none_read.frag")),
        ],
    );
}

/// The same for the expressions Mesa's link moves into the vertex shader
/// (motion.rs), which the record key chains after the reads. s4_motion_sum
/// reads `(v.x + v.y) * v.z`: the sum is moved into `v.x`'s lane, so the
/// fragment record reads the lanes x and z. A fragment shader that reads
/// `v.x * v.z` reads the same lanes of the same varying with nothing
/// moved: the two programs differ in the moved expressions only.
#[test]
fn a_vertex_shader_in_two_live_programs_is_built_for_each_program_s_moved_expressions() {
    const PRODUCT: &str = "precision highp float; varying vec4 v; \
        void main(){ gl_FragColor = vec4(v.x * v.z, 0.0, 0.0, 1.0); }";
    let reads = |fs: &str| {
        let f = compile_alone(SHC_STAGE_FRAGMENT, fs).expect("the fragment shader compiles");
        let pr = super::fragment_reads(&f.info.shader()).expect("encodes");
        (pr.reads().to_vec(), f.info.moved.len())
    };
    assert_eq!(reads(td!("s4_motion_sum.frag")), (vec![(0u8, 0b101u8)], 1));
    assert_eq!(reads(PRODUCT), (vec![(0u8, 0b101u8)], 0));
    each_live_program_has_its_own_vertex_shader(
        td!("s4_motion_sum.vert"),
        &[("the sum moved", td!("s4_motion_sum.frag")), ("nothing moved", PRODUCT)],
    );
}

/// Each of `programs` (a name and a fragment shader) linked with `vs`
/// while another of them is held is the program linked alone, and no two
/// of them have the same vertex shader (its words and its whole record).
fn each_live_program_has_its_own_vertex_shader(vs: &str, programs: &[(&str, &str)]) {
    let vertex = |fs: &str| {
        let (v, _) = link_stages(vs, fs).unwrap_or_else(|r| panic!("refused: {r:?}"));
        format!("{:?}", (&v.code, &v.info))
    };
    let alone: Vec<String> = programs.iter().map(|(_, fs)| vertex(fs)).collect();
    for (i, a) in alone.iter().enumerate() {
        for (j, b) in alone.iter().enumerate().skip(i + 1) {
            assert_ne!(a, b, "{} and {} have their own vertex shaders", programs[i].0, programs[j].0);
        }
    }
    for (held_name, held) in programs {
        let _held = linked(vs, held).unwrap_or_else(|r| panic!("{held_name}: refused: {r:?}"));
        for ((name, fs), want) in programs.iter().zip(&alone) {
            assert_eq!(&vertex(fs), want, "{name}, linked while {held_name} is held");
        }
    }
}

/// A vertex shader whose only varying is a constant (route_const_only: `v =
/// vec4(0.25, 0.5, 0.75, 1.0)`, `gl_FragColor = v`; the shape of dEQP
/// `shaders.matrix.add.const_highp_mat2_mat2_vertex`, issue #6521). Mesa's
/// link moves the constant into the fragment shader, which then loads
/// nothing, so the vertex shader stores no varying and has no varying
/// program: both stages are the drm-shim's to the byte. Neither record
/// lists a varying. The frame builder counts the listed ones and refuses a
/// draw whose stages list varyings without a varying program
/// (`frame::INVALID_VARYINGS`); the vertex record listed `v` with no
/// component before, and the draw was GL_OUT_OF_MEMORY.
#[test]
fn a_varying_of_constants_only_is_in_neither_record_as_mesa_26_2_1() {
    let (vs, fs, json) =
        (td!("route_const_only.vert"), td!("route_const_only.frag"), td!("route_const_only.expect.json"));
    let (v, f) = link_stages(vs, fs).expect("links");
    check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
    check_fs_stage(&f, vs, fs, json, VIEWPORT_64X64);
    /* no varying program, no stored varying in the vertex record and no
     * read in the fragment record (what the frame builder counts of them:
     * src/mali/program_tests.rs) */
    assert!(v.info.secondary.is_none());
    let generic =
        |s: &Stage| s.info.varyings.iter().filter(|x| x.section == Section::Generic).cloned().collect::<Vec<_>>();
    assert!(generic(&v).iter().all(|x| x.comps == 0), "{:?}", generic(&v));
    assert!(generic(&f).is_empty(), "{:?}", generic(&f));
}

/// A product with 0.0 that an invariant output is computed from is exact
/// in Mesa (glsl_to_nir.cpp:1899-1902, propagate_invariance.cpp) and not
/// folded, so the varying it reads stays stored: the vertex shader of
/// route_zero_invariant (`invariant gl_FragColor; gl_FragColor = v + w *
/// 0.0;`) is the drm-shim's to the byte, with both varyings. Its fragment
/// shader is not checked here: the fragment compiler ignores `invariant`
/// (issue #6586).
#[test]
fn a_zero_product_an_invariant_output_reads_keeps_its_varying_as_mesa_26_2_1() {
    let (vs, fs, json) =
        (td!("route_zero_invariant.vert"), td!("route_zero_invariant.frag"), td!("route_zero_invariant.expect.json"));
    let (v, _) = link_stages(vs, fs).expect("links");
    check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
    let generic: Vec<_> = v.info.varyings.iter().filter(|s| s.section == Section::Generic).collect();
    assert_eq!(generic.len(), 2, "{generic:?}");
}

/// A varying that only an `if` condition reads is live at Mesa's link, also
/// where the back end decides the condition later. In route_if_condition
/// (`if ((vec4(w.x, 2.0, 1.0, 1.0) * vec4(2.0, 3.0, 1.0, 1.0)).y > 6.5)
/// discard;`) the product is no constant before the vectors are split, so
/// Mesa's vertex shader stores `w`, and its fragment program loads `v`
/// alone. The fragment compiler refuses the shader today
/// ([`MaliError::DiscardForm`], a mediump shader's discard), so no linked program reaches the
/// condition's seed of [`super::live_varying_loads`]: the liveness is read
/// here, and the vertex shader built for what it keeps is the drm-shim's
/// to the byte.
#[test]
fn a_varying_only_an_if_condition_reads_is_stored_as_mesa_26_2_1() {
    let (vs, fs, json) =
        (td!("route_if_condition.vert"), td!("route_if_condition.frag"), td!("route_if_condition.expect.json"));
    refused_or_compared("route_if_condition", vs, fs, json);
    let _k = store::test_keep();
    let v = store::with_scratch(|s| {
        let f = codegen::lower_source(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], s)?;
        let live = super::live_varying_loads(&f.module, s)?;
        /* `v` by the colour store, `w` by the condition */
        assert_eq!(live[..2], [0b1111, 0b1111]);
        assert!(live[2..].iter().all(|m| *m == 0), "{live:?}");
        let reads = [(0, live[0]), (1, live[1])];
        super::compile_vs_for_reads(vs.as_bytes(), &reads, &[], s, store::keep()).map(|(sh, _)| stage_of(&sh))
    })
    .expect("the scratch arena is free")
    .expect("the vertex shader compiles for the live varyings");
    check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
}

/// `#pragma STDGL invariant(all)` makes no built-in output invariant in
/// Mesa: it is given to a variable where the declaration's qualifiers are
/// applied (ast_to_hir.cpp:4415-4418), and a built-in is made without one
/// ([`super::mesa_invariant`]). Under the pragma alone `gl_FragColor = v +
/// w * 0.0;` is folded as without it, so `w` is not stored
/// (route_zero_pragma), and the two GLSL passes that skip an invariant
/// assignment run: `reassociate_constant` on `(u_b * 1.0) * u_q * 8.0`
/// (route_pragma_reassoc) and the rebalance on `(a + b + c + d) * 0.25`
/// (route_pragma_rebalance). Each program is the drm-shim's to the byte.
#[test]
fn the_invariant_all_pragma_leaves_a_built_in_output_as_mesa_26_2_1() {
    let cases = [
        (
            "route_zero_pragma",
            td!("route_zero_pragma.vert"),
            td!("route_zero_pragma.frag"),
            td!("route_zero_pragma.expect.json"),
        ),
        (
            "route_pragma_reassoc",
            td!("route_pragma_reassoc.vert"),
            td!("route_pragma_reassoc.frag"),
            td!("route_pragma_reassoc.expect.json"),
        ),
        (
            "route_pragma_rebalance",
            td!("route_pragma_rebalance.vert"),
            td!("route_pragma_rebalance.frag"),
            td!("route_pragma_rebalance.expect.json"),
        ),
    ];
    for (name, vs, fs, json) in cases {
        let (v, f) = link_stages(vs, fs).unwrap_or_else(|r| panic!("{name}: refused: {r:?}"));
        check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
        check_fs_stage(&f, vs, fs, json, VIEWPORT_64X64);
    }
    /* the zero product is folded: v alone is stored */
    let (v, _) = link_stages(td!("route_zero_pragma.vert"), td!("route_zero_pragma.frag")).expect("links");
    let generic: Vec<_> = v.info.varyings.iter().filter(|s| s.section == Section::Generic).collect();
    assert_eq!(generic.len(), 1, "{generic:?}");
}

/// A program whose vertex shader, built for its fragment shader's reads,
/// no longer reads an attribute below one it reads (route_attr_gap: `a_w`
/// fed only the unread `w`, `a_v` is location 2): Mesa numbers the
/// attributes it reads 0..n in location order (`a_v` is `LD_ATTR` index 1
/// in route_attr_gap.expect.json), and so does the program's vertex
/// shader (issue #6470; nir.rs `build`, `Nir::attribute_record`): the
/// program links with Mesa's words and two attribute records, `a_v`'s the
/// second. The shader alone stores `w` too and reads `a_v` as record 2.
#[test]
fn a_program_whose_vertex_shader_reads_fewer_attributes_numbers_them_as_mesa_26_2_1() {
    let (vs, fs, json) = (td!("route_attr_gap.vert"), td!("route_attr_gap.frag"), td!("route_attr_gap.expect.json"));
    let index = |w: &u64| text(*w).starts_with("LD_ATTR_IMM.v2.f32").then(|| text(*w).contains("index:0x1"));
    let words = region(json, "vs.varying").expect("vs.varying").words;
    assert_eq!(words.iter().filter_map(index).collect::<Vec<_>>(), [true], "Mesa reads a_v as attribute 1");
    let (v, _) = check_program(vs, fs, json);
    let mut records = v.info.attributes.clone();
    records.sort_unstable();
    assert_eq!(records, [(0, 0), (2, 1)], "location, record: a_w is not read");
    assert_eq!(records.len(), attribute_records(json).len(), "Mesa's Attribute descriptors");
    let alone = compile_alone(SHC_STAGE_VERTEX, vs).expect("the vertex shader alone");
    let mut records = alone.info.attributes.clone();
    records.sort_unstable();
    assert_eq!(records, [(0, 0), (1, 1), (2, 2)], "alone, w is stored");
    assert!(compile_alone(SHC_STAGE_FRAGMENT, fs).is_ok());
}

/// Two equal lanes merged by the link (fsload_dup_swz: `q = p.yx`, so q
/// is read from p) through the back end's entry points: the fragment
/// shader compiled with the vertex shader's lanes lists `q` with no
/// component (it reads p), the program's vertex shader stores p alone, and
/// `link_shaders_mali` pairs what each record keeps: a varying neither
/// keeps a slot for is not a missing slot. Both programs are the
/// drm-shim's (fsload_dup_swz.expect.json).
#[test]
fn equal_lanes_merged_at_link_pair_through_the_entry_points() {
    let (vs, fs, json) = (td!("fsload_dup_swz.vert"), td!("fsload_dup_swz.frag"), td!("fsload_dup_swz.expect.json"));
    let (v, f) = link_stages(vs, fs).unwrap_or_else(|r| panic!("refused: {r:?}"));
    check_vs_stage(&v, vs, fs, json, VIEWPORT_64X64);
    check_fs_stage(&f, vs, fs, json, VIEWPORT_64X64);
    let generic = |s: &Stage| s.info.varyings.iter().filter(|x| x.section == Section::Generic).count();
    assert_eq!(generic(&v), 1, "p alone: {:?}", v.info.varyings);
}

/// A varying only an expression the link moved into the vertex shader
/// reads loses its store ([`super::program_reads`]; Mesa's
/// `try_move_postdominator`, nir_opt_varyings.c:4440-4494:
/// deqp_mixprec3_hp2_sum's `v_in1`, whose `.x` the moved `v_in0.z + v_in1.x`
/// takes, byte-equal in tests/mali_deqp_d/mali_deqp_mixprec3.rs). A varying the moved
/// expression reads and another live use reads too keeps it, even when our
/// back end folds that other use away and the fragment shader loads nothing
/// of it (`vec4(v_in1.x, 1.0, 0.0, 0.0) * vec4(0.0, 1.0, 0.0, 0.0)`, a
/// product with a constant of a zero lane, which Mesa's link keeps as
/// route_folded_read measures): Mesa's load keeps that use, so its store
/// stays.
#[test]
fn a_varying_read_only_by_a_moved_expression_loses_its_store_and_one_with_another_use_keeps_it() {
    const VS: &str = "attribute highp vec4 a_position;\nattribute highp vec4 a_in0;\nattribute highp vec4 a_in1;\n\
        varying highp vec4 v_in0;\nvarying highp vec4 v_in1;\n\
        void main()\n{\n    gl_Position = a_position;\n    v_in0 = a_in0;\n    v_in1 = a_in1;\n}\n";
    let fs = |colour: &str| {
        format!(
            "precision highp float;\nvarying vec4 v_in0;\nvarying vec4 v_in1;\n\
             void main()\n{{\n    float res = v_in0.z + v_in1.x;\n    gl_FragColor = {colour};\n}}\n"
        )
    };
    /* the old path's link of a moved expression (the shader NIR path's
     * program is Mesa's link as a whole: deqp_mixprec3_hp2_sum) */
    let _old = OldPathAlone::hold();
    let stored = |colour: &str| {
        let (v, f) = link_stages(VS, &fs(colour)).unwrap_or_else(|r| panic!("{colour}: refused: {r:?}"));
        /* the sum moved: the fragment shader loads `v_in0`'s `.z` lane alone */
        let read: Vec<_> =
            f.info.varyings.iter().filter(|s| s.section == Section::Generic).map(|s| s.varying).collect();
        let mask0 = f.info.varyings.iter().find(|s| s.varying == Some(0)).map(|s| s.mask);
        assert_eq!(mask0, Some(0b100), "{colour}: the moved sum in v_in0.z: {read:?}");
        v.info.varyings.iter().any(|s| s.section == Section::Generic && s.varying == Some(1))
    };
    /* only the moved sum reads `v_in1` */
    assert!(!stored("vec4(res, 0.0, 0.0, 1.0)"), "v_in1 is stored");
    /* a zero product Mesa folds before its link: no use */
    assert!(!stored("vec4(res, v_in1.x * 0.0, 0.0, 1.0)"), "v_in1 is stored");
    /* another use of the same lane, folded by our back end only */
    assert!(
        stored("vec4(res, 0.0, 0.0, 1.0) + vec4(v_in1.x, 1.0, 0.0, 0.0) * vec4(0.0, 1.0, 0.0, 0.0)"),
        "v_in1 is not stored"
    );
}

/// A float varying set from a folded vector swizzle, then set again on one
/// side of an `if` from a folded `float(q)` of an int constant (dEQP
/// conditionals.combined.37's `g`): the swizzle's constant fills every lane
/// of the source and the conversion's only the first, so with every source
/// lane stored, lane y joins 2.0 with an undef (a `sel` the link's constant
/// pass refuses with `ControlFlow`). The store holds the declared lane
/// alone and `vs_constants` returns it. Revert check: without nir.rs's trim
/// of a varying's store to its declared components this test fails with
/// `ControlFlow` (`g = 2.0` on the `if` side does not: a literal fills
/// every lane, as the swizzle does).
#[test]
fn a_float_varying_set_on_one_side_of_an_if_keeps_its_lane() {
    let vs = "attribute vec4 p;\nattribute float r;\nconst int q = 2;\nvarying mediump float g;\n\
              void main()\n{\n\tgl_Position = p;\n\tg = vec4(2.0, 1.0, 3.0, 4.0).yx.t;\n\
              \tif (r > 0.0)\n\t\tg = float(q);\n}\n";
    let v = store::with_scratch(|s| super::vs_constants(vs.as_bytes(), s)).expect("free");
    let v = v.unwrap_or_else(|e| panic!("vs_constants refused: {e:?}"));
    assert_eq!(v.get(0, 0), Some(2.0f32.to_bits()), "{v:?}");
}

/// deqp_loops2_vs_ret_dynamic_loop_never
/// (`return.return_in_dynamic_loop_never_vertex`, item `loopvertex`,
/// tests/mali_deqp_e/mali_deqp_vsloop5.rs): `for (i < ui_one) { if (false) return
/// coords; coords = coords.wzyx; }` in an inlined function. The `if
/// (false)` side, where the inlined call's result slot and its flag are
/// stored, is dropped, so the loop carries `coords` and the counter only
/// (nir/kept.rs `vs_visit_live`): Mesa's kept loop, 27 words, Mesa's 24
/// and the cap's 3, the counter's moves one register up.
#[test]
fn deqp_loops2_vs_ret_dynamic_loop_never_is_mesa_26_2_1_with_the_loop_cap() {
    check_deqp_vs_loop(
        td!("deqp_loops2_vs_ret_dynamic_loop_never.vert"),
        td!("deqp_loops2_vs_ret_dynamic_loop_never.frag"),
        td!("deqp_loops2_vs_ret_dynamic_loop_never.expect.json"),
        &[
            CapEdit::Fix(1, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
            CapEdit::Add(2, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(4, 0x0091c60000000040), // MOV.i32 r6, r0^ (Mesa: r5)
            CapEdit::Fix(5, 0x0091c70000000041), // MOV.i32 r7, r1^ (Mesa: r6)
            CapEdit::Add(9, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(10, 0x00f8c30480c0c005), // ICMP_OR.s32.lt.m1 r3, r5, 0x0, 0x0
            CapEdit::Fix(11, 0x00f8c30280438b44), // ICMP_OR.s32.ge.m1 r3, r4^, u5.w1, r3^ (Mesa: .., 0x0)
            CapEdit::Fix(14, 0x0091c20000000047), // MOV.i32 r2, r7^ (Mesa: r6^)
            CapEdit::Fix(15, 0x0091c30000000046), // MOV.i32 r3, r6^ (Mesa: r5^)
            CapEdit::Fix(16, 0x501fc017fffff2c0), // BRANCHZ.eq.reconverge 0x0, offset:-14 (Mesa: offset:-12)
            CapEdit::Fix(18, 0x006146029a000002), // STORE.i32.estream.slot2 @r6, .. (Mesa: @r5)
            CapEdit::Fix(22, 0x006147021a000044), // STORE.i32.estream.slot0 @r7, .. (Mesa: @r6)
        ],
    );
}
