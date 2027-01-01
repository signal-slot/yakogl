// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Shared byte-compare of a Mali program against a Mesa 26.2.1 reference,
//! for the `tests/mali_deqp_*/` targets and `tests/mali_snir`. Include it with `mod mali_ref;` (the way
//! `tests/common` is used); the including test carries
//! `#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]`.
//!
//! A reference is `tools/mali/testdata/<name>.{vert,frag,expect.json}`: the
//! pair and pan_shc's per-region record of what Mesa's drm-shim draw gave
//! (`vs.position`, `vs.varying`, `fs.fragment`: words, `work_reg_count`,
//! `preload`, `fau`; and the top-level `secondary_offset`), the gm2_*
//! format of `tools/mali/testdata/cases.txt`.
//!
//! * [`Reference::load`] reads one; [`compile_pair`] builds a pair the way
//!   glCompileShader and glLinkProgram do on the Mali (the vertex shader
//!   again for the fragment shader with no map, `compile_vs_linked`, then
//!   `link`), as `tests/mali_glmark2_corpus.rs` does.
//! * [`assert_matches`] compares per region: the words (a differing word is
//!   listed with both disassemblies), the facts, the FAU words (computed
//!   for gl_ref.py's draw, a 64x64 target or the size [`DRAWN_AT`] declares,
//!   and its `--uniform-values`),
//!   the secondary offset and the zero padding. Every `deqp_*` reference
//!   is compared this way. [`assert_matches_unset`] is for a reference of
//!   another family drawn without that option (`gm2_*`, `varymerge_*`),
//!   every uniform word 0; it refuses a `deqp_*` name.
//! * Struct uniforms: gl_ref.py's `--uniform-values` sets every struct
//!   member by its dEQP name (`u.m2[1]`, `u[2].m1`, `u.m1.ms2[0].mss1`),
//!   each the next value index ([`uniform_leaves`], `uniform_settings()`
//!   in gl_ref.py), and Mesa uploads a mediump member as an fp32 word
//!   ([`uniform_value`]). [`differences`] compares a reference with those
//!   values. Whether a draw set them is not in the expect.json, so the
//!   references drawn without them are the explicit list
//!   [`DRAWN_WITHOUT_MEMBERS`], compared against every uniform word 0
//!   ([`differences_members`] takes it from the caller instead, for a
//!   program that is not a reference on disk by its own name).
//!   `tests/mali_ref_selftest.rs` checks the member values against
//!   gl_ref.py's for the `deqp_fclane2_*` shapes.
//! * A vertex cube: a build that reports ES 2.0 (`report-es2`) reads a cube
//!   map of a vertex shader as six array layers ([`layered_vertex_cube`]),
//!   so that stage cannot be Mesa's words. [`differences`], and everything
//!   here that compares with it, then compares the fragment stage alone and
//!   holds the vertex stage to the layered form ([`unlayered`]). No test
//!   lists such references or filters their differences itself.
//! * [`assert_refused`]: the pair refuses by construction (a table's
//!   limit), with the code generator's `MaliError` text containing a given
//!   text.
//! * [`assert_gap_or_compiles`] / [`assert_gap_or_compiles_ref`] /
//!   [`refusal_change`]: a shape no lowering takes yet is refused as a gap
//!   or compiles; with a reference, it compiles to Mesa's words or fails,
//!   unless the test marks it as differing ([`differing_refusal_change`],
//!   with its cause). A gap that closes with Mesa's words is never a
//!   failure.
//! * [`unlowered_change`] / [`assert_unlowered`]: a reference a test does
//!   not list as lowered (its REFUSED list) compiles byte-equal (printed:
//!   move it to LOWERED), compiles to other words only when marked
//!   [`Product::Differs`], or is refused as a gap ([`is_gap`]; the text is
//!   printed, never compared). A test never pins which gap refuses a
//!   program, nor that a program is still refused: each such pin was a
//!   fact that two parallel compiler changes shared, and a change that
//!   moved a program forward broke the other's test. Main was red four
//!   times in four days that way (issue #33791). A REFUSED row keeps what
//!   refused it when written, printed only. A refusal by construction (a
//!   table's limit) is [`assert_refused`]'s, whose text is a contract.
//! * [`assert_contract`] / [`assert_contract_with`]: the contract of a
//!   family of references, every one on disk of a prefix: the byte-equal
//!   ones stay byte-equal, the compiling ones keep compiling, and every
//!   other one compiles or is refused as a gap ([`is_gap`]), never a
//!   back-end defect or a panic.
//!
//! What the public API reaches: everything above. The words are
//! `ShcShader::usc_words`, the facts are `MaliShader::of(&sh)`
//! (`work_reg_count`, `preload`, `secondary`, `fau`), the uniform rows are
//! `ShcShader::uniforms`. Not reached: the unit tests' `compile_linked`
//! path (the vertex shader's constant lanes through `vs_constants` /
//! `compile_fs_for_vs`, private functions) and the loop-cap edits
//! (`CapEdit`): a reference whose result depends on them is compared by
//! the unit tests in `src/shaderc/online/mali/tests.rs`, not here. On the
//! shader NIR path a kept loop's pass counter, the back end's one
//! deliberate deviation from Mesa, is left out of the compare
//! ([`differences_but_cap`]). This
//! module runs the link the GL core runs (`src/gl/program.rs`).
#![allow(dead_code)]
use core::ffi::c_char;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;
use yakogl::mali::frame::{f32_to_f16, fb_wpos_y_transform};
use yakogl::shaderc::online::mali::bir::Sysval;
use yakogl::shaderc::online::mali::fau::FauWord;
use yakogl::shaderc::online::mali::isa;
use yakogl::shaderc::online::mali::{MaliShader, Secondary};
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

const LOG: usize = 4096;

/// The width and height of gl_ref.py's default draw.
const DEFAULT_DRAW_SIZE: u32 = 64;

/// The references drawn at another size than [`DEFAULT_DRAW_SIZE`]: the
/// program each expect.json names in `trace`, and the width and height of its
/// target. These are vs_cube_edge_draw.py's (a 256x256 framebuffer object
/// and `glViewport(0, 0, 256, 256)`).
const DRAWN_AT: &[(&str, u32)] = &[("cube_lod_fs", 256), ("cube_lod_vs", 256), ("vs_cube_edge", 256)];

/// The size the reference `json` was drawn at ([`DRAWN_AT`]).
fn draw_size(json: &str) -> u32 {
    let trace = after(json, "trace").and_then(|t| t.strip_prefix('"')?.split_once(".trace\""));
    DRAWN_AT.iter().find(|d| trace.is_some_and(|t| t.0 == d.0)).map_or(DEFAULT_DRAW_SIZE, |d| d.1)
}

/// Component `c` of the viewport's scale, and of its offset too, in a draw
/// of `size` by `size` with the viewport all of it and depth range 0,1:
/// (size / 2, size / 2, 0.5).
fn viewport(size: u32, c: u8) -> f32 {
    [size as f32 / 2.0, size as f32 / 2.0, 0.5][usize::from(c)]
}

/// A reference on disk.
pub struct Reference {
    pub name: String,
    pub vs: String,
    pub fs: String,
    pub json: String,
    /// The draw set the uniforms (gl_ref.py's `--uniform-values`, the
    /// default of `tools/mali/deqp_ref.sh`): each FAU word of a uniform is
    /// compared against that value. False for a reference drawn without it
    /// ([`Reference::load_unset`]): every uniform word is 0.
    pub uniform_values: bool,
}

impl Reference {
    pub fn load(name: &str) -> Reference {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
        let read = |ext: &str| {
            let p = dir.join(format!("{name}.{ext}"));
            std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        };
        Reference {
            name: name.to_string(),
            vs: read("vert"),
            fs: read("frag"),
            json: read("expect.json"),
            uniform_values: true,
        }
    }

    /// [`Reference::load`] of a reference drawn without `--uniform-values`
    /// (`drm_shim_ref.sh run`, as the `gm2_*` families are). Not for a
    /// `deqp_*` reference: [`differences`] sees by itself what its draw set
    /// ([`DRAWN_WITHOUT_MEMBERS`]).
    pub fn load_unset(name: &str) -> Reference {
        assert!(!name.starts_with("deqp_"), "{name}: a deqp_* reference is drawn with --uniform-values; use load");
        Reference { uniform_values: false, ..Reference::load(name) }
    }
}

/// One stage as the tests read it: its words and facts, copied out.
pub struct Stage {
    pub code: Vec<u64>,
    pub work_reg_count: u8,
    pub preload: u64,
    /// (offset in bytes, preload, work_reg_count) of the varying program.
    pub secondary: Option<(u32, u64, u8)>,
    /// The offset in bytes of the position program without the point size
    /// store (`MaliShader::no_psiz_offset`), which a draw of triangles runs.
    pub no_psiz: Option<u32>,
    pub fau: Vec<FauWord>,
    /// The uniform rows (name, first dword, dwords, GL type).
    pub uniforms: Vec<(String, u16, u16, u16)>,
}

pub struct Pair {
    pub vs: Stage,
    pub fs: Stage,
}

impl Pair {
    /// The digest of what a reference compares of the program (each
    /// stage's words, work registers, preload, FAU words and varying
    /// program): equal digests, equal programs. The facts are printed in
    /// the form the unit tests' route measure printed them (tests.rs
    /// `route_digest`), so a digest is the same on both sides of the move
    /// of the measure to this module.
    pub fn digest(&self) -> String {
        let facts = |s: &Stage| {
            let secondary =
                s.secondary.map(|(offset, preload, work_reg_count)| Secondary { offset, preload, work_reg_count });
            format!("{:?}", (&s.code, s.work_reg_count, s.preload, &s.fau, secondary))
        };
        format!("{:016x}", fnv1a(format!("{}|{}", facts(&self.vs), facts(&self.fs)).as_bytes()))
    }
}

