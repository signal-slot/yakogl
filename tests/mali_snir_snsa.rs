// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snsa_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words, drawn with `--uniform-values`) on the Mali's shader
//! NIR path (feature `mali-shader-nir`, src/shaderc/online/nir/,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! snsite-a measured them refusing at "a sampler in a structure"
//! (from_ir/tex.rs `sampler_of`). That site is lowered on main
//! (tests/mali_snir_sampler_struct.rs, `struct_samplers`), and
//! [`no_reference_is_refused_as_a_sampler_in_a_structure`] holds it for
//! all eight. None of them gives Mesa's words on the path yet: each stops
//! at a later site ([`REFUSED`], measured at this test's commit), and each
//! has a second stop behind the first:
//!
//! - `random_37`, `random_82`: a look-up beside a uniform of the block
//!   (#25284 J1); behind it, `compare_float`'s mediump `abs` inside `?:`.
//!   snir-s1-bcd (plan #494, its sites B and D) lifts both.
//! - `array_in_struct_both`, `unused_both`: `compare_float`'s mediump
//!   `abs(a - b) < 0.05 ? 1.0 : 0.0`, a built-in's call inside a
//!   condition (snir-s1-bcd's site D). Behind it, `unused_both` meets the
//!   unread structure samplers (`struct_read_whole`: Mesa numbers
//!   `u_var.m1`, `u_var.m2` and the other elements of `u_var.m3` too).
//! - `random_51`, `sam_vert`, `samnest_frag`, `samparr_frag`: a
//!   structure holding a sampler and a value of the uniform block
//!   (`member_of`). Its value members need a uniform variable of a
//!   structure type: the translation reads no struct uniform ("a struct
//!   or built-in uniform", from_ir/vars.rs `load`), the shader's
//!   structure table keeps no field layout (nir/mod.rs `StructEntry`), and
//!   `nir_lower_io` refuses "a uniform of a structure type"
//!   (nir/io_link.rs `lower_uniforms`). With site B lifted and this
//!   refusal skipped (measured locally, not committed), `sam_vert` and
//!   `samnest_frag` stop at "a struct or built-in uniform",
//!   `samparr_frag` at the unread structure samplers (`s[0].c`), and
//!   `random_51` at site D.
//!
//! The product (the GL core's compile and link, the old walks where the
//! path refuses) refuses six of them at a gap of its own and gives Mesa's
//! words for `sam_vert` and `samnest_frag` with their struct members set
//! (gl_ref.py sets them; tests/mali_ref `STRUCT_VALUES` does not list
//! these two, so the product is compared with `members_set` here).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsa
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The refusal of the site these references were made for.
const SITE: &str = "a sampler in a structure";

/// The path's refusals where the references stop at this commit.
const LOOKUP_BESIDE_BLOCK: &str = "a look-up and a uniform of the block";
const CALL_IN_CONDITION: &str = "a built-in's call inside an if's condition";
const STRUCT_WITH_VALUE: &str = "a structure holding a sampler and a value of the uniform block";

/// The product's gaps (the old walk's) of the programs it refuses.
const FRAGCOLOR_LANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant";
const MEDIUMP_FS_UNIFORM: &str = "a mediump fragment shader uniform other than a float, vec2, vec3, vec4";

