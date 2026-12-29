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
/// mediump: `exp2` of a highp vec2, which has no reference of the highp
/// island's shape and which nir_fs/mixprec.rs leaves refused as a vector
/// kernel), which the shader NIR path compiles to Mesa's words.
const EXP2: &str = "deqp_highpfs_hp_exp2_vec2";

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
    mali_ref::assert_matches(EXP2);
    let (vs_src, fs_src) = (testdata(&format!("{EXP2}.vert")), testdata(&format!("{EXP2}.frag")));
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
    let sh = compile(SHC_STAGE_FRAGMENT, &testdata(&format!("{EXP2}.frag"))).expect("the compile succeeds");
    let r = MaliShader::of(&sh).expect("a record");
    assert_eq!(r.awaits_program, Some(MaliError::MixedPrecision));
    assert_eq!(sh.usc_dw, 0, "no code");
    assert_eq!(sh.num_varyings, 1, "v_in0, as the reflection lists it");
    release(&sh);
    /* a stage the old path compiles is its record, whatever the path */
    let sh = compile(SHC_STAGE_VERTEX, &testdata(&format!("{EXP2}.vert"))).expect("the vertex shader compiles");
    let r = MaliShader::of(&sh).expect("a record");
    assert_eq!((r.program, r.awaits_program), (0, None));
    assert_ne!(sh.usc_dw, 0, "code");
    release(&sh);
}

/// A program the new path refuses (its vertex shader has an invariant
/// output beside a user-defined function call, out of the class:
/// from_ir/invariant.rs) with the stage that waits: the link fails with
/// the shader NIR path's own refusal, with the old path's text of that stage after it.
#[test]
fn a_waiting_stage_in_a_program_the_new_path_refuses_has_its_old_refusal() {
    const INVARIANT_VS: &str =
        "invariant gl_Position;\nattribute highp vec4 a_position;\nattribute highp vec4 a_in0;\n\
                           varying highp vec4 v_in0;\nhighp vec4 f(highp vec4 x) { return x * 2.0; }\n\
                           void main()\n{\n\tgl_Position = a_position;\n\tv_in0 = f(a_in0);\n}\n";
    let _one = serial();
    let r = mali_ref::route(INVARIANT_VS, &testdata(&format!("{EXP2}.frag")));
    assert_eq!(r.fs, Ok(()), "the fragment shader's compile waits");
    let Err(e) = r.program else { panic!("the program links") };
    assert_eq!(e.step, mali_ref::Step::VsLinked, "{e:?}");
    /* the shader NIR path's own stop first, the old path's text after it */
    let old = format!("; the old path's refusal: {}", MaliError::MixedPrecision.message());
    assert!(e.log.starts_with("online shaderc: the code generator refused this fragment shader: Mali(Valhall: a shape the shader NIR path refuses is not lowered yet ("), "{}", e.log);
    assert!(e.log.ends_with(&format!("{old})")), "{}", e.log);
}

/// The stages of one program pair as they are; a stage of a program with
/// a stage of the old path is refused by name, and the old path does not
/// compile a variant of a program's stage.
#[test]
fn a_program_s_stages_pair_only_with_each_other() {
    let _one = serial();
    let (vs_src, fs_src) = (testdata(&format!("{EXP2}.vert")), testdata(&format!("{EXP2}.frag")));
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

/* ---- the samplers of a program the path takes -------------------------- */

/* The record maps each stage's descriptor index to a sampler binding, in
 * the form the old path publishes (`MaliShader::samplers`, `sampler`,
 * `cube_samplers`), which the draw reads (src/mali/backend.rs
 * `stage_textures`). The front end's reflection numbers every declared
 * sampler in declaration order, an array's element k at its binding + k;
 * Mesa's look-up reads the index `gl_nir_link_uniforms` gave the sampler
 * it reads, in the same order, counting only the samplers the stage reads
 * (product.rs `Samplers`). A sampler declared and never read is where the
 * two numberings differ. */

/// The vertex shader of most cases: a position and one texture coordinate.
const UV_VS: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\n\
                     void main() { gl_Position = a_pos; v_uv = a_uv; }\n";

/// A vertex shader with a direction for a cube map.
const DIR_VS: &str =
    "attribute vec4 a_pos;\nvarying vec3 v_dir;\nvoid main() { gl_Position = a_pos; v_dir = a_pos.xyz; }\n";

/// One stage's published bindings by descriptor index, its `sampler` and
/// its `cube_samplers`.
type Bound = (Vec<u8>, Option<u8>, u64);

const NO_SAMPLER: Bound = (Vec::new(), None, 0);

fn bound(sh: &ShcShader) -> Bound {
    let r = MaliShader::of(sh).expect("a record");
    assert_eq!(r.cube_layers, 0, "no cube read as layers");
    (r.samplers.to_vec(), r.sampler, r.cube_samplers)
}

/// The program through the entry points: whether the new path took it
/// (both records of one program), and each stage's [`Bound`].
fn linked(vs_src: &str, fs_src: &str) -> (bool, Bound, Bound) {
    let vs = compile(SHC_STAGE_VERTEX, vs_src).expect("the vertex shader compiles");
    let fs = compile(SHC_STAGE_FRAGMENT, fs_src).expect("the fragment shader compiles");
    let (v, f) = link(vs_src, vs, fs).expect("the program links");
    let (vr, fr) = (MaliShader::of(&v).expect("a record"), MaliShader::of(&f).expect("a record"));
    assert_eq!(vr.program, fr.program, "both stages of one path");
    let out = (vr.program != 0, bound(&v), bound(&f));
    release(&v);
    release(&f);
    out
}

/// The path's own verdict on the program: `ok` or its refusal.
fn path_verdict(vs: &str, fs: &str) -> String {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(_) => String::from("ok"),
        Err(PassError::Refused { pass, shape }) => format!("{pass}: {shape}"),
        Err(PassError::Mali(e)) => format!("{e:?}"),
    }
}