fn log_text(log: &[c_char]) -> String {
    let s: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    s.trim().replace('\n', " / ")
}

/// The code generator's message (`MaliError::message`) out of a compile
/// log, or the whole log when the refusal is not the code generator's.
fn message(log: &str) -> String {
    for stage in ["vertex", "fragment"] {
        let pre = format!("online shaderc: the code generator refused this {stage} shader: Mali(");
        if let Some(m) = log.strip_prefix(&pre).and_then(|m| m.strip_suffix(')')) {
            return m.to_string();
        }
    }
    log.to_string()
}

fn compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    compile_rc(stage, src).map_err(|(_, log)| message(&log))
}

/// glCompileShader of `src`: Err is the entry point's return code and its
/// whole log.
fn compile_rc(stage: u32, src: &str) -> Result<ShcShader, (i32, String)> {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; LOG];
    let z = format!("{src}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, z.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Ok(out)
    } else {
        Err((rc, log_text(&log)))
    }
}

/// The FNV-1a hash of `bytes`: a digest that is the same in every build
/// (std's hasher is not), so that two measures of two trees compare.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// One record's words and facts, copied out (a stage another entry point
/// made, as `tests/mali_snir_sysval.rs` takes the shader NIR path's).
pub fn stage_of(sh: &ShcShader) -> Stage {
    let code = sh.usc_words().chunks(2).map(|c| c[0] as u64 | (c[1] as u64) << 32).collect();
    let uniforms = if sh.uniforms.is_null() {
        Vec::new()
    } else {
        // SAFETY: the rows live in the record's keep memory, as long as `sh`.
        let rows = unsafe { core::slice::from_raw_parts(sh.uniforms, sh.num_uniforms as usize) };
        rows.iter()
            .map(|u| {
                let b: Vec<u8> = u.name.iter().map(|&b| b as u8).take_while(|&b| b != 0).collect();
                (String::from_utf8_lossy(&b).into_owned(), u.dword_off, u.dwords, u.gl_type)
            })
            .collect()
    };
    let m = MaliShader::of(sh).expect("a Mali record");
    Stage {
        code,
        work_reg_count: m.work_reg_count,
        preload: m.preload,
        secondary: m.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: m.no_psiz_offset,
        fau: m.fau.to_vec(),
        uniforms,
    }
}

/// A pair as glCompileShader and glLinkProgram build it on the Mali
/// (`src/gl/program.rs`): both shaders compile, the vertex shader is built
/// again for the fragment shader (`compile_vs_linked` with no map), then
/// the link. Err is the first refusal: the code generator's message, or the
/// log when it is not the code generator's.
pub fn compile_pair(vs_src: &str, fs_src: &str) -> Result<Pair, String> {
    route(vs_src, fs_src).program.map_err(|r| r.text())
}

/// A step of glCompileShader and glLinkProgram on the Mali.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// glCompileShader of the vertex shader (`compile`).
    Vertex,
    /// glCompileShader of the fragment shader (`compile`).
    Fragment,
    /// glLinkProgram's vertex shader for the fragment shader
    /// (`compile_vs_linked` with no map).
    VsLinked,
    /// glLinkProgram's `link`.
    Link,
}

impl Step {
    /// The step's name in a measure row (tools/mali/route.sh).
    pub fn name(self) -> &'static str {
        match self {
            Step::Vertex => "vs",
            Step::Fragment => "fs",
            Step::VsLinked => "vs_linked",
            Step::Link => "link",
        }
    }
}

/// A program refused on the route: the step, its return code and the log
/// the entry point wrote.
#[derive(Clone, Debug)]
pub struct Refusal {
    pub step: Step,
    pub rc: i32,
    pub log: String,
}

impl Refusal {
    /// The refusal's text as [`compile_pair`] gives it: the code
    /// generator's message, or the link's log.
    pub fn text(&self) -> String {
        match self.step {
            Step::Link => self.log.clone(),
            _ => message(&self.log),
        }
    }
}

/// A program as the GL core builds it, with each stage's own compile.
pub struct Route {
    /// glCompileShader of each stage, both made whatever the other's
    /// outcome (the GL core compiles each shader object by itself): Err is
    /// the return code and the log.
    pub vs: Result<(), (i32, String)>,
    pub fs: Result<(), (i32, String)>,
    /// The program: Err is the first refusal in the GL core's order (the
    /// vertex compile, the fragment compile, `compile_vs_linked`, `link`).
    pub program: Result<Pair, Refusal>,
}

/// The program of `vs_src` and `fs_src` through the back end's entry
/// points in the GL core's order ([`compile_pair`]), keeping each step.
pub fn route(vs_src: &str, fs_src: &str) -> Route {
    route_one(vs_src, fs_src, true)
}

/// [`route`] with the kept loops' pass counter left out, on the shader NIR
/// path (feature `mali-shader-nir`; None without it: the old walks have no
/// such switch). The counter is this back end's one deliberate deviation
/// from Mesa (docs/notes/mali-loop-board-failures.md), so this is the
/// program whose words are Mesa's. No record of it stays in the back end's
/// cache.
pub fn route_without_loop_cap(vs_src: &str, fs_src: &str) -> Option<Route> {
    cfg!(mali_snir).then(|| route_one(vs_src, fs_src, false))
}

fn route_one(vs_src: &str, fs_src: &str, cap: bool) -> Route {
    /* the compiler's scratch arena and record cache are process-wide, and
     * the test harness runs tests on threads: one pair at a time. The
     * library's re-entrant lock first (every compile takes it inside), so
     * that a test that holds it around its own compiles (a target of many
     * modules in one process, issue #33182) and this pair take their locks
     * in one order, and the forget below never runs beside another thread's
     * compile */
    #[cfg(feature = "host-test")]
    let _serial = yakogl::shaderc::online::store::test_lock();
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    #[cfg(mali_snir)]
    if !cap {
        let r = yakogl::shaderc::online::mali::snir::loop_cap::without(|| route_steps(vs_src, fs_src));
        yakogl::shaderc::online::backend::forget_compiled();
        return r;
    }
    let _ = cap;
    route_steps(vs_src, fs_src)
}

fn route_steps(vs_src: &str, fs_src: &str) -> Route {
    let v = compile_rc(SHC_STAGE_VERTEX, vs_src);
    let f = compile_rc(SHC_STAGE_FRAGMENT, fs_src);
    let own = |r: &Result<ShcShader, (i32, String)>| r.as_ref().map(|_| ()).map_err(Clone::clone);
    let (vs_own, fs_own) = (own(&v), own(&f));
    let refused = |step, (rc, log)| Refusal { step, rc, log };
    let program = match (v, f) {
        (Err(e), _) => Err(refused(Step::Vertex, e)),
        (_, Err(e)) => Err(refused(Step::Fragment, e)),
        (Ok(vs), Ok(mut fs)) => link_pair(vs_src, vs, &mut fs).map(|vs| Pair { vs: stage_of(&vs), fs: stage_of(&fs) }),
    };
    Route { vs: vs_own, fs: fs_own, program }
}

/// glLinkProgram's two steps: the vertex shader for the fragment shader,
/// then the link, which may replace `fs`. Ok is the program's vertex shader.
fn link_pair(vs_src: &str, vs: ShcShader, fs: &mut ShcShader) -> Result<ShcShader, Refusal> {
    let mut log = [0 as c_char; LOG];
    let relink = yakogl::shaderc::online::SHC_ONLINE.compile_vs_linked.expect("the online back end relinks");
    let vs_z = format!("{vs_src}\0");
    let mut out = ShcShader::ZERO;
    // SAFETY: a NUL-terminated source, no map, a valid fragment shader, a
    // real output and a log of the size announced.
    let rc = unsafe {
        relink(vs_z.as_ptr() as *const c_char, core::ptr::null(), &*fs, &mut out, log.as_mut_ptr(), log.len())
    };
    let vs = match rc {
        0 => out,
        1 => vs,
        _ => return Err(Refusal { step: Step::VsLinked, rc, log: log_text(&log) }),
    };
    let link = yakogl::shaderc::online::SHC_ONLINE.link.expect("the online back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { link(&vs, fs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err(Refusal { step: Step::Link, rc, log: log_text(&log) });
    }
    Ok(vs)
}

/* ---- the reference's side --------------------------------------------- */

#[derive(Debug, Default)]
struct Region {
    words: Vec<u64>,
    work_reg_count: u8,
    preload: u64,
    /// `None` for a whole list that is `null`; inside a list a `null`
    /// word is `None`: pan_shc leaves the words the driver fills (the
    /// viewport, the uniforms) unspecified, and they compare equal to
    /// anything.
    fau: Option<Vec<Option<u32>>>,
}

fn after<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("\"{key}\":");
    s.find(&k).map(|i| s[i + k.len()..].trim_start())
}

fn hex_array(s: &str) -> Option<Vec<u64>> {
    if s.starts_with("null") {
        return None;
    }
    let end = s.find(']')?;
    Some(s[1..end].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect())
}

/// A `fau` list: a hex word is `Some`, a `null` entry `None`, so the list
/// keeps its positions (a whole `null` list is `None`).
pub fn fau_list(s: &str) -> Option<Vec<Option<u32>>> {
    if s.starts_with("null") {
        return None;
    }
    let end = s.find(']')?;
    Some(
        s[1..end]
            .split(',')
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .map(|x| if x == "null" { None } else { u32::from_str_radix(x.trim_matches('"'), 16).ok() })
            .collect(),
    )
}