/// What the product (the GL core's compile and link) does with a program.
enum Product {
    /// Refuses it at this gap.
    Gap(&'static str),
    /// Gives Mesa's words, the struct members compared with gl_ref.py's
    /// values.
    MesaWords,
}

/// A program the path still refuses: its name, the path's refusal at
/// this commit, and the product's outcome.
struct Refused {
    name: &'static str,
    path: &'static str,
    product: Product,
}

/// Every `deqp_snsa_*` reference: none is Mesa's words on the path yet
/// (this file's head names the stop behind each refusal).
const REFUSED: &[Refused] = &[
    /* uniform_api.info_query.array_in_struct.sampler2D_samplerCube_both:
     * compare_float's mediump abs inside ?: (snir-s1-bcd site D) */
    Refused { name: "deqp_snsa_array_in_struct_both", path: CALL_IN_CONDITION, product: Product::Gap(FRAGCOLOR_LANE) },
    /* uniform_api.random.37: bvec2[5] and bool uniforms beside the
     * structure's look-ups (#25284 J1, snir-s1-bcd site B), then site D */
    Refused { name: "deqp_snsa_random_37", path: LOOKUP_BESIDE_BLOCK, product: Product::Gap(FRAGCOLOR_LANE) },
    /* uniform_api.random.51: structType1 {samplerCube m0; vec3 m1} */
    Refused { name: "deqp_snsa_random_51", path: STRUCT_WITH_VALUE, product: Product::Gap(FRAGCOLOR_LANE) },
    /* uniform_api.random.82: bvec4, bvec2, bool[5], int beside the
     * structure's look-up (site B), then site D, then u_var3.m0[0], [1]
     * and [3] unread */
    Refused { name: "deqp_snsa_random_82", path: LOOKUP_BESIDE_BLOCK, product: Product::Gap(FRAGCOLOR_LANE) },
    /* shaders.struct.uniform.sampler_vertex: S {float a; vec3 b;
     * sampler2D c} */
    Refused { name: "deqp_snsa_sam_vert", path: STRUCT_WITH_VALUE, product: Product::MesaWords },
    /* shaders.struct.uniform.sampler_nested_fragment: S {float a; T {sampler2D
     * a; vec2 b} b; int c} */
    Refused { name: "deqp_snsa_samnest_frag", path: STRUCT_WITH_VALUE, product: Product::MesaWords },
    /* shaders.struct.uniform.sampler_array_fragment: S s[2], s[0].c
     * unread */
    Refused { name: "deqp_snsa_samparr_frag", path: STRUCT_WITH_VALUE, product: Product::Gap(MEDIUMP_FS_UNIFORM) },
    /* uniform_api.info_query.unused_uniforms.sampler2D_samplerCube_both:
     * site D, then u_var.m1, m2[*], m3[0] and m3[2] unread */
    Refused { name: "deqp_snsa_unused_both", path: CALL_IN_CONDITION, product: Product::Gap(FRAGCOLOR_LANE) },
];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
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

/// The path's differences from the reference: every one but the FAU
/// words, which the product's record fills after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The product's differences from the reference, its struct members
/// compared with gl_ref.py's values (the references were drawn with
/// `--uniform-values`, which sets them).
fn product_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs)?;
    Ok(mali_ref::differences_members_but_cap(&r, &pair, true))
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_pair_stays_at_its_site_or_gives_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for r in REFUSED {
        let name = r.name;
        match r.product {
            Product::Gap(gap) => {
                if let Some(m) = mali_ref::refusal_change(name, gap) {
                    bad.push(m);
                }
            }
            Product::MesaWords => match product_differences(name) {
                Ok(d) if d.is_empty() => {}
                Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
                Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
            },
        }
        match path_differences(name) {
            Err(e) if e.contains(r.path) => println!("{name}: the path refuses: {e}"),
            Err(e) => println!("{name}: the path refuses at another site than {:?}: {e}", r.path),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; pin it as lowered"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The site stays lowered: no reference is refused as a sampler in a
/// structure.
#[test]
fn no_reference_is_refused_as_a_sampler_in_a_structure() {
    let _one = serial();
    let mut bad = Vec::new();
    for r in REFUSED {
        let src = mali_ref::Reference::load(r.name);
        if let Err(e) = program(&src.vs, &src.fs) {
            if e.ends_with(SITE) {
                bad.push(format!("{}: {e}", r.name));
            }
        }
    }
    assert!(bad.is_empty(), "refused as a sampler in a structure:\n{}", bad.join("\n"));
}

/// The table names every `deqp_snsa_*` reference on disk, once.
#[test]
fn the_table_names_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snsa_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = REFUSED.iter().map(|r| r.name.to_string()).collect();
    named.sort();
    assert_eq!(named, on_disk, "REFUSED names each deqp_snsa_* reference once");
}
