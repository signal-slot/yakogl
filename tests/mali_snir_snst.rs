// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snst_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/nir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! snsite-t measured the path refusing each of them in glsl_to_nir with "a
//! 32-bit operand of a 16-bit operation (not a shape lower_precision
//! makes)" (nir/from_ir/precision.rs `widen_src`): dEQP-GLES2's
//! `attribute_location` vertex programs, a mediump `color += vec4(a_N)`
//! chain of mediump attributes written to `v_color` and `gl_Position`. A
//! `vec4(a_N)` of a vec4 is a constructor of the attribute's own type: the
//! front end's precision table has the read at 32 bits, read whole by the
//! 16-bit add, where Mesa's constructor assigns `ir_swizzle(a_N)` to its
//! temporary (ast_function.cpp:1621-1626), a lowered tree: `f2fmp` right
//! after the `load_deref` (lower_precision.cpp:723-735). `widen_src` makes that
//! conversion now: [`no_reference_is_refused_at_the_site`] holds every
//! reference past the site.
//!
//! Mesa drew each reference with the `.bind` file's bindings (`gl_ref.py
//! --attrib-bindings`). Each is compiled here the way glBindAttribLocation
//! and glLinkProgram compile it ([`link_map`], src/gl/program.rs
//! `attrib_layout` and `link_attrib_layout`): with the program's attribute
//! map when the link compiles the vertex shader again (its compile left
//! the layout to the link, or two active attributes share a location),
//! with none when it keeps the compile's own.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link) is byte-equal to the
//!   reference in every region, the FAU words included.
//! - [`REFUSED`]: the path refuses the program at a later site of its own
//!   (the reason), or, when it compiles the program, gives Mesa's words;
//!   the product compiles it on the old path, to other words than Mesa's
//!   (the mediump vertex arithmetic is fp32 there, #4536, as
//!   tests/mali_deqp_misc3.rs has its `bind_cond_*` references).
//! - [`UNBOUND_ORDER`]: the path gives Mesa's words when it is handed the
//!   program's whole attribute map, but glLinkProgram hands it none (no
//!   two attributes share a location and the compile placed them), so the
//!   path and the product number the attributes in the compile's order
//!   where Mesa numbers them by location: the `LD_ATTR_IMM` indices are
//!   exchanged, nothing else differs.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snst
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
    ShcAttribBinding, ShcAttribMap, ShcShader, SHC_ATTRIB_NO_LOCATION, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX,
};

/// The refusal of the site these references were made for.
const SITE: &str = "a 32-bit operand of a 16-bit operation";

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_snst_hole_float",
    "deqp_snst_hole_mat2",
    "deqp_snst_hole_mat3",
    "deqp_snst_hole_mat4",
    "deqp_snst_hole_vec2",
    "deqp_snst_hole_vec3",
    "deqp_snst_hole_vec4",
];

/// A program the path still refuses past this site: its name and the
/// path's refusal when the test was written (a site of its own).
struct Refused {
    name: &'static str,
    path: &'static str,
}

/// The programs the path still refuses, each at a later site of its own.
/// `max_cond_vec4` binds its 32 active attributes two to a location;
/// `max_inactive_vec4` declares 32 and reads 16, so the link compiles it
/// with no map and the path counts the declared ones.
const REFUSED: &[Refused] = &[
    Refused {
        name: "deqp_snst_maxcond_vec4",
        path: "glsl_to_nir: an attribute aliased with another (bound to one location)",
    },
    Refused {
        name: "deqp_snst_maxinact_vec4",
        path: "glsl_to_nir: an attribute past the 16 generic slots (aliased by its binding)",
    },
];

/// The programs whose attributes the link leaves in the compile's order:
/// `bind_time.relink` binds `a_0` at 6 and leaves `a_1` to the link (at
/// 0), so Mesa's first attribute is `a_1`.
const UNBOUND_ORDER: &[&str] = &["deqp_snst_relink"];

const LOG: usize = 4096;
/// GL_MAX_VERTEX_ATTRIBS (src/gl/context.rs).
const LOCS: usize = 16;

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

fn log_text(log: &[c_char]) -> String {
    let s: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    s.trim().replace('\n', " / ")
}

/// glCompileShader of `src`.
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