fn region(json: &str, name: &str) -> Option<Region> {
    let r = after(json, name)?;
    let end = r.find("\n  }").unwrap_or(r.len());
    let r = &r[..end];
    let num = |k: &str| after(r, k).map(|t| t.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or(""));
    Some(Region {
        words: hex_array(after(r, "words")?)?,
        work_reg_count: num("work_reg_count")?.parse().ok()?,
        preload: u64::from_str_radix(after(r, "preload")?.trim_matches('"').get(2..18)?, 16).ok()?,
        fau: fau_list(after(r, "fau")?),
    })
}

fn secondary_offset(json: &str) -> Option<u32> {
    after(json, "secondary_offset")?.split(',').next()?.trim().parse().ok()
}

/* ---- comparison -------------------------------------------------------- */

fn trim(w: &[u64]) -> Vec<u64> {
    let mut v = w.to_vec();
    while v.last() == Some(&0) {
        v.pop();
    }
    v
}

fn describe(w: u64) -> String {
    let mut s = String::new();
    match isa::describe_word(w, &mut s) {
        Ok(()) => s,
        Err(e) => format!("{e:?}"),
    }
}

/// None when equal; else every differing word with both disassemblies.
pub fn word_diff(name: &str, ours: &[u64], theirs: &[u64]) -> Option<String> {
    if ours == theirs {
        return None;
    }
    let mut m = format!("{name}: {} words ours, {} reference\n", ours.len(), theirs.len());
    for i in 0..ours.len().max(theirs.len()) {
        let (o, t) = (ours.get(i), theirs.get(i));
        let mark = if o == t { ' ' } else { '*' };
        let _ = writeln!(
            m,
            "{mark}[{i:2}] ours {:<18} {}\n      ref  {:<18} {}",
            o.map_or("(none)".into(), |w| format!("{w:016x}")),
            o.map_or(String::new(), |w| describe(*w)),
            t.map_or("(none)".into(), |w| format!("{w:016x}")),
            t.map_or(String::new(), |w| describe(*w)),
        );
    }
    Some(m)
}

/// A program's text without comments (`/* */` and `//`, as gl_ref.py's
/// `strip_comments`).
fn strip_comments(text: &str) -> String {
    let mut t = String::new();
    let mut rest = text;
    while let Some(a) = rest.find("/*") {
        t.push_str(&rest[..a]);
        rest = rest[a..].find("*/").map_or("", |b| &rest[a + b + 2..]);
    }
    t.push_str(rest);
    t.lines().map(|l| l.find("//").map_or(l, |i| &l[..i])).collect::<Vec<_>>().join("\n")
}

/// The `#define NAME <int>` macros of a text (gl_ref.py's `_scan_defines`).
fn defines(text: &str) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    for l in text.lines() {
        let l = l.trim_start();
        let Some(rest) = l.strip_prefix('#') else { continue };
        let w: Vec<&str> = rest.split_whitespace().collect();
        if let ["define", name, value] = w[..] {
            if let Ok(v) = value.trim_matches(['(', ')']).parse() {
                out.push((name.to_string(), v));
            }
        }
    }
    out
}

/// An array size (gl_ref.py's `_resolve_size`): a literal, a `#define`d
/// integer, or a sum of those; None when not an array.
fn array_size(tok: Option<&str>, defs: &[(String, u32)]) -> Option<u32> {
    let tok = tok?.trim();
    if tok.contains('+') {
        return Some(tok.split('+').map(|t| array_size(Some(t), defs).expect("an array size gl_ref.py reads")).sum());
    }
    tok.parse().ok().or_else(|| defs.iter().find(|d| d.0 == tok).map(|d| d.1))
}

/// `name` or `name[size]`, split.
fn declarator(decl: &str) -> (&str, Option<&str>) {
    match decl.find('[') {
        Some(i) => (decl[..i].trim(), Some(decl[i + 1..].trim_end().trim_end_matches(']'))),
        None => (decl.trim(), None),
    }
}

/// A named struct: its name and its members (name, type, array size or
/// None) in declaration order.
type Struct = (String, Vec<(String, String, Option<u32>)>);

/// The named structs of the texts (gl_ref.py's `struct_types()`), the first
/// definition of a name winning.
fn struct_types(texts: &[&str]) -> Vec<Struct> {
    let mut out: Vec<Struct> = Vec::new();
    for text in texts {
        let t = strip_comments(text);
        let defs = defines(&t);
        let mut rest = t.as_str();
        while let Some(i) = rest.find("struct") {
            let before_ok = i == 0 || !rest.as_bytes()[i - 1].is_ascii_alphanumeric() && rest.as_bytes()[i - 1] != b'_';
            rest = &rest[i + "struct".len()..];
            let (Some(open), true) = (rest.find('{'), before_ok) else { continue };
            let name = rest[..open].trim();
            let Some(close) = rest[open..].find('}') else { break };
            let body = &rest[open + 1..open + close];
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || body.contains('{') {
                continue;
            }
            let mut members = Vec::new();
            for stmt in body.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                let mut w = stmt.split_whitespace().peekable();
                if w.peek().is_some_and(|p| matches!(*p, "lowp" | "mediump" | "highp")) {
                    w.next();
                }
                let ty = w.next().unwrap_or("").to_string();
                for decl in w.collect::<Vec<_>>().join(" ").split(',') {
                    let (m, size) = declarator(decl);
                    members.push((m.to_string(), ty.clone(), array_size(size, &defs)));
                }
            }
            if !out.iter().any(|s| s.0 == name) {
                out.push((name.to_string(), members));
            }
            rest = &rest[open + close..];
        }
    }
    out
}

/// The statements of a text outside every `{ }`: what stands before its
/// `;` or its body, and the body with what follows it up to the `;`
/// (`uniform B { vec4 m; } b;` is `uniform B` and (`vec4 m;`, `b`)). A
/// function's body ends its statement.
fn top_statements(text: &str) -> Vec<(String, Option<(String, String)>)> {
    /* a directive (`#version 100`) is no part of the next statement */
    let t = strip_comments(text);
    let t: String = t.lines().filter(|l| !l.trim_start().starts_with('#')).collect::<Vec<_>>().join("\n");
    let mut out = Vec::new();
    let mut rest = t.as_str();
    while let Some(i) = rest.find([';', '{']) {
        let head = rest[..i].trim().to_string();
        if rest[i..].starts_with(';') {
            out.push((head, None));
            rest = &rest[i + 1..];
            continue;
        }
        let mut depth = 0;
        let close = rest[i..].find(|c| {
            depth += i32::from(c == '{') - i32::from(c == '}');
            depth == 0
        });
        let Some(close) = close else { break };
        let body = rest[i + 1..i + close].to_string();
        rest = &rest[i + close + 1..];
        let function = head.ends_with(')');
        let end = if function { None } else { rest.find(';') };
        out.push((head, Some((body, end.map_or(String::new(), |e| rest[..e].trim().to_string())))));
        rest = end.map_or(rest, |e| &rest[e + 1..]);
    }
    out
}

/// What the uniform rows of the texts' uniform blocks are named from: a
/// block's instance name (`b` of `b.m`, `b[1].m`), or each member's name
/// when it has none. gl_ref.py binds no buffer and sets no member.
pub fn block_names(vs: &str, fs: &str) -> Vec<String> {
    let mut out = Vec::new();
    for text in [vs, fs] {
        for (head, body) in top_statements(text) {
            let Some((members, instance)) = body else { continue };
            if !head.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|w| w == "uniform") {
                continue;
            }
            if !instance.is_empty() {
                out.push(declarator(&instance).0.to_string());
                continue;
            }
            for m in members.split(';').map(str::trim).filter(|m| !m.is_empty()) {
                /* `layout(row_major) highp mat4 a, b[2]`: the last word before
                 * each comma or size */
                let m = m.rsplit_once(')').map_or(m, |(_, m)| m);
                out.extend(m.split(',').filter_map(|d| declarator(d).0.split_whitespace().last().map(str::to_string)));
            }
        }
    }
    out
}

/// Whether the uniform row `name` is a member of a block of `blocks`
/// ([`block_names`]).
fn in_block(blocks: &[String], name: &str) -> bool {
    blocks.iter().any(|b| name.split(['.', '[']).next() == Some(b.as_str()))
}

const SAMPLERS: &[&str] = &["sampler2D", "samplerCube", "sampler3D", "sampler2DShadow", "samplerExternalOES"];

