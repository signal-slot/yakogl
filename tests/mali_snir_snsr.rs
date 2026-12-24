// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snsr_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/nir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! They are dEQP's `attribute_location.bind_aliasing.max_cond_{vec2,vec3,
//! mat2,mat3}`: mediump attributes declared in pairs that the program's
//! glBindAttribLocation calls bind to one location each (the `.bind`
//! file), so that more are declared than the 16 generic slots hold.
//! snsite-r measured the path refusing each of them in `glsl_to_nir`: "an
//! attribute past the 16 generic slots (aliased by its binding)" from the
//! sources alone (nir/from_ir/vars.rs, locals.rs), and with the link's
//! map "an attribute aliased with another (bound to one location)",
//! because the module moved to the map's locations reads an attribute by
//! its location and two declarations had one. The translation now keeps
//! the module at the source's locations and gives each variable the
//! link's (`from_ir::shader_of_bound`, snir/product.rs `front`): two
//! aliased attributes are two variables at one location, as Mesa has
//! them until `nir_lower_io`.
//!
//! Each program is compiled the way glBindAttribLocation + glLinkProgram
//! compile it, as tests/mali_deqp_misc3.rs does: the path with the map of
//! the `.bind` file ([`program`]), the product through the back end's
//! relink ([`compile_bound`]).
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product is byte-equal to the reference in every region, the FAU
//!   words included.
//! - [`REFUSED`]: the path refuses the program (the exact text), and the
//!   product gives Mesa's words or refuses it as a gap. None now.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsr
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{
    ShcAttribBinding, ShcAttribMap, ShcShader, SHC_ATTRIB_NO_DECL, SHC_MAX_DECLARED_ATTRIBS, SHC_STAGE_FRAGMENT,
    SHC_STAGE_VERTEX,
};

const LOG: usize = 4096;

/// The refusal of the site these references were made for: the sources
/// alone, which do not say the bindings.
const SITE: &str = "an attribute past the 16 generic slots (aliased by its binding)";

/// The refusal the link's map met before the lowering.
const ALIASED: &str = "an attribute aliased with another (bound to one location)";

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &["deqp_snsr_mat2", "deqp_snsr_mat3", "deqp_snsr_vec2", "deqp_snsr_vec3"];

/// A program the path still refuses: its name and the path's refusal, the
/// exact text.
struct Refused {
    name: &'static str,
    path: &'static str,
}

/// The programs the path still refuses: none now.
const REFUSED: &[Refused] = &[];

/// The `.bind` file of a reference: (name, location) per line, `#` lines
/// left out; two names at one location alias.
fn bindings(name: &str) -> Vec<(String, u8)> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/mali/testdata/{name}.bind"));
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut w = l.split_whitespace();
            let n = w.next().expect("a name").to_string();
            let loc = w.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| panic!("{name}.bind: {l}"));
            (n, loc)
        })
        .collect()
}

/// The map `src/gl/program.rs` (`attrib_layout`) builds for these bindings:
/// every declared attribute bound and read, with the GL type and the columns
/// its declaration in `vs_src` gives (tests/mali_deqp_misc3.rs `attrib_map`).
fn attrib_map(vs_src: &str, binds: &[(String, u8)]) -> ShcAttribMap {
    assert!(binds.len() <= SHC_MAX_DECLARED_ATTRIBS);
    let mut map = ShcAttribMap::ZERO;
    for (d, (n, loc)) in map.b.iter_mut().zip(binds) {
        let mut name = [0 as c_char; 32];
        for (c, b) in name.iter_mut().zip(n.bytes()) {
            *c = b as c_char;
        }
        let (gl_type, columns) = declared_type(vs_src, n);
        *d = ShcAttribBinding { name, location: *loc, columns, gl_type, active: 1, decl: SHC_ATTRIB_NO_DECL };
    }
    map.count = binds.len() as u8;
    map
}

/// (GL type, columns) of the attribute `name` as `vs_src` declares it.
fn declared_type(vs_src: &str, name: &str) -> (u16, u8) {
    let ty = vs_src
        .lines()
        .find_map(|l| {
            let w: Vec<&str> = l.trim().trim_end_matches(';').split_whitespace().collect();
            (w.len() == 4 && w[0] == "attribute" && w[3] == name).then(|| w[2].to_string())
        })
        .unwrap_or_else(|| panic!("no `attribute` declaration of {name}"));
    match ty.as_str() {
        "float" => (0x1406, 1),
        "vec2" => (0x8B50, 1),
        "vec3" => (0x8B51, 1),
        "vec4" => (0x8B52, 1),
        "mat2" => (0x8B5A, 2),
        "mat3" => (0x8B5B, 3),
        "mat4" => (0x8B5C, 4),
        _ => panic!("{name}: type {ty}"),
    }
}

