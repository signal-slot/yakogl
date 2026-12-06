// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path in the product (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/product.rs; docs/notes/mali-shader-nir.md
//! section 7.4), through the back end's entry points in the GL core's
//! order: a program the path takes is its own in both stages and Mesa's in
//! words, FAU words and facts; a stage the old path refuses waits for its
//! program; a program the path refuses is the old path's, with the old
//! refusal; the path's stack and scratch.
//!
//! The same measure over every committed pair and the dEQP programs is
//! `tools/mali/route.sh measure` with `YAKOGL_MALI_ROUTE_FEATURES` naming
//! the feature, against a run without it.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_shader_nir
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::mali::{MaliError, MaliShader};
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// A pair the old path refuses (its fragment shader mixes highp and
/// mediump), which the shader NIR path compiles to Mesa's words.
const COS: &str = "deqp_arith_op_angle_cos_fs_highp";

fn testdata(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads): every test takes it, also
/// around `mali_ref`'s route.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// One stage through `SHC_ONLINE.compile`: Ok the record, Err the return
/// code and the log.
fn compile(stage: u32, src: &str) -> Result<ShcShader, (i32, String)> {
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
        Err((rc, text(&log)))
    }
}

/// glLinkProgram's two steps on two compiled stages: the program's vertex
/// and fragment records (the caller releases both), or the log.
fn link(vs_src: &str, vs: ShcShader, fs: ShcShader) -> Result<(ShcShader, ShcShader), String> {
    let z = format!("{vs_src}\0");
    let mut log = [0 as c_char; 1024];
    let mut out = ShcShader::ZERO;
    let relink = SHC_ONLINE.compile_vs_linked.expect("the back end relinks");
    // SAFETY: a NUL-terminated source, no map, a valid fragment shader, a
    // real output and a log of the size announced.
    let rc = unsafe { relink(z.as_ptr().cast(), core::ptr::null(), &fs, &mut out, log.as_mut_ptr(), log.len()) };
    let vs = match rc {
        0 => {
            release(&vs);
            out
        }
        1 => vs,
        _ => {
            release(&vs);
            release(&fs);
            return Err(text(&log));
        }
    };
    let mut fs = fs;
    let l = SHC_ONLINE.link.expect("the back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { l(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        release(&vs);
        release(&fs);
        return Err(text(&log));
    }
    Ok((vs, fs))
}

/// The program the old path refuses is the shader NIR path's: both
/// records carry one program key, and the program is Mesa's in every
/// region (words, work registers, preload, FAU words, the varying
/// program).
#[test]
fn a_program_the_old_path_refuses_is_compiled_by_the_new_path() {
    let _one = serial();
    mali_ref::assert_matches(COS);
    let (vs_src, fs_src) = (testdata(&format!("{COS}.vert")), testdata(&format!("{COS}.frag")));
    let vs = compile(SHC_STAGE_VERTEX, &vs_src).expect("the vertex shader compiles");
    let fs = compile(SHC_STAGE_FRAGMENT, &fs_src).expect("the fragment shader waits for its program");
    let (v, f) = link(&vs_src, vs, fs).expect("the program links");
    let (vr, fr) = (MaliShader::of(&v).expect("a record"), MaliShader::of(&f).expect("a record"));
    assert_ne!(vr.program, 0, "the vertex shader is the new path's");
    assert_eq!(vr.program, fr.program, "one program");
    assert_eq!((vr.awaits_program, fr.awaits_program), (None, None));
    release(&v);
    release(&f);
}