/// The uniforms gl_ref.py's `--uniform-values` numbers, in its
/// `uniform_settings()` order, as (GL name, type): value index k of the
/// k-th entry. The uniforms are those of `uniforms()`, the vertex shader's,
/// then the fragment shader's not already declared; a sampler keeps its
/// place; a struct uniform is its members (`uniform_leaves()`), depth first
/// in declaration order, each by the name dEQP sets it with: `u.m0`, an
/// array member element by element `u.m2[0]`, an array of structs element
/// by element `u[0].m0`, a nested struct `u.m1.ms0`. Any other array
/// declarator stays one entry, `u[3]` (its location lookup is -1, so it is
/// never set). Only the statements at the top level are read, as gl_ref.py
/// does: a uniform block and what it holds is none ([`block_names`]).
pub fn uniform_leaves(vs: &str, fs: &str) -> Vec<(String, String)> {
    let structs = struct_types(&[vs, fs]);
    let defs = defines(&(strip_comments(vs) + "\n" + &strip_comments(fs)));
    let mut decls: Vec<(String, String)> = Vec::new();
    for text in [vs, fs] {
        for (stmt, body) in top_statements(text) {
            if body.is_some() {
                continue;
            }
            let w: Vec<&str> = stmt.split_whitespace().collect();
            if w.first() != Some(&"uniform") {
                continue;
            }
            let skip = if matches!(w.get(1), Some(&("lowp" | "mediump" | "highp"))) { 3 } else { 2 };
            let ty = w.get(skip - 1).copied().unwrap_or("");
            let names = w.get(skip..).unwrap_or(&[]).join(" ");
            for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                if !decls.iter().any(|d| d.0 == name) {
                    decls.push((name.to_string(), ty.to_string()));
                }
            }
        }
    }
    fn expand(out: &mut Vec<(String, String)>, structs: &[Struct], name: &str, ty: &str, size: Option<u32>) {
        let elements: Vec<String> = match size {
            None => vec![name.to_string()],
            Some(n) => (0..n).map(|i| format!("{name}[{i}]")).collect(),
        };
        for e in elements {
            match structs.iter().find(|s| s.0 == ty) {
                Some((_, members)) => {
                    for (m, mty, msize) in members {
                        expand(out, structs, &format!("{e}.{m}"), mty, *msize);
                    }
                }
                None => out.push((e, ty.to_string())),
            }
        }
    }
    let mut out = Vec::new();
    for (decl, ty) in decls {
        if SAMPLERS.contains(&ty.as_str()) || !structs.iter().any(|s| s.0 == ty) {
            out.push((decl, ty));
            continue;
        }
        let (name, size) = declarator(&decl);
        expand(&mut out, &structs, name, &ty, array_size(size, &defs));
    }
    out
}

/// The references whose program has struct-member uniform rows and whose
/// draw did not set them: each uniform word of theirs is 0, and is compared
/// so. Drawn before gl_ref.py could set a member (item fclane2-struct of
/// plan #387), or without `--uniform-values`. Every other reference was drawn
/// by `tools/mali/drm_shim_ref.sh ... --uniform-values` with its members
/// set and needs no entry ([`differences`]). A reference's files do not say
/// which it is: add one here only when it is drawn without the values, and
/// take it out in the commit that redraws it with them.
pub const DRAWN_WITHOUT_MEMBERS: &[&str] = &[
    "deqp_fsunif2_random_13",
    "deqp_fsunif3_random_62",
    "deqp_fsunif3_random_9",
    "deqp_fsunif3_random_93",
    "deqp_fsunires_struct_sampler_array",
    "deqp_intval_uniapi_mixm16",
    "deqp_intval_uniapi_mixm16odd",
    "deqp_intval_uniapi_mixvec",
    "deqp_intval_uniapi_texmixed",
    "deqp_intvalvs_rnd82",
    "deqp_ivtex_rand21",
    "deqp_ivtex_rand24",
    "deqp_ivtex_rand25",
    "deqp_ivtex_rand29",
    "deqp_ivtex_rand6",
    "deqp_ivtex_rand79",
    "deqp_ivtex_rand82",
    "deqp_ivtex_rand94",
    "deqp_newtext_texlanes_struct_sampler_nested",
    "deqp_newtext_values_random79",
    "deqp_snir_optvu_rnd37",
    "deqp_snir_sampar_after",
    "deqp_snir_sampar_arrval",
    "deqp_snir_sampar_nested",
    "deqp_snir_sampar_nestedtrim",
    "deqp_snir_sampar_structval",
    "deqp_snir_sampar_unusedval",
    "deqp_snir_smpstruct_rnd37",
    "deqp_snir_smpstruct_rnd51",
    "deqp_snir_smpstruct_rnd82",
    "deqp_snir_smpstruct_struct_sampler_array_frag",
    "deqp_snir_smpstruct_struct_sampler_frag",
    "deqp_snir_ubo_r21",
    "deqp_snsst_array_fs",
    "deqp_snsst_array_vs",
    "deqp_snsst_nested_fs",
    "deqp_snsst_nested_vs",
    "deqp_snsst_sampler_fs",
    "deqp_snsst_sampler_vs",
    "deqp_uniarray_struct",
    "deqp_uniarray_struct_member_fs",
    "deqp_uniarray_struct_member_vs",
    "deqp_unifmp_struct_sampler",
    "deqp_unitype_vsapi_struct",
    "deqp_unitype_vsmat3_light",
    "deqp_unitype_vsstruct_add",
    "deqp_unitype_vsstruct_partial",
    "deqp_unitype_vsstruct_rip",
    "intuni_sharedint",
    "varymerge_structsampler",
    "vsfold_mvstruct",
    "vsfold_xlink",
    "xlink",
];

/// Dwords of one element of an array row of GL type `ty` (the front end's
/// std430 stride, `reflect::type_layout`: a vec3 pads to 4, a mat3's
/// columns to 4).
fn element_dwords(ty: u32) -> u16 {
    use yakogl::gl::consts as gl;
    match ty {
        gl::GL_FLOAT | gl::GL_INT | gl::GL_UNSIGNED_INT | gl::GL_BOOL => 1,
        gl::GL_FLOAT_VEC2 | gl::GL_INT_VEC2 | gl::GL_UNSIGNED_INT_VEC2 | gl::GL_BOOL_VEC2 => 2,
        gl::GL_FLOAT_MAT3x2 => 6,
        gl::GL_FLOAT_MAT2x3 | gl::GL_FLOAT_MAT2x4 | gl::GL_FLOAT_MAT4x2 => 8,
        gl::GL_FLOAT_MAT3 | gl::GL_FLOAT_MAT3x4 => 12,
        gl::GL_FLOAT_MAT4 | gl::GL_FLOAT_MAT4x3 => 16,
        _ => 4,
    }
}

/// The value gl_ref.py's `--uniform-values` gave uniform dword `d`
/// (`uniform_components()`: component c of value index k is 16 (k + 1) +
/// c, k the place of the uniform's entry in `names`, [`uniform_leaves`]),
/// as the word Mesa uploads: fp32 bits (a mediump struct member too), the
/// integer of an `int` / `ivecN` / `uint` / `uvecN`, and of a `bool` / `bvecN` (true where c
/// is even) Mesa's true, all ones, or 0. A row named as an entry is that
/// entry; a struct member's array row (`u.m2`) is its elements' entries
/// (`u.m2[0]`, `u.m2[1]`, ...). Any other array declarator gets none (its
/// location lookup is -1), so 0; so does a member of a uniform block
/// (`blocks`, [`block_names`]), which is no uniform gl_ref.py sets.
pub fn uniform_value(names: &[String], blocks: &[String], rows: &[(String, u16, u16, u16)], d: u16) -> u32 {
    use yakogl::gl::consts as gl;
    let (name, first, _, ty) = rows.iter().find(|r| d >= r.1 && d < r.1 + r.2).expect("a uniform row holds the dword");
    /* the built-in's state, glDepthRangef(0, 1) by default: near, far, diff */
    match name.as_str() {
        "gl_DepthRange.near" => return 0f32.to_bits(),
        "gl_DepthRange.far" | "gl_DepthRange.diff" => return 1f32.to_bits(),
        _ => {}
    }
    if in_block(blocks, name) {
        return 0;
    }
    let member = name.contains('.');
    let stride = element_dwords(u32::from(*ty));
    let (k, at) = if let Some(k) = names.iter().position(|n| n == name) {
        (k, d - first)
    } else if let Some(k) = names.iter().position(|n| member && *n == format!("{name}[{}]", (d - first) / stride)) {
        (k, (d - first) % stride)
    } else if !member && names.iter().any(|n| n.strip_prefix(name.as_str()).is_some_and(|t| t.starts_with('['))) {
        return 0;
    } else {
        panic!("{name}: the uniform is declared ({names:?})");
    };
    /* gl_ref.py counts a matrix's components packed; the front end strides
     * the columns of a matrix of three rows to 4 dwords */
    let three_rows = matches!(u32::from(*ty), gl::GL_FLOAT_MAT3 | gl::GL_FLOAT_MAT2x3 | gl::GL_FLOAT_MAT4x3);
    let c = if three_rows { at / 4 * 3 + at % 4 } else { at };
    let value = 16 * (k as u32 + 1) + u32::from(c);
    match u32::from(*ty) {
        gl::GL_INT | gl::GL_INT_VEC2 | gl::GL_INT_VEC3 | gl::GL_INT_VEC4 => value,
        gl::GL_UNSIGNED_INT | gl::GL_UNSIGNED_INT_VEC2 | gl::GL_UNSIGNED_INT_VEC3 | gl::GL_UNSIGNED_INT_VEC4 => value,
        gl::GL_BOOL | gl::GL_BOOL_VEC2 | gl::GL_BOOL_VEC3 | gl::GL_BOOL_VEC4 => {
            if c % 2 == 0 {
                u32::MAX
            } else {
                0
            }
        }
        _ => (value as f32).to_bits(),
    }
}

fn fau_values(f: &[FauWord], size: u32, uv: &dyn Fn(u16) -> u32) -> Vec<u32> {
    let mut v: Vec<u32> = f
        .iter()
        .map(|w| match *w {
            FauWord::Sysval(Sysval::ViewportScale | Sysval::ViewportOffset, c) => viewport(size, c).to_bits(),
            FauWord::BlendConstant(_) => 0,
            FauWord::Constant(c) => c,
            FauWord::Uniform { dword } => uv(dword),
            FauWord::UniformHalves { lo, hi } => {
                let h = |d: Option<u16>| d.map_or(0, |d| f32_to_f16(uv(d)) as u32);
                h(Some(lo)) | h(hi) << 16
            }
            /* gl_ref.py draws into a pbuffer and vs_cube_edge_draw.py into a
             * framebuffer object, neither of which Mesa flips */
            FauWord::FbWposYTransform(c) => fb_wpos_y_transform(false, size, usize::from(c)).to_bits(),
        })
        .collect();
    if v.len() % 2 == 1 {
        v.push(0);
    }
    v
}