/// The path's program of `vs` and `fs` at the attribute locations of
/// `map` (None: the sources alone), or its refusal's text.
fn program(vs: &str, fs: &str, map: Option<&ShcAttribMap>) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

/// The path's differences from the reference with the `.bind` file's
/// map: every one but the FAU words, which the product's record fills
/// after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let map = attrib_map(&r.vs, &bindings(name));
    let pair = program(&r.vs, &r.fs, Some(&map))?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

fn log_text(log: &[c_char]) -> String {
    let s: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    s.trim().replace('\n', " / ")
}

fn compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; LOG];
    let z = format!("{src}\0");
    let f = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, z.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Ok(out)
    } else {
        Err(log_text(&log))
    }
}

fn stage_of(sh: &ShcShader) -> mali_ref::Stage {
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
    mali_ref::Stage {
        code,
        work_reg_count: m.work_reg_count,
        preload: m.preload,
        secondary: m.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: m.no_psiz_offset,
        fau: m.fau.to_vec(),
        uniforms,
    }
}

/// The product's pair as the GL core builds it with aliasing bindings
/// (`src/gl/program.rs`; tests/mali_deqp_misc3.rs `compile_bound`): both
/// shaders compile, the vertex shader is compiled again with the
/// program's attribute map and the fragment shader, then the link. Err is
/// the first failure's log.
fn compile_bound(vs_src: &str, fs_src: &str, binds: &[(String, u8)]) -> Result<mali_ref::Pair, String> {
    yakogl::shaderc::online::backend::forget_compiled();
    compile(SHC_STAGE_VERTEX, vs_src)?;
    let mut fs = compile(SHC_STAGE_FRAGMENT, fs_src)?;
    let map = attrib_map(vs_src, binds);
    let relink = SHC_ONLINE.compile_vs_linked.expect("the online back end relinks");
    let vs_z = format!("{vs_src}\0");
    let mut vs = ShcShader::ZERO;
    let mut log = [0 as c_char; LOG];
    // SAFETY: a NUL-terminated source, a map and a fragment shader that live
    // across the call, a real output and a log of the size announced.
    let rc = unsafe { relink(vs_z.as_ptr() as *const c_char, &map, &fs, &mut vs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err(log_text(&log));
    }
    let link = SHC_ONLINE.link.expect("the online back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { link(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err(log_text(&log));
    }
    Ok(mali_ref::Pair { vs: stage_of(&vs), fs: stage_of(&fs) })
}

/// The product's differences from the reference, or its refusal.
fn product_outcome(name: &str) -> mali_ref::Outcome {
    let r = mali_ref::Reference::load(name);
    compile_bound(&r.vs, &r.fs, &bindings(name)).map(|pair| mali_ref::differences(&r, &pair))
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

/// Every reference of the file, the lowered and the refused.
fn every_name() -> impl Iterator<Item = &'static str> {
    LOWERED.iter().copied().chain(REFUSED.iter().map(|r| r.name))
}

#[test]
fn each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for &name in LOWERED {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        match product_outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_refused_pair_is_refused_with_its_text() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for r in REFUSED {
        let name = r.name;
        match product_outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) if mali_ref::is_gap(&e) => println!("{name}: the product refuses: {e}"),
            Err(e) => bad.push(format!("{name}: the product refuses with no gap's message: {e}")),
        }
        match path_differences(name) {
            Err(e) if e.ends_with(r.path) => println!("{name}: the path refuses: {e}"),
            Err(e) => bad.push(format!("{name}: the path refuses with another text than {:?}: {e}", r.path)),
            Ok(d) if d.is_empty() => bad.push(format!("{name}: the path gives Mesa's words now; move it to LOWERED")),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The site stays lowered: with the link's map no reference is refused
/// for its aliased attributes.
#[test]
fn no_reference_is_refused_for_its_aliased_attributes() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for name in every_name() {
        if let Err(e) = path_differences(name) {
            if e.contains(SITE) || e.contains(ALIASED) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused for aliased attributes:\n{}", bad.join("\n"));
}

/// The sources alone do not say the bindings: without the map each
/// program declares more attributes than the generic slots hold, which
/// the path refuses and never compiles at the source's locations.
#[test]
fn the_sources_alone_stay_refused_past_the_generic_slots() {
    let _one = one_at_a_time();
    for name in every_name() {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs, None) {
            Err(e) => assert!(e.ends_with(SITE), "{name}: refused with another text: {e}"),
            Ok(_) => panic!("{name}: compiled without its bindings"),
        }
    }
}

/// The tables name every `deqp_snsr_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snsr_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = every_name().map(str::to_string).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED and REFUSED name each deqp_snsr_* reference once");
}
