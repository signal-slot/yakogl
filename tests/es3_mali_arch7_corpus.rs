// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! How much of GLSL ES 3.00 the arch-7 Mali compile takes (the Mali-G31,
//! issue #34284), over dEQP's `data/gles3/shaders/*.test` corpus: what
//! tests/es3_shaderc_corpus.rs measures for the other GPUs, with the
//! refusal of each program. `tools/mali/arch7_es3_coverage.py` runs it and
//! ranks what it writes.
//!
//! A program is one dEQP case: the corpus's two stages, or for a `both`
//! case the stage under test with the stage dEQP generates beside it
//! (deqp_shader_library). Each is taken as glCompileShader and glLinkProgram
//! take it with the arch-7 GPU set: the front end's record of each stage,
//! the vertex record at the program's attribute locations (the lowest free
//! ones in declaration order, as gl/program.rs `attrib_layout` places
//! attributes without a binding; a `layout(location)` is not read here), then
//! the link, which compiles both stages through the IR-to-NIR translation, the
//! arch-7 passes and the Bifrost compile (snir/product_bifrost.rs). The
//! link's log has the refusal's text alone, so a refused program is compiled
//! once more by `compile_pair` itself, whose error names the pass too.
//!
//! * `inline_programs` always runs: an ES 1.00-shaped 3.00 pair, which
//!   is built, and a stage the front end refuses;
//!   `a_colour_output_is_frag_data_0` what a named fragment output is.
//! * `corpus` runs with `DEQP_GLES3_TEST_DIR` (a VK-GL-CTS checkout's
//!   `data/gles3/shaders`), else says that it skipped. It asserts no count.
//!   `MALI_ARCH7_REPORT=<file>` gets one line per program, tab separated:
//!   the dEQP case, the expectation (`Pass`, `CompileFail`, ...), the step
//!   (`built`, `front`, `compile`, `link`), the pass and the refusal.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table --test es3_mali_arch7_corpus
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::c_char;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

#[path = "deqp_shader_library/mod.rs"]
mod deqp_shader_library;
use deqp_shader_library::{parse_file, programs, Expect};
use yakogl::shaderc::online::backend::{forget_compiled, release};
use yakogl::shaderc::online::mali::snir::{product::Sources, product_bifrost::compile_pair, PassError};
use yakogl::shaderc::online::mali_codegen::set_arch7_gpu;
use yakogl::shaderc::online::{store, SHC_ONLINE};
use yakogl::shaderc::{
    declared, ShcAttribBinding, ShcAttribMap, ShcShader, SHC_ATTRIB_NO_LOCATION, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX,
};

/// The Mali-G31's GPU_ID.
const G31: u32 = 0x7093_0000;

/// The arch-7 GPU is process-wide, and so is the compiler's arena.
struct Arch7(#[allow(dead_code)] MutexGuard<'static, ()>);

fn arch7() -> Arch7 {
    static COMPILING: Mutex<()> = Mutex::new(());
    let g = COMPILING.lock().unwrap_or_else(|p| p.into_inner());
    set_arch7_gpu(G31);
    Arch7(g)
}

impl Drop for Arch7 {
    fn drop(&mut self) {
        set_arch7_gpu(0);
    }
}

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

fn compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let z = format!("{src}\0");
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let f = SHC_ONLINE.compile.expect("the back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of the size
    // announced.
    let rc = unsafe { f(stage, z.as_ptr().cast(), &mut sh, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Ok(sh)
    } else {
        Err(text(&log))
    }
}

/// Where a program stopped.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// Compiled and linked.
    Built,
    /// glCompileShader refused a stage: its log.
    Front(String),
    /// The arch-7 compile refused the program at the link: the pass and
    /// the refusal's text (for a refusal without a pass, `MaliError` and
    /// its variant).
    Compile(String, String),
    /// The link refused it, or the two compiles disagree.
    Link(String),
}

impl Step {
    fn fields(&self) -> [&str; 3] {
        match self {
            Step::Built => ["built", "", ""],
            Step::Front(m) => ["front", "", m],
            Step::Compile(p, m) => ["compile", p, m],
            Step::Link(m) => ["link", "", m],
        }
    }
}

/// The Bifrost compile's own verdict on the pair.
fn pair(vs: &str, fs: &str, map: &ShcAttribMap) -> Result<(), (String, String)> {
    let src = Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: Some(map) };
    store::with_scratch(|scratch| match compile_pair(src, G31, scratch) {
        Ok(_) => Ok(()),
        Err(PassError::Refused { pass, shape }) => Err((pass.to_string(), shape.to_string())),
        Err(PassError::Mali(e)) => Err(("MaliError".to_string(), format!("{e:?}"))),
    })
    .expect("no compile holds the scratch")
}