fn facts(out: &mut Vec<String>, name: &str, r: &Region, wrc: u8, preload: u64, ours: &[u32]) {
    if wrc != r.work_reg_count {
        out.push(format!("{name}: work_reg_count ours {wrc}, reference {}", r.work_reg_count));
    }
    if preload != r.preload {
        out.push(format!("{name}: preload ours {preload:#x}, reference {:#x}", r.preload));
    }
    let same = r.fau.as_ref().is_some_and(|t| {
        /* pan_shc lists the words as they are (an odd count); ours is padded to an even one */
        let pad = ours.len() == t.len() + 1 && t.len() % 2 == 1 && ours[t.len()] == 0;
        (t.len() == ours.len() || pad) && t.iter().zip(ours).all(|(t, o)| t.is_none_or(|t| t == *o))
    });
    if !same {
        /* the reference as before ([w0, w1, ...], `null` for an unspecified word) */
        let theirs = r.fau.as_ref().map(|t| {
            let w: Vec<String> = t.iter().map(|w| w.map_or("null".into(), |w| format!("{w:08x}"))).collect();
            format!("Some([{}])", w.join(", "))
        });
        out.push(format!("{name}: FAU words ours {ours:08x?}, reference {}", theirs.as_deref().unwrap_or("None")));
    }
}

fn padded(words: usize) -> usize {
    (words * 8 + 16).div_ceil(128) * 16
}

/// Every difference of `pair` (built from `r`'s sources) against `r`'s
/// expect.json, one entry each; empty when the words and facts are equal.
pub fn differences(r: &Reference, pair: &Pair) -> Vec<String> {
    differences_members(r, pair, members_drawn(r))
}

/// Whether the draw of `r` set its program's struct members, if it has any
/// ([`DRAWN_WITHOUT_MEMBERS`]).
fn members_drawn(r: &Reference) -> bool {
    !DRAWN_WITHOUT_MEMBERS.contains(&r.name.as_str())
}

/// [`differences`] of a reference whose draw is known by other means than
/// its name ([`DRAWN_WITHOUT_MEMBERS`]): `members_set` says that gl_ref.py
/// set its struct members (a draw with `--uniform-values` since gl_ref.py
/// could, as tools/mali/corpus_diff.py makes every reference).
pub fn differences_members(r: &Reference, pair: &Pair, members_set: bool) -> Vec<String> {
    let mut d = stage_differences(r, pair, members_set);
    if layered_vertex_cube(r) {
        d.retain(|d| stage_of_difference(d) == "fs");
        d.extend(unlayered(&pair.vs.code));
    }
    d
}

/// Whether this build reads a cube of `r`'s vertex shader as six array
/// layers (mod.rs `vertex_cubes_as_layers`: a build that reports ES 2.0,
/// docs/notes/mali-cube-noseam.md). Its vertex stage is that read, which
/// Mesa does not have; its fragment stage is Mesa's. The vertex shader
/// samples a cube when Mesa's vertex words have a cube look-up: a
/// `textureCube` whose result nothing reads is in neither program.
pub fn layered_vertex_cube(r: &Reference) -> bool {
    let samples = |name| region(&r.json, name).is_some_and(|g| g.words.iter().any(|&w| describe(w).contains(".cube")));
    cfg!(feature = "report-es2") && (samples("vs.position") || samples("vs.varying"))
}

/// What a vertex program `code` with a [`layered_vertex_cube`] lacks of the
/// layered read, as a difference: the face and its coordinates computed, the
/// look-up a 2D array's, and no `MUX` (the face is not packed above S).
pub fn unlayered(code: &[u64]) -> Option<String> {
    let text: String = code.iter().map(|&w| describe(w) + "\n").collect();
    let want = ["CUBEFACE1", "CUBEFACE2", "CUBE_SSEL", "CUBE_TSEL", "RSHIFT_OR", "U32_TO_F32", ".2d.array_enable"];
    let mut bad: Vec<String> = want.iter().filter(|op| !text.contains(**op)).map(|op| format!("no {op}")).collect();
    if text.contains("MUX") {
        bad.push("a MUX".into());
    }
    (!bad.is_empty()).then(|| format!("vs: not the layered cube read: {}:\n{text}", bad.join(", ")))
}

/// Every difference of both stages, Mesa's words in both.
fn stage_differences(r: &Reference, pair: &Pair, members_set: bool) -> Vec<String> {
    let mut d = Vec::new();
    let names: Vec<String> = uniform_leaves(&r.vs, &r.fs).into_iter().map(|l| l.0).collect();
    /* a reference with a struct-member uniform row is compared with
     * gl_ref.py's member values when `members_set` ([`differences`]: unless
     * it is in [`DRAWN_WITHOUT_MEMBERS`]), else against every uniform 0; so
     * is one loaded with
     * [`Reference::load_unset`] (`uniform_values` false) */
    let blocks = block_names(&r.vs, &r.fs);
    let size = draw_size(&r.json);
    let member = |r: &(String, u16, u16, u16)| r.0.contains('.') && !r.0.starts_with("gl_") && !in_block(&blocks, &r.0);
    let values =
        r.uniform_values && (members_set || !pair.vs.uniforms.iter().chain(pair.fs.uniforms.iter()).any(member));
    let uv_v = |x: u16| if values { uniform_value(&names, &blocks, &pair.vs.uniforms, x) } else { 0 };
    let uv_f = |x: u16| if values { uniform_value(&names, &blocks, &pair.fs.uniforms, x) } else { 0 };

    /* the vertex stage: position, then varying (empty when none). A
     * shader that writes gl_PointSize has two position programs, with the
     * store and, after it, without (`no_psiz`): gl_ref.py draws triangles,
     * so the reference's `vs.position` is the second (deqp_varylink_draw_*,
     * va_multi3), and its `secondary_offset` counts from that program */
    let end = pair.vs.secondary.map_or(pair.vs.code.len(), |(off, ..)| off as usize / 8);
    let start = pair.vs.no_psiz.map_or(0, |off| off as usize / 8);
    let with_psiz = trim(&pair.vs.code[..if start == 0 { end } else { start }]);
    let pos = trim(&pair.vs.code[start..end]);
    let var = trim(&pair.vs.code[end..]);
    let rp = region(&r.json, "vs.position").expect("the reference has vs.position");
    d.extend(word_diff("vs.position", &pos, &rp.words));
    facts(&mut d, "vs.position", &rp, pair.vs.work_reg_count, pair.vs.preload, &fau_values(&pair.vs.fau, size, &uv_v));
    match region(&r.json, "vs.varying") {
        Some(rv) => {
            d.extend(word_diff("vs.varying", &var, &rv.words));
            match pair.vs.secondary {
                Some((off, preload, wrc)) => {
                    facts(&mut d, "vs.varying", &rv, wrc, preload, &fau_values(&pair.vs.fau, size, &uv_v));
                    let off = off - (8 * start) as u32;
                    if Some(off) != secondary_offset(&r.json) {
                        d.push(format!("secondary_offset ours {off}, reference {:?}", secondary_offset(&r.json)));
                    }
                }
                None => d.push("vs.varying: we have no varying program".into()),
            }
        }
        None => {
            if !var.is_empty() || pair.vs.secondary.is_some() {
                d.push("vs.varying: we have a varying program, the reference has none".into());
            }
            if secondary_offset(&r.json).is_some() {
                d.push("secondary_offset: the reference has one without a vs.varying".into());
            }
        }
    }
    let want = if start == 0 { 0 } else { padded(with_psiz.len()) }
        + padded(pos.len())
        + if var.is_empty() { 0 } else { padded(var.len()) };
    if pair.vs.code.len() != want && rp.words == pos {
        d.push(format!("vs: {} words with padding, expected {want}", pair.vs.code.len()));
    }

    /* the fragment stage */
    let rf = region(&r.json, "fs.fragment").expect("the reference has fs.fragment");
    let fw = trim(&pair.fs.code);
    d.extend(word_diff("fs.fragment", &fw, &rf.words));
    facts(&mut d, "fs.fragment", &rf, pair.fs.work_reg_count, pair.fs.preload, &fau_values(&pair.fs.fau, size, &uv_f));
    if pair.fs.code.len() != padded(rf.words.len()) && rf.words == fw {
        d.push(format!("fs: {} words with padding, expected {}", pair.fs.code.len(), padded(rf.words.len())));
    }
    d
}

/// [`differences`], with the one deliberate deviation taken out: where the
/// product's program differs and the shader NIR path compiled it (feature
/// `mali-shader-nir`), the pair is compiled again without the kept loops'
/// pass counter ([`route_without_loop_cap`]), and when that program has no
/// difference the result is empty: the program is Mesa's but for the
/// counter. Any other program keeps its differences. The counter's own
/// words are pinned where a test lists them (`CapEdit`, for example
/// `tests/mali_fs_lone16_phi.rs`); [`assert_capped`] pins their number.
pub fn differences_but_cap(r: &Reference, pair: &Pair) -> Vec<String> {
    differences_members_but_cap(r, pair, members_drawn(r))
}