/// The attribute map glLinkProgram compiles the vertex shader `vs_src`
/// again with, for the bindings `binds`; None when it keeps the compile's
/// own shader. As src/gl/program.rs ([`whole_map`]): `attrib_layout` (the declared
/// attributes of a compile that left the layout to the link, else the
/// compile's rows; a bound active attribute at its binding, an unbound
/// one at the lowest free run, in declaration order) and
/// `link_attrib_layout` (compiled again when the layout was left to the
/// link or two attributes share a location).
fn link_map(vs_src: &str, binds: &[(String, u8)]) -> Result<Option<ShcAttribMap>, String> {
    whole_map(vs_src, binds).map(|(map, relinks)| relinks.then_some(map))
}

/// [`link_map`]'s map of every attribute, and whether the link compiles
/// the vertex shader again with it.
fn whole_map(vs_src: &str, binds: &[(String, u8)]) -> Result<(ShcAttribMap, bool), String> {
    yakogl::shaderc::online::backend::forget_compiled();
    let vs = compile(SHC_STAGE_VERTEX, vs_src)?;
    let deferred = vs.layout_at_link != 0;
    let mut map = ShcAttribMap::ZERO;
    let mut names: Vec<Vec<u8>> = Vec::new();
    if deferred && !vs.declared.is_null() {
        for (i, (d, s)) in map.b.iter_mut().zip(yakogl::shaderc::declared(&vs)).enumerate() {
            *d = ShcAttribBinding { location: SHC_ATTRIB_NO_LOCATION, ..*s };
            names.push(yakogl::shaderc::declared_name(&vs, i).to_vec());
        }
    } else {
        let rows = (vs.num_attribs as usize).min(vs.attribs.len());
        for i in 0..rows {
            let name = yakogl::shaderc::attrib_name(&vs, i).to_vec();
            if names.contains(&name) {
                continue;
            }
            let a = &vs.attribs[i];
            let rows_of = (0..rows).filter(|&o| yakogl::shaderc::attrib_name(&vs, o) == &name[..]).count();
            let columns = match a.gl_type {
                0x8B5A => 2,
                0x8B5B => 3,
                0x8B5C => 4,
                _ => 1,
            };
            map.b[names.len()] = ShcAttribBinding {
                name: a.name,
                location: SHC_ATTRIB_NO_LOCATION,
                columns: rows_of.max(columns) as u8,
                gl_type: a.gl_type,
                active: 1,
                decl: yakogl::shaderc::attrib_decl(&vs, i),
            };
            names.push(name);
        }
    }
    let n = names.len();
    map.count = n as u8;
    let active = |d: &ShcAttribBinding| d.gl_type == 0 || d.active != 0;
    let mut taken = [false; LOCS];
    let mut aliases = false;
    for (d, name) in map.b[..n].iter_mut().zip(&names).filter(|(d, _)| active(d)) {
        if let Some((_, at)) = binds.iter().find(|b| b.0.as_bytes() == &name[..]) {
            d.location = *at;
            let end = (usize::from(*at) + usize::from(d.columns.max(1))).min(LOCS);
            for t in taken.iter_mut().take(end).skip(usize::from(*at)) {
                aliases |= *t;
                *t = true;
            }
        }
    }
    for d in map.b[..n].iter_mut().filter(|d| d.location == SHC_ATTRIB_NO_LOCATION && active(d)) {
        let cols = usize::from(d.columns.max(1));
        let l = (0..=LOCS - cols)
            .find(|&l| taken[l..l + cols].iter().all(|t| !t))
            .ok_or_else(|| format!("no {cols} free location(s) left"))?;
        d.location = l as u8;
        taken[l..l + cols].iter_mut().for_each(|t| *t = true);
    }
    Ok((map, deferred || aliases))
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

/// The product's pair as the GL core builds it with the map `map`
/// (src/gl/program.rs): both shaders compile, the vertex shader is
/// compiled again with the map and the fragment shader
/// (`compile_vs_linked`), then the link. Err is the first failure's log.
fn compile_bound(vs_src: &str, fs_src: &str, map: &ShcAttribMap) -> Result<mali_ref::Pair, String> {
    yakogl::shaderc::online::backend::forget_compiled();
    compile(SHC_STAGE_VERTEX, vs_src)?;
    let mut fs = compile(SHC_STAGE_FRAGMENT, fs_src)?;
    let relink = SHC_ONLINE.compile_vs_linked.expect("the online back end relinks");
    let vs_z = format!("{vs_src}\0");
    let mut vs = ShcShader::ZERO;
    let mut log = [0 as c_char; LOG];
    // SAFETY: a NUL-terminated source, a map and a fragment shader that live
    // across the call, a real output and a log of the size announced.
    let rc = unsafe { relink(vs_z.as_ptr() as *const c_char, map, &fs, &mut vs, log.as_mut_ptr(), log.len()) };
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

/// The product's [`mali_ref::Outcome`] of the reference `name`, linked
/// with its bindings ([`link_map`]).
fn product_outcome(name: &str) -> mali_ref::Outcome {
    let r = mali_ref::Reference::load(name);
    match link_map(&r.vs, &bindings(name))? {
        Some(map) => compile_bound(&r.vs, &r.fs, &map).map(|pair| mali_ref::differences_but_cap(&r, &pair)),
        None => mali_ref::outcome(name),
    }
}

/// The path's program of `vs` and `fs` with the link's map, or its
/// refusal's text.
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

/// The path's pair of the reference `r`, linked with its bindings.
fn path_program(r: &mali_ref::Reference) -> Result<mali_ref::Pair, String> {
    let map = link_map(&r.vs, &bindings(&r.name))?;
    program(&r.vs, &r.fs, map.as_ref())
}

/// The path's differences from the reference: every one but the FAU
/// words, which the product's record fills after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = path_program(&r)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// Every reference of the file.
fn every_name() -> impl Iterator<Item = &'static str> {
    LOWERED.iter().copied().chain(REFUSED.iter().map(|r| r.name)).chain(UNBOUND_ORDER.iter().copied())
}

/// The differences `d` are the attribute numbering alone: the vertex
/// code's words, as many as the reference's, and nothing else.
fn only_vertex_words(d: &[String]) -> bool {
    d.iter().all(|x| {
        let head = x.lines().next().unwrap_or("");
        let n: Vec<&str> = head.split(|c: char| !c.is_ascii_digit()).filter(|w| !w.is_empty()).collect();
        (head.starts_with("vs.position: ") || head.starts_with("vs.varying: ")) && n.len() == 2 && n[0] == n[1]
    })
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
fn each_refused_pair_stays_at_a_site_of_its_own_or_gives_mesa_s_words() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for r in REFUSED {
        let name = r.name;
        match product_outcome(name) {
            Ok(d) if d.is_empty() => println!("{name}: the product gives Mesa's words now"),
            Ok(_) => {}
            Err(e) if mali_ref::is_gap(&e) => println!("{name}: the product refuses it as a gap now: {e}"),
            Err(e) => bad.push(format!("{name}: the product refuses with no gap's message: {e}")),
        }
        match path_differences(name) {
            Err(e) if e.contains(r.path) => println!("{name}: the path refuses: {e}"),
            Err(e) => println!("{name}: the path refuses at another site than {:?}: {e}", r.path),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The site stays lowered: no stage of any reference is refused for a
/// 32-bit operand of a 16-bit operation.
#[test]
fn no_reference_is_refused_at_the_site() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for name in every_name() {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = path_program(&r) {
            if e.contains(SITE) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused at the site:\n{}", bad.join("\n"));
}

/// The tables name every `deqp_snst_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snst_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = every_name().map(str::to_string).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED and REFUSED name each deqp_snst_* reference once");
}

/// With the whole map the path gives Mesa's words; as the link compiles
/// it (no map) the path and the product differ in the vertex code's words
/// alone.
#[test]
fn each_unbound_order_pair_is_mesa_s_words_with_the_whole_map() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for &name in UNBOUND_ORDER {
        let r = mali_ref::Reference::load(name);
        let whole = whole_map(&r.vs, &bindings(name)).and_then(|(map, relinks)| {
            assert!(!relinks, "{name}: the link compiles it again with the map; it belongs to LOWERED or REFUSED");
            program(&r.vs, &r.fs, Some(&map))
        });
        match whole.map(|pair| mali_ref::differences(&r, &pair)) {
            Ok(d) if d.iter().all(|x| x.contains(": FAU words ours")) => {}
            Ok(d) => bad.push(format!("{name}: the path with the whole map differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path with the whole map refuses: {e}")),
        }
        for (what, got) in [("path", path_differences(name)), ("product", product_outcome(name))] {
            match got {
                Ok(d) if d.is_empty() => println!("{name}: the {what} gives Mesa's words as the link compiles it now"),
                Ok(d) if only_vertex_words(&d) => {}
                Ok(d) => {
                    bad.push(format!("{name}: the {what} differs in more than the vertex words:\n  {}", d.join("\n  ")))
                }
                Err(e) => bad.push(format!("{name}: the {what} refuses: {e}")),
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