/// One 2D sampler: index 0 is its binding 0.
#[test]
fn a_2d_sampler_is_index_0() {
    let _one = serial();
    let fs = "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_uv;\n\
              void main() { gl_FragColor = texture2D(u_tex, v_uv); }\n";
    assert_eq!(linked(UV_VS, fs), (true, NO_SAMPLER, (vec![0], Some(0), 0)));
}

/// A cube map: index 0, its cube bit set (the draw binds a cube there).
#[test]
fn a_cube_sampler_sets_its_cube_bit() {
    let _one = serial();
    let fs = "precision mediump float;\nuniform samplerCube u_cube;\nvarying vec3 v_dir;\n\
              void main() { gl_FragColor = textureCube(u_cube, v_dir); }\n";
    assert_eq!(linked(DIR_VS, fs), (true, NO_SAMPLER, (vec![0], Some(0), 1)));
}

/// Two samplers, a cube and a 2D one, after one declared and never read:
/// the reflection's bindings are 0, 1 and 2, Mesa's indices of the two
/// read 0 and 1, so index 0 is binding 1 and index 1 binding 2, and only
/// index 0 is a cube.
#[test]
fn two_samplers_after_an_unread_one_skip_its_binding() {
    let _one = serial();
    let fs = "precision mediump float;\nuniform sampler2D u_unread;\nuniform samplerCube u_cube;\n\
              uniform sampler2D u_tex;\nvarying vec3 v_dir;\n\
              void main() { gl_FragColor = textureCube(u_cube, v_dir) + texture2D(u_tex, v_dir.xy); }\n";
    assert_eq!(linked(DIR_VS, fs), (true, NO_SAMPLER, (vec![1, 2], Some(1), 1)));
}

/// An array of samplers (GLSL ES 1.00 indexes it by a constant): element k
/// is at the array's index plus k in Mesa's numbering and at its binding
/// plus k in the reflection's; after a sampler read first, both start at 1.
#[test]
fn a_sampler_array_takes_one_index_per_element() {
    let _one = serial();
    let fs = "precision mediump float;\nuniform sampler2D u_first;\nuniform sampler2D u_s[2];\n\
              varying vec2 v_uv;\nvoid main() {\n\
              gl_FragColor = texture2D(u_first, v_uv) + texture2D(u_s[0], v_uv) * texture2D(u_s[1], v_uv);\n}\n";
    assert_eq!(linked(UV_VS, fs), (true, NO_SAMPLER, (vec![0, 1, 2], Some(0), 0)));
}

/// Only the second element of an array read: Mesa's index 0, the first
/// element, is read by nothing (st/mesa binds no texture there,
/// st_atom_texture.c:118-120), and the draw binds a texture at every index
/// of the list. The path refuses it by name; the old path takes the
/// program, its one look-up at Mesa's index 1 (binding 1), and index 0
/// names the same binding: a texture the draw samples anyway.
#[test]
fn an_index_no_look_up_reads_leaves_the_program_to_the_old_path() {
    let _one = serial();
    let fs = "precision mediump float;\nuniform sampler2D u_s[2];\nvarying vec2 v_uv;\n\
              void main() { gl_FragColor = texture2D(u_s[1], v_uv); }\n";
    assert_eq!(
        path_verdict(UV_VS, fs),
        "the product's shader NIR program: a descriptor index no look-up reads below one that is read"
    );
    assert_eq!(linked(UV_VS, fs), (false, NO_SAMPLER, (vec![1, 1], Some(1), 0)));
}