/// [`differences_but_cap`] with [`differences_members`]'s `members_set`.
pub fn differences_members_but_cap(r: &Reference, pair: &Pair, members_set: bool) -> Vec<String> {
    let d = differences_members(r, pair, members_set);
    if d.is_empty() {
        return d;
    }
    match route_without_loop_cap(&r.vs, &r.fs).map(|u| u.program) {
        Some(Ok(plain)) if differences_members(r, &plain, members_set).is_empty() => Vec::new(),
        _ => d,
    }
}

/// The reference's pair is Mesa's but for the pass counters of `loops`
/// kept loops, on the shader NIR path: the product's program differs from
/// the reference, the program without the counters does not
/// ([`differences_but_cap`]), and the product's is longer by the counters'
/// words: per loop its start before the loop, its step and its compare
/// with 0, and one more word where the test's compare cannot take the
/// counter's as its third source (a float test, a merged terminator).
pub fn assert_capped(name: &str, loops: usize) {
    let r = Reference::load(name);
    /* the program without the counters; there is none without the shader
     * NIR path, whose switch it is (route_without_loop_cap) */
    let plain = route_without_loop_cap(&r.vs, &r.fs)
        .unwrap_or_else(|| panic!("{name}: the old walks have no switch for the loop cap"))
        .program
        .unwrap_or_else(|e| panic!("{name}: the pair without the loop cap is refused: {e:?}"));
    let pair = compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    assert!(!differences(&r, &pair).is_empty(), "{name}: byte-equal to its reference: no loop cap in it");
    let d = differences_but_cap(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference by more than the loop cap:\n{}", d.join("\n"));
    let more = (pair.vs.code.len() + pair.fs.code.len()) - (plain.vs.code.len() + plain.fs.code.len());
    let words = |p: &Pair| p.vs.code.iter().chain(&p.fs.code).filter(|&&w| w != 0).count();
    let more_words = words(&pair) - words(&plain);
    assert!(
        (3 * loops..=4 * loops).contains(&more_words),
        "{name}: {more_words} words more than without the loop cap ({more} with the padding), {loops} kept loop(s)"
    );
}

/// The reference's pair compiles and is byte-equal to its expect.json in
/// every region, the kept loops' pass counter left out
/// ([`differences_but_cap`]); the panic text lists each difference.
pub fn assert_matches(name: &str) {
    assert_matches_ref(&Reference::load(name));
}

/// [`assert_matches`] of a reference drawn without `--uniform-values`
/// ([`Reference::load_unset`]).
pub fn assert_matches_unset(name: &str) {
    assert_matches_ref(&Reference::load_unset(name));
}

fn assert_matches_ref(r: &Reference) {
    let name = &r.name;
    let pair = compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = differences_but_cap(r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// `vs`+`fs` is refused, and the refusal text contains `text`: a refusal
/// by construction (a table's limit), which no lowering moves. A shape
/// refused only because no lowering takes it yet is
/// [`assert_gap_or_compiles`]'s.
pub fn assert_refused(vs: &str, fs: &str, text: &str) {
    match compile_pair(vs, fs) {
        Ok(_) => panic!("expected a refusal containing {text:?}, but the pair compiles"),
        Err(e) => assert!(e.contains(text), "expected a refusal containing {text:?}, got: {e}"),
    }
}

/// A shape no lowering takes yet, with no reference: `vs`+`fs` is refused
/// as a gap ([`is_gap`]) or compiles, never a back-end defect or a panic.
/// `gap` is the gap that refused it when the test was written (a
/// `MaliError::message` part): a refusal that moved to another gap, or a
/// pair that compiles now, is printed, not a failure; that is the back
/// end's progress, which the change that makes it brings a reference for.
pub fn assert_gap_or_compiles(vs: &str, fs: &str, gap: &str) {
    match compile_pair(vs, fs) {
        Ok(_) => println!("compiles now (was refused: {gap}): {fs}"),
        Err(e) => {
            assert!(is_gap(&e), "refused with no gap's message: {e}");
            if !e.contains(gap) {
                println!("refused at another gap than {gap:?}: {e}");
            }
        }
    }
}

/// [`assert_gap_or_compiles`] of a reference's sources ([`refusal_change`]).
pub fn assert_gap_or_compiles_ref(name: &str, gap: &str) {
    if let Some(m) = refusal_change(name, gap) {
        panic!("{m}");
    }
}

/// What [`assert_gap_or_compiles_ref`] would panic with, or None: a pin
/// table checks every reference and names each one that broke at once. A
/// reference refused as a gap ([`is_gap`]), or with the text it is pinned
/// with (a known defect the pin names with its issue), is None, and so is
/// one that compiles byte-equal (printed: its `#[ignore]` and its pin can
/// go). One that compiles to other words than its reference's is Some, as
/// is any other refusal with no gap's message. A program known to differ is
/// [`differing_refusal_change`]'s.
pub fn refusal_change(name: &str, gap: &str) -> Option<String> {
    reference_change(&Reference::load(name), gap, Product::Equal)
}

/// [`refusal_change`] of a program known to compile to other words than its
/// reference's in this build: those words are printed, not a failure.
/// `cause` says why they differ, or that the difference is unexplained. A
/// program that differs in one build only is marked in that build only.
pub fn differing_refusal_change(name: &str, gap: &str, cause: &str) -> Option<String> {
    println!("{name}: marked as differing: {cause}");
    reference_change(&Reference::load(name), gap, Product::Differs)
}

/// [`refusal_change`] of a reference as the caller holds it, marked with
/// `product`.
pub fn reference_change(r: &Reference, gap: &str, product: Product) -> Option<String> {
    match compile_pair(&r.vs, &r.fs).map(|pair| drawn_differences(r, &pair)) {
        Err(e) if e.contains(gap) => None,
        got => unlowered_change(&r.name, &got, product, gap),
    }
}

/// [`differences_but_cap`] as `r` was drawn. The expect.json does not say
/// whether the draw set the uniforms (gl_ref.py's `--uniform-values`), and
/// a family but `deqp_*` has references drawn either way: one that differs
/// with the values set is Mesa's words when it is them with every uniform
/// word 0 ([`Reference::load_unset`]).
fn drawn_differences(r: &Reference, pair: &Pair) -> Vec<String> {
    let set = differences_but_cap(r, pair);
    if set.is_empty() || r.name.starts_with("deqp_") {
        return set;
    }
    let unset = Reference {
        name: r.name.clone(),
        vs: r.vs.clone(),
        fs: r.fs.clone(),
        json: r.json.clone(),
        uniform_values: false,
    };
    let unset = differences_but_cap(&unset, pair);
    if unset.len() < set.len() {
        unset
    } else {
        set
    }
}

/// What the product gives for a program a test does not list as lowered,
/// as the test marks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    /// Not measured to compile to other words: compiled, its words must be
    /// Mesa's.
    Equal,
    /// Measured to compile to other words than Mesa's when the test was
    /// written: other words are no failure; Mesa's are printed.
    Differs,
}

/// What a program not in a test's LOWERED list gives, as a failure or
/// None. `got` is its [`Outcome`] (the product's or a path's). Compiled
/// byte-equal: printed ("move it to LOWERED"), None. Compiled to other
/// words: a failure, unless `product` is [`Product::Differs`]. Refused: the
/// refusal must be a gap ([`is_gap`]); its text is printed with `was`, what
/// refused it when the test was written, and never compared. So a program
/// not lowered yet never compiles to wrong words, and no test pins which gap
/// refuses it or that it is still refused (issue #33791).
pub fn unlowered_change(name: &str, got: &Outcome, product: Product, was: &str) -> Option<String> {
    match got {
        Ok(d) if d.is_empty() => {
            println!("{name}: compiles now, equal: move it to LOWERED (was: {was})");
            None
        }
        Ok(d) if product == Product::Differs => {
            println!("{name}: compiles, not equal, as marked (was: {was}): {}", d[0]);
            None
        }
        Ok(d) => Some(format!("{name}: compiles to other words than its reference:\n  {}", d.join("\n  "))),
        Err(e) if is_gap(e) => {
            println!("{name}: refused: {e} (was: {was})");
            None
        }
        Err(e) => Some(format!("{name}: refused with no gap's message: {e}")),
    }
}

/// The name of every reference `tools/mali/testdata/<prefix>*.expect.json`,
/// sorted.
pub fn on_disk(prefix: &str) -> Vec<String> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").filter(|n| n.starts_with(prefix)).map(str::to_string))
        .collect();
    names.sort();
    names
}

/// What fails of the references `<prefix>*` that `lowered`, a test's list of
/// the programs that give Mesa's words, does not name (with or without
/// `prefix`): each must be Mesa's words or refused as a gap, both on the
/// `path` and in the `product` ([`unlowered_change`], which prints it). So a
/// test lists only what is taken: a program refused so far needs no entry,
/// and the change that takes it adds its name, which then holds it. The
/// product of one of `differs` was measured to be other words than Mesa's
/// and is not compared.
pub fn unlisted_changes(
    prefix: &str,
    lowered: &[&str],
    differs: &[&str],
    path: impl Fn(&str) -> Outcome,
    product: impl Fn(&str) -> Outcome,
) -> Vec<String> {
    let in_list = |list: &[&str], name: &str| list.iter().any(|n| *n == name || name.strip_prefix(prefix) == Some(*n));
    let mut bad = Vec::new();
    for name in on_disk(prefix) {
        if in_list(lowered, &name) {
            continue;
        }
        let measured = if in_list(differs, &name) { Product::Differs } else { Product::Equal };
        bad.extend(unlowered_change(&name, &path(&name), Product::Equal, "the path, not in LOWERED"));
        bad.extend(unlowered_change(&name, &product(&name), measured, "the product, not in LOWERED"));
    }
    bad
}

/// [`unlowered_change`] as a panic.
pub fn assert_unlowered(name: &str, got: &Outcome, product: Product, was: &str) {
    if let Some(m) = unlowered_change(name, got, product, was) {
        panic!("{m}");
    }
}

/// The shader NIR path's refusal as a gap's text: a pass that declines a
/// shape (`PassError::Refused`, never another result, nir/mod.rs) is a gap,
/// `<pass>: <shape> is not lowered yet`; a core error is its `MaliError`'s
/// text, which [`is_gap`] reads as any other.
#[cfg(mali_snir)]
pub fn path_refusal(e: yakogl::shaderc::online::mali::snir::PassError) -> String {
    use yakogl::shaderc::online::mali::snir::PassError;
    match e {
        PassError::Refused { pass, shape } => format!("{pass}: {shape} {GAP_SUFFIX}"),
        PassError::Mali(e) => format!("{e:?}"),
    }
}

/// What a program the product holds back gives now, as a failure or None:
/// the reference `r`'s pair, measured to differ from Mesa's words, whose
/// refusal keeps those words out of the product. Its `program` (from
/// [`route`]) admitted with other words than the reference's
/// ([`differences_but_cap`]) is Some: wrong words in the product. One
/// admitted byte-equal is an improvement: printed, not a failure (the
/// change that makes it moves the name to its byte-equal list). A refusal
/// as a gap ([`is_gap`]) is None; any other refusal is Some. The caller
/// checks what else its rule names (the step that refuses, the gap's text).
pub fn admission_change(r: &Reference, program: &Result<Pair, Refusal>) -> Option<String> {
    let name = &r.name;
    match program {
        Ok(pair) => match differences_but_cap(r, pair) {
            d if d.is_empty() => {
                println!("{name}: admitted byte-equal now (was held back: measured to differ); list it as byte-equal");
                None
            }
            d => Some(format!("{name}: admitted with other words than its reference: {}", d[0])),
        },
        Err(e) if is_gap(&e.text()) => None,
        Err(e) => Some(format!("{name}: refused with no gap's message ({:?}): {}", e.step, e.text())),
    }
}

/// [`admission_change`] of the reference `name`'s pair as [`route`]
/// builds it. `gap` is the gap that held it back when the test was written
/// (a `MaliError::message` part): a refusal at another gap is printed, as
/// [`refusal_change`] prints one.
pub fn held_change(name: &str, gap: &str) -> Option<String> {
    let r = Reference::load(name);
    let program = route(&r.vs, &r.fs).program;
    let change = admission_change(&r, &program);
    if let (None, Err(e)) = (&change, &program) {
        if !e.text().contains(gap) {
            println!("{name}: refused at another gap than {gap:?}: {}", e.text());
        }
    }
    change
}

/// The reference `name`'s pair, measured to differ from Mesa's words, is
/// held back ([`held_change`]): refused as a gap, or admitted byte-equal
/// (printed). Admitted with other words, or refused with no gap's message,
/// it panics.
pub fn assert_held(name: &str, gap: &str) {
    if let Some(m) = held_change(name, gap) {
        panic!("{m}");
    }
}

/* ---- the contract of a family of references ----------------------------- */

/// The end of every gap's message: `MaliError::GAPS` and the link's
/// refusals (`src/shaderc/online/mali/tests.rs`
/// `every_gap_has_its_own_message_of_the_not_lowered_class`).
pub const GAP_SUFFIX: &str = "is not lowered yet";

/// The message of `MaliError::OutOfScratch`, a capacity gap too.
pub const SCRATCH_MESSAGE: &str = "Valhall: the scratch arena ran out";

/// A refusal is a gap: every line of its log ends with [`GAP_SUFFIX`], a
/// link's line followed by the varying it names (`('v')`). A back-end
/// defect (`Defect(..)`) or any other text is not.
pub fn is_gap(refusal: &str) -> bool {
    refusal.split(" / ").all(|line| {
        let line = line.trim_end();
        // The scratch arena running out is a capacity limit of the back
        // end, as the old walks' node-table gaps are; the shader NIR path
        // reports it with this one message (`MaliError::OutOfScratch`).
        if line == SCRATCH_MESSAGE {
            return true;
        }
        let line = match line.strip_suffix("')").and_then(|l| l.rsplit_once(" ('")) {
            Some((text, _)) => text,
            None => line,
        };
        line.ends_with(GAP_SUFFIX)
    })
}

/// Declarations in `main` of 500 `vec4` locals, `a0` of the expression
/// `first`, each other one a sum and a product of the one before: `a499` is
/// an expression of so many operations that every path of the compiler runs
/// out of a table or of its scratch arena, so a program that stores it is
/// refused as a gap. A test that needs any refusal uses it.
pub fn too_large_expression(first: &str) -> String {
    (0..500)
        .map(|i| match i {
            0 => format!("vec4 a0 = {first} * {first}.x; "),
            _ => format!("vec4 a{i} = (a{0} + a{0}.yzwx) * {first}.x; ", i - 1),
        })
        .collect()
}

/// What a reference's pair gives: Ok with its differences from the
/// reference (empty when byte-equal), or Err with the refusal.
pub type Outcome = Result<Vec<String>, String>;

/// The [`Outcome`] of a reference loaded with [`Reference::load`] and
/// compared by [`differences_but_cap`].
pub fn outcome(name: &str) -> Outcome {
    let r = Reference::load(name);
    compile_pair(&r.vs, &r.fs).map(|pair| differences_but_cap(&r, &pair))
}

/// The contract of every reference `tools/mali/testdata/<prefix>*`, with
/// [`outcome`]. See [`assert_contract_with`].
pub fn assert_contract(prefix: &str, lowered: &[&str], differs: &[&str]) {
    assert_contract_with(prefix, lowered, differs, outcome);
}

/// The contract of every reference `tools/mali/testdata/<prefix>*`:
/// each of `lowered` compiles byte-equal to Mesa's, each of `differs`
/// compiles, and every reference on disk compiles or is refused as a gap
/// ([`is_gap`]): never a back-end defect, never a panic. A name in the
/// lists is with or without `prefix`. `outcome` gets the whole name. A
/// refused reference that compiles is an improvement: printed, not a
/// failure. One of `differs` that is byte-equal fails the contract (move it
/// to `lowered`), except on the shader NIR path, where it is printed.
pub fn assert_contract_with(prefix: &str, lowered: &[&str], differs: &[&str], outcome: impl Fn(&str) -> Outcome) {
    let full = |n: &str| if n.starts_with(prefix) { n.to_string() } else { format!("{prefix}{n}") };
    let lowered: Vec<String> = lowered.iter().map(|n| full(n)).collect();
    let differs: Vec<String> = differs.iter().map(|n| full(n)).collect();
    let mut names: Vec<String> =
        on_disk(prefix).into_iter().chain(lowered.iter().cloned()).chain(differs.iter().cloned()).collect();
    names.sort();
    names.dedup();
    let mut broken = Vec::new();
    for name in &names {
        let got = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| outcome(name))) {
            Ok(got) => got,
            Err(_) => {
                broken.push(format!("{name}: the compile panicked"));
                continue;
            }
        };
        match got {
            Ok(d) if lowered.contains(name) && !d.is_empty() => {
                broken.push(format!("{name}: no longer byte-equal: {}", d[0]));
            }
            // On the shader NIR path an entry may be byte-equal while the
            // default path still differs: it is not stale then.
            Ok(d) if d.is_empty() && differs.contains(name) && cfg!(mali_snir) => {
                println!("{name}: is in DIFFERS and byte-equal on the shader NIR path")
            }
            Ok(d) if d.is_empty() && differs.contains(name) => {
                broken.push(format!("{name}: is in DIFFERS but is now byte-equal to its reference: move it to LOWERED"))
            }
            Ok(d) if d.is_empty() && !lowered.contains(name) => println!("{name}: compiles byte-equal"),
            Ok(_) if !lowered.contains(name) && !differs.contains(name) => println!("{name}: compiles"),
            Ok(_) => {}
            Err(e) if lowered.contains(name) || differs.contains(name) => {
                broken.push(format!("{name}: now refused: {e}"))
            }
            Err(e) if !is_gap(&e) => broken.push(format!("{name}: refused with no gap's message: {e}")),
            Err(_) => {}
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/* ---- the measure: a list of programs, one row each ---------------------- */

/// How a measure reads a reference's uniform words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The draw set the uniforms (`--uniform-values`, as every `deqp_*`
    /// reference is drawn), a struct uniform's members included
    /// ([`differences_members`] with `members_set`).
    Values,
    /// A directory of references of both kinds (tools/mali/testdata): a
    /// stage is equal when it is equal under `--uniform-values` or with
    /// every uniform 0 ([`assert_matches_unset`]). The words, the facts and
    /// the FAU layout are the same under both; only the uniform values
    /// differ.
    Either,
}

impl Rule {
    pub fn parse(s: &str) -> Option<Rule> {
        match s {
            "values" => Some(Rule::Values),
            "either" => Some(Rule::Either),
            _ => None,
        }
    }
}

/// The stage a difference of [`differences`] is in: the vertex program's
/// regions and the secondary offset, or the fragment program.
pub fn stage_of_difference(d: &str) -> &'static str {
    if d.starts_with("fs") {
        "fs"
    } else {
        "vs"
    }
}