/// The program's attribute locations: each active attribute at the lowest
/// free ones, in declaration order.
fn layout(vs: &ShcShader) -> ShcAttribMap {
    let mut map = ShcAttribMap::ZERO;
    let mut next = 0;
    for (d, s) in map.b.iter_mut().zip(declared(vs)) {
        *d = ShcAttribBinding { location: SHC_ATTRIB_NO_LOCATION, ..*s };
        if d.active != 0 {
            d.location = next;
            next += d.columns.max(1);
        }
        map.count += 1;
    }
    map
}

fn build(vs: &str, fs: &str) -> Step {
    forget_compiled();
    let v = match compile(SHC_STAGE_VERTEX, vs) {
        Ok(s) => s,
        Err(m) => return Step::Front(format!("vertex: {m}")),
    };
    let mut f = match compile(SHC_STAGE_FRAGMENT, fs) {
        Ok(s) => s,
        Err(m) => {
            release(&v);
            return Step::Front(format!("fragment: {m}"));
        }
    };
    let mut log = [0 as c_char; 1024];
    let map = layout(&v);
    let z = format!("{vs}\0");
    let mut placed = ShcShader::ZERO;
    let relink = SHC_ONLINE.compile_vs_linked.expect("the back end relinks");
    // SAFETY: a NUL-terminated source, a map, a valid fragment shader, a real
    // output and a log of the size announced.
    let rc = unsafe { relink(z.as_ptr().cast(), &map, &f, &mut placed, log.as_mut_ptr(), log.len()) };
    release(&v);
    if rc != 0 {
        release(&f);
        return Step::Link(format!("the vertex record at the program's locations ({rc}): {}", text(&log)));
    }
    let v = placed;
    let link = SHC_ONLINE.link.expect("the back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { link(&v, &mut f, log.as_mut_ptr(), log.len()) };
    release(&v);
    release(&f);
    if rc == 0 {
        return Step::Built;
    }
    match pair(vs, fs, &map) {
        Err((pass, shape)) => Step::Compile(pass, shape),
        Ok(()) => Step::Link(text(&log)),
    }
}

/// [`build`], a panic of the compiler as a step of its own.
fn build_caught(vs: &str, fs: &str) -> Step {
    match std::panic::catch_unwind(|| build(vs, fs)) {
        Ok(s) => s,
        Err(p) => {
            let why = p.downcast_ref::<String>().cloned();
            let why = why.or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            Step::Compile("PANIC".to_string(), why)
        }
    }
}

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nin mediump vec4 a_color;\nout mediump vec4 v_color;\n\
                  void main() { gl_Position = a_position; v_color = a_color; }\n";
const FS: &str = "#version 300 es\nprecision mediump float;\nin mediump vec4 v_color;\n\
                  layout(location = 0) out mediump vec4 o_color;\nvoid main() { o_color = v_color; }\n";
/// A fragment shader that reads a name nothing declares: the front end refuses it.
const FS_BAD: &str = "#version 300 es\nout mediump vec4 o_color;\nvoid main() { o_color = nowhere; }\n";

#[test]
fn inline_programs() {
    let _g = arch7();
    let step = build(VS, FS);
    assert_eq!(step, Step::Built);
    assert!(matches!(build(VS, FS_BAD), Step::Front(m) if m.starts_with("fragment: ")));
}

/// An ES 3.00 `out vec4` at location 0 is `gl_FragData[0]` (Mesa's
/// `FRAG_RESULT_DATA0` for both): the same program in the two versions
/// compiles to the same code. A narrower output builds too (its words are
/// product_bifrost_tests.rs `es3_fragment_outputs_are_mesa_s`'); one at
/// another location is refused by name.
#[test]
fn a_colour_output_is_frag_data_0() {
    let _g = arch7();
    let es1 = |s: &str| {
        s.replace("#version 300 es\n", "")
            .replace("layout(location = 0) out mediump vec4 o_color;\n", "")
            .replace("o_color", "gl_FragData[0]")
    };
    let vs1 = es1(VS).replace("in ", "attribute ").replace("out ", "varying ");
    let fs1 = es1(FS).replace("in ", "varying ");
    let code = |vs: &str, fs: &str| {
        let src = Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
        store::with_scratch(|a| {
            compile_pair(src, G31, a).map(|p| (p.vs.stage.code, p.fs.stage.code, p.fs.outputs_written))
        })
        .expect("no compile holds the scratch")
        .unwrap_or_else(|e| panic!("{e:?}\n{vs}{fs}"))
    };
    let es3 = code(VS, FS);
    assert!(!es3.1.is_empty());
    assert_eq!(es3, code(&vs1, &fs1), "{vs1}{fs1}");
    let refused = |fs: &str| match build(VS, fs) {
        Step::Compile(_, why) => why,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        refused(&FS.replace("location = 0", "location = 1")),
        "a fragment output at a location above 0 (ES 3.00)"
    );
    let narrow = FS.replace("mediump vec4 o_color", "mediump vec2 o_color").replace("= v_color", "= v_color.xy");
    assert_eq!(build(VS, &narrow), Step::Built);
}

/// One line of a text: no tab, no newline.
fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn corpus() {
    let Some(dir) = std::env::var_os("DEQP_GLES3_TEST_DIR") else {
        println!("es3_mali_arch7_corpus: DEQP_GLES3_TEST_DIR is not set; the dEQP corpus part is skipped");
        return;
    };
    let _g = arch7();
    let mut files: Vec<_> = std::fs::read_dir(Path::new(&dir))
        .unwrap_or_else(|e| panic!("DEQP_GLES3_TEST_DIR {}: {e}", Path::new(&dir).display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("test"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "DEQP_GLES3_TEST_DIR {} has no .test files", Path::new(&dir).display());

    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut report = String::new();
    let mut steps: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut total = 0;
    for p in &files {
        let file = p.file_stem().expect("a .test file has a stem").to_string_lossy().into_owned();
        let src = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        for case in parse_file(&src) {
            for (suffix, srcs) in programs(&case) {
                total += 1;
                let step = match &srcs {
                    Ok((vs, fs)) => build_caught(vs, fs),
                    Err(why) => Step::Front(format!("harness: {why}")),
                };
                let [name, pass, why] = step.fields();
                let _ = writeln!(
                    report,
                    "dEQP-GLES3.functional.shaders.{file}.{}{suffix}\t{:?}\t{name}\t{}\t{}",
                    case.name,
                    case.expect,
                    flat(pass),
                    flat(why)
                );
                if case.expect == Expect::Pass {
                    let key = match step {
                        Step::Built => "built",
                        Step::Front(_) => "refused by the front end",
                        Step::Compile(..) => "refused by the arch-7 compile",
                        Step::Link(_) => "refused by the link",
                    };
                    *steps.entry(key).or_default() += 1;
                }
            }
        }
    }
    std::panic::set_hook(hook);
    println!("{total} programs; of those that must build:");
    for (k, n) in &steps {
        println!("{n:>6}  {k}");
    }
    if let Some(path) = std::env::var_os("MALI_ARCH7_REPORT") {
        std::fs::write(path, &report).expect("the report file is writable");
    }
    assert!(total > 1000, "only {total} programs came out of {} files", files.len());
}