/// One sampler uniform declared in both stages and read in both: each
/// stage has its own tables and numbering (the fragment shader's `u_height`
/// is binding 1 there). The path takes the program, the vertex shader's
/// look-up too (its table the vertex record's); read only in the
/// fragment shader, the path takes it and the vertex shader has no sampler.
#[test]
fn a_sampler_declared_in_both_stages_is_each_stage_s_own() {
    let _one = serial();
    let fs = "precision mediump float;\nuniform sampler2D u_colour;\nuniform sampler2D u_height;\n\
              varying vec2 v_uv;\nvoid main() { gl_FragColor = texture2D(u_colour, v_uv) * texture2D(u_height, v_uv); }\n";
    let read = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nuniform sampler2D u_height;\nvarying vec2 v_uv;\n\
                void main() { gl_Position = a_pos + texture2D(u_height, a_uv); v_uv = a_uv; }\n";
    assert_eq!(path_verdict(read, fs), "ok");
    assert_eq!(linked(read, fs), (true, (vec![0], Some(0), 0), (vec![0, 1], Some(0), 0)));
    let unread = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nuniform sampler2D u_height;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_uv; }\n";
    assert_eq!(linked(unread, fs), (true, NO_SAMPLER, (vec![0, 1], Some(0), 0)));
}

/* ---- the path's memory, measured -------------------------------------- */

/// The measuring window of the painted stack (tests/mali_locals.rs's
/// instrument).
const WINDOW: usize = 4 << 20;
const PAINT: u8 = 0xa5;
/// [`PAINT`] in every byte of the word the window is painted and scanned in.
const PAINT_WORD: u64 = u64::from_ne_bytes([PAINT; 8]);

#[inline(never)]
fn paint() -> (usize, usize) {
    let mut buf = [0u64; WINDOW / 8];
    for w in buf.iter_mut() {
        // SAFETY: a word of a live local array.
        unsafe { core::ptr::write_volatile(w, PAINT_WORD) };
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
    // SAFETY: [lo, hi) is this thread's stack, mapped for the thread's life,
    // and `lo` is aligned for a word.
    while p < hi && unsafe { core::ptr::read_volatile(p as *const u64) } == PAINT_WORD {
        p += 8;
    }
    // the first word touched, byte by byte: the depth is to the byte.
    // SAFETY: as above.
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

/// Every name of `names` whose pair in `dir` has the sources of `name`'s,
/// for a failure's text: the surveys compile each distinct pair once.
fn holders(dir: &std::path::Path, names: &[String], name: &str) -> String {
    let pair = |n: &str| ["vert", "frag"].map(|ext| std::fs::read_to_string(dir.join(format!("{n}.{ext}"))).ok());
    let want = pair(name);
    names.iter().filter(|n| pair(n) == want).cloned().collect::<Vec<_>>().join(", ")
}

/// The path's stack and scratch. With `SNIR_PRODUCT_MEASURE=<dir>`: every
/// `<name>.vert` beside a `<name>.frag` of the directory through the path
/// (no attribute map) in a 64 MiB arena, one line each, `snirmem<TAB>
/// <name><TAB><scratch peak bytes><TAB><stack bytes><TAB>ok|<refusal>`.
/// Without it, the committed pairs: the deepest stack of a program the
/// path takes stays under the old path's bound (tests/mali_locals.rs,
/// 240 KiB; the 256 KiB a compiling thread is given, zephyr/Kconfig).
/// Each distinct pair of sources goes through once, and a later name with
/// the same sources has its figures: the two sources are all that differs
/// from one call of [`measured`] to the next (no attribute map, the build's
/// features, no switch).
/// HOST-ONLY: x86_64, the test profile.
#[test]
fn the_path_s_stack_and_scratch() {
    let dir = std::env::var_os("SNIR_PRODUCT_MEASURE").map(std::path::PathBuf::from);
    let committed = dir.is_none();
    let dir = dir.unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata"));
    let _one = serial();
    let of = dir.clone();
    let (names, worst) = std::thread::Builder::new()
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
            let mut seen = std::collections::HashMap::new();
            for n in &names {
                let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{n}.{ext}"))).expect("the pair");
                let (peak, depth, verdict) = seen
                    .entry((read("vert"), read("frag")))
                    .or_insert_with_key(|(vs, fs)| {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| measured(vs, fs, &mut buf)))
                            .unwrap_or((0, 0, String::from("panic")))
                    })
                    .clone();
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
            (names, (stack, scratch))
        })
        .expect("the measure's thread")
        .join()
        .expect("the measure");
    let ((depth, at), (peak, pat)) = worst;
    println!("mali_shader_nir: deepest stack {} KiB ({at}), largest scratch {} KiB ({pat})", depth / 1024, peak / 1024);
    if committed {
        assert!(depth <= 240 << 10, "{} takes {} KiB of stack", holders(&of, &names, &at), depth / 1024);
    }
}