/// The first line of a panic's message.
fn panic_line(e: &(dyn std::any::Any + Send)) -> String {
    let m = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
    m.unwrap_or_default().lines().next().unwrap_or("").to_string()
}

/// One stage's verdict in a measure row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StageVerdict {
    /// The program compiled and this stage is the reference's.
    Equal,
    /// The program compiled and this stage is not the reference's: its
    /// first difference.
    Differ(String),
    /// This stage was refused (its own compile, or the link step whose log
    /// names it): the step, the return code and the log.
    Refused(String),
    /// This stage compiled; the program was refused at the other's step.
    Blocked,
    /// The program compiled; there is no reference to compare it with.
    NoRef,
    /// The comparison itself failed (a reference this module cannot read):
    /// the panic's first line.
    Error(String),
}

impl StageVerdict {
    fn fields(&self) -> (&'static str, String) {
        match self {
            StageVerdict::Equal => ("EQUAL", "-".into()),
            StageVerdict::Differ(d) => ("DIFFER", d.clone()),
            StageVerdict::Refused(d) => ("REFUSED", d.clone()),
            StageVerdict::Blocked => ("BLOCKED", "-".into()),
            StageVerdict::NoRef => ("NOREF", "-".into()),
            StageVerdict::Error(d) => ("ERROR", d.clone()),
        }
    }
}

