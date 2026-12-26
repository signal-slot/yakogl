// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snat_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/nir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! snat-refs made them for refusal site 5 (nir/from_ir/vars.rs:536): a dead
//! alias `a_{i+16}` bound at the location of `a_i` (dEQP-GLES2
//! `attribute_location.bind_inactive_aliasing.*`, one pair per attribute
//! type). Each pair has a `.bind` file with the draw's glBindAttribLocation
//! calls; each is compiled here the way glBindAttribLocation and
//! glLinkProgram compile it ([`link_map`]).
//!
//! Measured when snat-pin wrote the test: the path refused all six pairs
//! at that site, with one text, and the product (the GL core's compile
//! and link) compiled them on the old path to words that are not Mesa's.
//! snat-lower lowered the site: the link's map of these programs names
//! the 16 active attributes alone (src/gl/program.rs `reorder_map`), and
//! a declaration it does not name is an inactive one, dropped
//! (snir/product.rs `with_inactive`), whose variable the path keeps at no
//! location until the dead inputs' removal, as Mesa drops it before its
//! link places anything.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product is byte-equal to the reference in every region.
//! - [`DIFFERS`]: the path compiles the program past the site, but not to
//!   Mesa's words; the comment says where the words part. The product
//!   never gives Mesa's words for it, or the test says so.
//! - [`REFUSED`]: the path refuses the program with the text pinned here.
//!   A moved refusal, or Mesa's words, fails the test: move the pair.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snat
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
const SITE: &str = "an attribute past the 16 generic slots (aliased by its binding)";

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &["deqp_snat_maxinact_float", "deqp_snat_maxinact_vec2", "deqp_snat_maxinact_vec3"];

/// The programs the path compiles past the site to words that are not
/// Mesa's: the name and the prefix of every region that differs.
const DIFFERS: &[(&str, &str)] = &[
    /* `color += vec4(a_i)` of a matrix under `if (u_A != 0.0)`: the path
     * selects (`MUX.v2i16`) the first sum before it adds the next matrix's
     * columns, one select pair more per matrix than Mesa, which adds the
     * first two matrices' columns before its first select */
    ("deqp_snat_maxinact_mat2", "vs."),
    ("deqp_snat_maxinact_mat3", "vs."),
    ("deqp_snat_maxinact_mat4", "vs."),
];

/// A program the path still refuses: its name and the path's refusal.
struct Refused {
    name: &'static str,
    path: &'static str,
}

const REFUSED: &[Refused] = &[];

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
/// link, two attributes share a location, or the map orders two active
/// attributes the other way round from the compile, `layout_reorders`).
/// A link that compiles again for a reorder alone (`reorder_map`: every
/// active attribute where the GL places it without a compile, a bound one
/// at its binding, an unbound one at the compile's location) keeps the
/// compile's own shader when that compile fails: the bool of `Some` says
/// the map is that optional one.
fn link_map(vs_src: &str, binds: &[(String, u8)]) -> Result<Option<(ShcAttribMap, bool)>, String> {
    whole_map(vs_src, binds).map(|(map, must, reorder)| match reorder {
        _ if must => Some((map, false)),
        Some(r) => Some((r, true)),
        None => None,
    })
}

/// [`link_map`]'s map of every attribute, whether the link must compile
/// the vertex shader again with it (the layout was left to the link, or
/// two attributes alias), and the reorder map when the bindings reorder
/// the attributes.
fn whole_map(vs_src: &str, binds: &[(String, u8)]) -> Result<(ShcAttribMap, bool, Option<ShcAttribMap>), String> {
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
    /* the compile's lowest location of each attribute, before the map's */
    let base = |name: &[u8]| {
        let rows = (vs.num_attribs as usize).min(vs.attribs.len());
        (0..rows).filter(|&i| yakogl::shaderc::attrib_name(&vs, i) == name).map(|i| vs.attribs[i].location).min()
    };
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
    let reorder = (|| {
        let mut r = map;
        let mut taken = [false; LOCS];
        let mut placed = Vec::new();
        for (d, name) in r.b[..n].iter_mut().zip(&names).filter(|(d, _)| active(d)) {
            let b = base(name)?;
            let at = binds.iter().find(|x| x.0.as_bytes() == &name[..]).map_or(b, |x| x.1);
            let end = usize::from(at) + usize::from(d.columns.max(1));
            if end > LOCS || taken[usize::from(at)..end].iter().any(|t| *t) {
                return None;
            }
            taken[usize::from(at)..end].iter_mut().for_each(|t| *t = true);
            d.location = at;
            placed.push((b, at));
        }
        placed.iter().any(|&(b1, l1)| placed.iter().any(|&(b2, l2)| b1 < b2 && l1 > l2)).then_some(r)
    })();
    Ok((map, deferred || aliases, reorder))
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
        Some((map, optional)) => match compile_bound(&r.vs, &r.fs, &map) {
            Err(_) if optional => mali_ref::outcome(name),
            got => got.map(|pair| mali_ref::differences_but_cap(&r, &pair)),
        },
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
    match link_map(&r.vs, &bindings(&r.name))? {
        Some((map, optional)) => match program(&r.vs, &r.fs, Some(&map)) {
            Err(_) if optional => program(&r.vs, &r.fs, None),
            got => got,
        },
        None => program(&r.vs, &r.fs, None),
    }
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
    LOWERED.iter().copied().chain(DIFFERS.iter().map(|d| d.0)).chain(REFUSED.iter().map(|r| r.name))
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
fn each_differing_pair_compiles_on_the_path_and_parts_where_named() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for &(name, region) in DIFFERS {
        match product_outcome(name) {
            Ok(d) if d.is_empty() => {
                bad.push(format!("{name}: the product gives Mesa's words now; move it to LOWERED"))
            }
            Ok(_) => {}
            Err(e) if mali_ref::is_gap(&e) => println!("{name}: the product refuses it as a gap now: {e}"),
            Err(e) => bad.push(format!("{name}: the product refuses with no gap's message: {e}")),
        }
        match path_differences(name) {
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
            Ok(d) if d.is_empty() => bad.push(format!("{name}: the path gives Mesa's words now; move it to LOWERED")),
            Ok(d) if d.iter().all(|x| x.starts_with(region)) => {}
            Ok(d) => bad.push(format!("{name}: the path differs outside {region}:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_refused_pair_keeps_its_pinned_refusal() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for r in REFUSED {
        let name = r.name;
        match product_outcome(name) {
            Ok(d) if d.is_empty() => {
                bad.push(format!("{name}: the product gives Mesa's words now; move it to LOWERED"))
            }
            Ok(_) => {}
            Err(e) if mali_ref::is_gap(&e) => println!("{name}: the product refuses it as a gap now: {e}"),
            Err(e) => bad.push(format!("{name}: the product refuses with no gap's message: {e}")),
        }
        match path_differences(name) {
            Err(e) if e.contains(r.path) => {}
            Err(e) => bad.push(format!("{name}: the path refuses at another site than {:?}: {e}", r.path)),
            Ok(d) if d.is_empty() => bad.push(format!("{name}: the path gives Mesa's words now; move it to LOWERED")),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// No reference is refused at another site than the pinned one.
#[test]
fn no_reference_is_refused_elsewhere() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for name in every_name() {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = path_program(&r) {
            if !e.contains(SITE) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused at another site:\n{}", bad.join("\n"));
}

/// The tables name every `deqp_snat_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snat_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = every_name().map(str::to_string).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED, DIFFERS and REFUSED name each deqp_snat_* reference once");
}