/// The stage the old path refuses alone, in the new path's class: its
/// compile succeeds with a record of no code that keeps the refusal, and
/// the reflection the old path's record would have.
#[test]
fn a_stage_the_old_path_refuses_waits_for_its_program() {
    let _one = serial();
    let sh = compile(SHC_STAGE_FRAGMENT, &testdata(&format!("{COS}.frag"))).expect("the compile succeeds");
    let r = MaliShader::of(&sh).expect("a record");
    assert_eq!(r.awaits_program, Some(MaliError::MixedPrecision));
    assert_eq!(sh.usc_dw, 0, "no code");
    assert_eq!(sh.num_varyings, 1, "v_in0, as the reflection lists it");
    release(&sh);
    /* a stage the old path compiles is its record, whatever the path */
    let sh = compile(SHC_STAGE_VERTEX, &testdata(&format!("{COS}.vert"))).expect("the vertex shader compiles");
    let r = MaliShader::of(&sh).expect("a record");
    assert_eq!((r.program, r.awaits_program), (0, None));
    assert_ne!(sh.usc_dw, 0, "code");
    release(&sh);
}

/// A program the new path refuses (its vertex shader calls a function of
/// its own, out of the class: `scope::owns`) with the stage that waits:
/// the link fails with the old path's refusal of that stage, the text its
/// compile gave before.
#[test]
fn a_waiting_stage_in_a_program_the_new_path_refuses_has_its_old_refusal() {
    const CALL_VS: &str = "attribute highp vec4 a_position;\nattribute highp vec4 a_in0;\nvarying highp vec4 v_in0;\n\
                           highp vec4 moved(highp vec4 p)\n{\n\treturn p + vec4(0.125, 0.0, 0.0, 0.0);\n}\n\
                           void main()\n{\n\tgl_Position = moved(a_position);\n\tv_in0 = a_in0;\n}\n";
    let _one = serial();
    let r = mali_ref::route(CALL_VS, &testdata(&format!("{COS}.frag")));
    assert_eq!(r.fs, Ok(()), "the fragment shader's compile waits");
    let Err(e) = r.program else { panic!("the program links") };
    assert_eq!(e.step, mali_ref::Step::VsLinked, "{e:?}");
    assert_eq!(
        e.log,
        format!(
            "online shaderc: the code generator refused this fragment shader: Mali({})",
            MaliError::MixedPrecision.message()
        )
    );
}

/// The stages of one program pair as they are; a stage of a program with
/// a stage of the old path is refused by name, and the old path does not
/// compile a variant of a program's stage.
#[test]
fn a_program_s_stages_pair_only_with_each_other() {
    let _one = serial();
    let (vs_src, fs_src) = (testdata(&format!("{COS}.vert")), testdata(&format!("{COS}.frag")));
    let vs = compile(SHC_STAGE_VERTEX, &vs_src).expect("the vertex shader compiles");
    let fs = compile(SHC_STAGE_FRAGMENT, &fs_src).expect("the fragment shader waits");
    let (v, f) = link(&vs_src, vs, fs).expect("the program links");
    /* an old-path fragment shader that reads the same varying */
    const OLD_FS: &str = "varying highp vec4 v_in0;\nvoid main() { gl_FragColor = v_in0; }\n";
    let old = compile(SHC_STAGE_FRAGMENT, OLD_FS).expect("the old path compiles it");
    assert_eq!(MaliShader::of(&old).expect("a record").program, 0);
    let mut fs = old;
    let mut log = [0 as c_char; 512];
    // SAFETY: two valid shaders and a log of the size announced.
    let rc = unsafe {
        yakogl::shaderc::online::mali::link::link_shaders_mali(&v, &mut fs, log.as_mut_ptr(), log.len(), "t")
    };
    assert_eq!((rc, text(&log)), (-yakogl::util::ENOTSUP, format!("t: {}", MaliError::ProgramMixed.message())));
    /* a varying-order variant of the program's fragment shader */
    let mut out = ShcShader::ZERO;
    let variant = SHC_ONLINE.blend_variant.expect("variants");
    // SAFETY: a valid shader, a real output and a log of the size announced.
    let rc = unsafe { variant(&f, 0x8000_0001, &mut out, log.as_mut_ptr(), log.len()) };
    assert_ne!(rc, 0);
    assert!(text(&log).contains(MaliError::ProgramVariant.message()), "{}", text(&log));
    for sh in [&v, &f, &old] {
        release(sh);
    }
}

/* ---- the path's memory, measured -------------------------------------- */