/// The measure of one program: the route's verdict (EQUAL, DIFFER,
/// REFUSED or NOREF, as tools/mali/route.sh prints it), the digest of
/// what it compiled, the route's detail, and each stage's verdict.
pub struct Measure {
    pub verdict: &'static str,
    pub digest: Option<String>,
    pub detail: String,
    pub vs: StageVerdict,
    pub fs: StageVerdict,
}

/// Program `vs`, `fs` on the route ([`route`]) against the reference
/// `json` (None: no reference) under `rule`. A program that is the
/// reference's but for the kept loops' pass counter
/// ([`differences_but_cap`]; the shader NIR path) is EQUAL, its detail
/// `but for the loop cap`.
pub fn measure(vs: &str, fs: &str, json: Option<&str>, rule: Rule) -> Measure {
    let r = route(vs, fs);
    let refused = |step: Step, rc: i32, log: &str| format!("{} ({rc}): {log}", step.name());
    let pair = match r.program {
        Err(e) => {
            let text = refused(e.step, e.rc, &e.log);
            /* a link step's log names the stage the code generator refused */
            let stage = match e.step {
                Step::Vertex => "vs",
                Step::Fragment => "fs",
                _ if e.log.contains("refused this fragment shader") => "fs",
                _ if e.log.contains("refused this vertex shader") => "vs",
                Step::VsLinked => "vs",
                Step::Link => "both",
            };
            let own = |o: &Result<(), (i32, String)>, step: Step, me: &str| match o {
                Err((rc, log)) => StageVerdict::Refused(refused(step, *rc, log)),
                Ok(()) if stage == me || stage == "both" => StageVerdict::Refused(text.clone()),
                Ok(()) => StageVerdict::Blocked,
            };
            let (v, f) = (own(&r.vs, Step::Vertex, "vs"), own(&r.fs, Step::Fragment, "fs"));
            return Measure { verdict: "REFUSED", digest: None, detail: text, vs: v, fs: f };
        }
        Ok(p) => p,
    };
    let digest = Some(pair.digest());
    let Some(json) = json else {
        return Measure {
            verdict: "NOREF",
            digest,
            detail: "-".into(),
            vs: StageVerdict::NoRef,
            fs: StageVerdict::NoRef,
        };
    };
    let reference = |uniform_values| Reference {
        name: String::new(),
        vs: vs.to_string(),
        fs: fs.to_string(),
        json: json.to_string(),
        uniform_values,
    };
    let verdicts = |pair: &Pair| -> (StageVerdict, StageVerdict) {
        let diff = |uniform_values| {
            let r = reference(uniform_values);
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| differences_members(&r, pair, true)))
                .map_err(|e| panic_line(&*e))
        };
        let first = diff(true);
        let second = if rule == Rule::Either { Some(diff(false)) } else { None };
        let stage = |me: &str| -> StageVerdict {
            let of = |d: &Result<Vec<String>, String>| -> Result<Vec<String>, String> {
                d.clone().map(|v| v.into_iter().filter(|x| stage_of_difference(x) == me).collect())
            };
            let a = of(&first);
            if matches!(&a, Ok(v) if v.is_empty()) {
                return StageVerdict::Equal;
            }
            if let Some(b) = second.as_ref().map(of) {
                if matches!(&b, Ok(v) if v.is_empty()) {
                    return StageVerdict::Equal;
                }
            }
            match a {
                Ok(v) => {
                    /* the first word diff of the stage when there is one (a
                     * region's FAU table is the stage's, so a varying
                     * program's other words show as the position region's
                     * FAU first): its count line, and the index of the first
                     * word that differs (`*[ i]`) */
                    let first = v.iter().find(|d| d.lines().next().is_some_and(|l| l.contains(" words ours, ")));
                    let mut lines = first.unwrap_or(&v[0]).lines();
                    let head = lines.next().unwrap_or("").to_string();
                    match lines.find(|l| l.starts_with('*')).and_then(|l| l.split(']').next()) {
                        Some(at) => StageVerdict::Differ(format!("{head}, first at word {}", at[2..].trim())),
                        None => StageVerdict::Differ(head),
                    }
                }
                Err(e) => StageVerdict::Error(e),
            }
        };
        (stage("vs"), stage("fs"))
    };
    let (mut v, mut f) = verdicts(&pair);
    /* the kept loops' pass counter is the one deliberate deviation from
     * Mesa: a program that differs is compared again without it
     * ([`differences_but_cap`]'s rule); the digest stays the product's */
    let mut capped = false;
    if !matches!((&v, &f), (StageVerdict::Equal, StageVerdict::Equal)) {
        if let Some(Ok(plain)) = route_without_loop_cap(vs, fs).map(|u| u.program) {
            if matches!(verdicts(&plain), (StageVerdict::Equal, StageVerdict::Equal)) {
                (v, f, capped) = (StageVerdict::Equal, StageVerdict::Equal, true);
            }
        }
    }
    let (verdict, detail) = match (&v, &f) {
        (StageVerdict::Equal, StageVerdict::Equal) if capped => ("EQUAL", "but for the loop cap".to_string()),
        (StageVerdict::Equal, StageVerdict::Equal) => ("EQUAL", "-".to_string()),
        (StageVerdict::Equal, d) => ("DIFFER", format!("fs: {}", d.fields().1)),
        (d, _) => ("DIFFER", format!("vs: {}", d.fields().1)),
    };
    Measure { verdict, digest, detail, vs: v, fs: f }
}

/// One measure row, tab-separated: the key, the route's verdict, the
/// digest (`-` when refused), the route's detail, then the vertex and the
/// fragment stage's verdict and detail. The first four fields are
/// tools/mali/route.sh's row.
pub fn measure_row(key: &str, m: &Measure) -> String {
    let flat = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let (vv, vd) = m.vs.fields();
    let (fv, fd) = m.fs.fields();
    format!(
        "{key}\t{}\t{}\t{}\t{vv}\t{}\t{fv}\t{}",
        m.verdict,
        m.digest.as_deref().unwrap_or("-"),
        flat(&m.detail),
        flat(&vd),
        flat(&fd)
    )
}

/// The measure of a list file, as tools/mali/route.sh runs it: each line `key<TAB>vs path<TAB>fs
/// path<TAB>expect.json path or -<TAB>values|either`; per line `begin<TAB>key`
/// before the compile (so that a driver can name a program that crashed
/// the process) and `measure<TAB>`[`measure_row`] after it, on stdout.
/// `shard` = (k, n) takes every n-th line from the k-th.
pub fn measure_list(list: &std::path::Path, shard: (usize, usize)) {
    /* a deep shader (dEQP's generated ones) recurses past a test thread's
     * 2 MiB in a debug build: the measure runs on a thread of its own */
    let list = list.to_path_buf();
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || measure_list_on(&list, shard))
        .expect("the measure's thread")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

fn measure_list_on(list: &std::path::Path, shard: (usize, usize)) {
    use std::io::Write as _;
    let text = std::fs::read_to_string(list).unwrap_or_else(|e| panic!("{}: {e}", list.display()));
    let out = std::io::stdout();
    for line in text.lines().filter(|l| !l.is_empty()).skip(shard.0).step_by(shard.1.max(1)) {
        let f: Vec<&str> = line.split('\t').collect();
        assert!(f.len() == 5, "{}: not a measure line: {line}", list.display());
        let rule = Rule::parse(f[4]).unwrap_or_else(|| panic!("{}: not a rule: {}", list.display(), f[4]));
        let read = |p: &str| std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"));
        let (vs, fs) = (read(f[1]), read(f[2]));
        let json = (f[3] != "-").then(|| read(f[3]));
        {
            let mut o = out.lock();
            let _ = writeln!(o, "begin\t{}", f[0]);
            let _ = o.flush();
        }
        let m = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| measure(&vs, &fs, json.as_deref(), rule)))
            .unwrap_or_else(|e| {
                let text = format!("panic: {}", panic_line(&*e));
                Measure {
                    verdict: "REFUSED",
                    digest: None,
                    detail: text.clone(),
                    vs: StageVerdict::Refused(text.clone()),
                    fs: StageVerdict::Refused(text),
                }
            });
        let mut o = out.lock();
        let _ = writeln!(o, "measure\t{}", measure_row(f[0], &m));
        let _ = o.flush();
    }
}
