// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2's aliased attributes: `attribute_location.bind_aliasing.
//! cond_*`. Each program declares `a_0` (the case's type) and a vec4
//! `a_1`, read in two ifs on `u_A` of opposite sense, and dEQP binds both
//! to location 1 (`cond_<type>`) or, for a matrix, `a_1` to the matrix's
//! second column (`cond_mat<n>_offset_1`, the same program;
//! glsAttributeLocationTests.cpp `BindAliasingAttributeTest`).
//!
//! The translation keeps the module at the source's locations and gives
//! each input variable the link's location (from_ir `shader_of_bound`,
//! vars.rs `Tx::attrib_location`): two aliased attributes are two
//! variables at one `VERT_ATTRIB_GENERIC` location, as Mesa keeps them
//! until `nir_lower_io`. Both on the path with dEQP's map and in the
//! product (the GL core's relink with the map, `compile_vs_linked`) every
//! program gives Mesa's words.
//!
//! The other half of the family, `bind_aliasing.max_cond_*` and
//! `max_inactive_*` (14 programs that take more than the 16 generic slots
//! without their bindings), is pinned in tests/mali_snir_vars.rs,
//! tests/mali_snir_snsr.rs and tests/mali_snir_snst.rs.
//!
//! The fixtures are `tests/fixtures/mali_snir_attr_alias/<name>.{vert,frag,
//! bind,expect.json}`: each dEQP pair verbatim from the DEQP_ES2_PROGRAMS
//! harvest (tools/cts/deps.toml; the case and the program are named in its
//! `.license`), the `.bind` file dEQP's glBindAttribLocation calls, and the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
//! --instrument shim --attrib-bindings a_0=1,a_1=<1 + offset>`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_attr_alias
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
mod mali_ref;

use std::path::PathBuf;

/// The bind_aliasing.cond_* cases, each with the bindings of its `.bind`
/// file: Mesa's words on the path and in the product.
const BOUND: &[&str] = &[
    "bind_aliasing_cond_float",
    "bind_aliasing_cond_vec2",
    "bind_aliasing_cond_vec3",
    "bind_aliasing_cond_vec4",
    "bind_aliasing_cond_mat2",
    "bind_aliasing_cond_mat3",
    "bind_aliasing_cond_mat4",
    "bind_aliasing_cond_mat2_offset_1",
    "bind_aliasing_cond_mat3_offset_1",
    "bind_aliasing_cond_mat4_offset_1",
];

/// Fixture `name` of `tests/fixtures/mali_snir_attr_alias/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_attr_alias");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: true,
    }
}

use core::ffi::c_char;
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{
    ShcAttribBinding, ShcAttribMap, ShcShader, SHC_ATTRIB_NO_DECL, SHC_MAX_DECLARED_ATTRIBS, SHC_STAGE_FRAGMENT,
    SHC_STAGE_VERTEX,
};
const LOG: usize = 4096;

/// The `.bind` file of fixture `name`: (attribute, location) per line,
/// `#` lines left out; two names at one location alias.
fn bindings(name: &str) -> Vec<(String, u8)> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/mali_snir_attr_alias/{name}.bind"));
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut w = l.split_whitespace();
            (w.next().unwrap().to_string(), w.next().unwrap().parse().unwrap())
        })
        .collect()
}
/// The map `src/gl/program.rs` (`attrib_layout`) builds for these bindings:
/// every declared attribute bound and read, with the GL type and the columns
/// its declaration in `vs_src` gives (tests/mali_deqp_nir/mali_deqp_misc3.rs `attrib_map`).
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
/// (`src/gl/program.rs`; tests/mali_deqp_nir/mali_deqp_misc3.rs `compile_bound`): both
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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_aliased_program_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for &name in BOUND {
        let r = load(name);
        let b = bindings(name);
        /* the locations each binding takes: a matrix's columns */
        let at = |(n, l): &(String, u8)| u32::from(*l)..u32::from(*l) + u32::from(declared_type(&r.vs, n).1);
        assert!(
            b.iter().any(|x| b.iter().any(|y| x.0 != y.0 && at(x).start < at(y).end && at(y).start < at(x).end)),
            "{name}: its bindings alias no two attributes"
        );
        let map = attrib_map(&r.vs, &b);
        /* the FAU words the product's record fills after the path */
        match program(&r.vs, &r.fs, Some(&map)) {
            Ok(p) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &p).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        match compile_bound(&r.vs, &r.fs, &b) {
            Ok(p) => {
                let d = mali_ref::differences(&r, &p);
                if !d.is_empty() {
                    bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The table names every fixture of the directory once.
#[test]
fn the_table_names_every_fixture_once() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_attr_alias");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = BOUND.iter().map(|n| n.to_string()).collect();
    named.sort();
    assert_eq!(named, on_disk, "the table names each fixture once");
}