/// The measuring window of the painted stack (tests/mali_locals.rs's
/// instrument).
const WINDOW: usize = 4 << 20;
const PAINT: u8 = 0xa5;

#[inline(never)]
fn paint() -> (usize, usize) {
    let mut buf = [0u8; WINDOW];
    for b in buf.iter_mut() {
        // SAFETY: a byte of a live local array.
        unsafe { core::ptr::write_volatile(b, PAINT) };
    }
    let lo = buf.as_ptr() as usize;
    core::hint::black_box(&buf);
    (lo, lo + WINDOW)
}

/// Run `f` and say how many bytes of stack below this frame it touched.
#[inline(never)]
fn depth_of<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let (lo, hi) = paint();
    let r = core::hint::black_box(f());
    let mut p = lo;
    // SAFETY: [lo, hi) is this thread's stack, mapped for the thread's life.
    while p < hi && unsafe { core::ptr::read_volatile(p as *const u8) } == PAINT {
        p += 1;
    }
    (r, hi - p)
}

/// One program through the path in an arena of `buf`: the scratch it held
/// at most, the stack it took, and `ok` or the refusal.
fn measured(vs: &str, fs: &str, buf: &mut [u8]) -> (usize, usize, String) {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let ((peak, verdict), depth) = depth_of(|| {
        let a = yakogl::shaderc::online::arena::Arena::new(buf);
        let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
        match product::compile_program(src, &a) {
            Ok(p) => (p.scratch_peak, String::from("ok")),
            Err(PassError::Refused { pass, shape }) => (a.peak(), format!("{pass}: {shape}")),
            Err(PassError::Mali(e)) => (a.peak(), format!("{e:?}")),
        }
    });
    (peak, depth, verdict)
}

/// The path's stack and scratch. With `SNIR_PRODUCT_MEASURE=<dir>`: every
/// `<name>.vert` beside a `<name>.frag` of the directory through the path
/// (no attribute map) in a 64 MiB arena, one line each, `snirmem<TAB>
/// <name><TAB><scratch peak bytes><TAB><stack bytes><TAB>ok|<refusal>`.
/// Without it, the committed pairs: the deepest stack of a program the
/// path takes stays under the old path's bound (tests/mali_locals.rs,
/// 240 KiB; the 256 KiB a compiling thread is given, zephyr/Kconfig).
/// HOST-ONLY: x86_64, the test profile.
#[test]
fn the_path_s_stack_and_scratch() {
    let dir = std::env::var_os("SNIR_PRODUCT_MEASURE").map(std::path::PathBuf::from);
    let committed = dir.is_none();
    let dir = dir.unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata"));
    let _one = serial();
    let worst = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(move || {
            let mut names: Vec<String> = std::fs::read_dir(&dir)
                .expect("the directory")
                .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".vert").map(String::from))
                .filter(|n| dir.join(format!("{n}.frag")).is_file())
                .collect();
            names.sort();
            let mut buf = vec![0u8; 64 << 20];
            let (mut stack, mut scratch) = ((0, String::new()), (0, String::new()));
            for n in &names {
                let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{n}.{ext}"))).expect("the pair");
                let (vs, fs) = (read("vert"), read("frag"));
                let (peak, depth, verdict) =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| measured(&vs, &fs, &mut buf)))
                        .unwrap_or((0, 0, String::from("panic")));
                if !committed {
                    println!("snirmem\t{n}\t{peak}\t{depth}\t{}", verdict.replace(['\t', '\n'], " "));
                }
                if verdict == "ok" && depth > stack.0 {
                    stack = (depth, n.clone());
                }
                if verdict == "ok" && peak > scratch.0 {
                    scratch = (peak, n.clone());
                }
            }
            (stack, scratch)
        })
        .expect("the measure's thread")
        .join()
        .expect("the measure");
    let ((depth, at), (peak, pat)) = worst;
    println!("mali_shader_nir: deepest stack {} KiB ({at}), largest scratch {} KiB ({pat})", depth / 1024, peak / 1024);
    if committed {
        assert!(depth <= 240 << 10, "{at} takes {} KiB of stack", depth / 1024);
    }
}
