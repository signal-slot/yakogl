// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Uniforms of a structure type on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md): snir-map-s1's group E, the OK3572-C
//! S1 not-pass `uniform_api.random.*` cases at 02d37ba7 (plan #494,
//! issue #27010), which stopped at a structure uniform after the matrix
//! parameter (snir-matparam-member) or at once ("a struct or built-in
//! uniform").
//!
//! A structure uniform is one variable of its type, as glsl_to_nir makes
//! it; a member's read is its deref chain; `nir_lower_io` places the
//! members in `gl_nir_link_uniforms`' packed layout (one parameter per
//! leaf, in field order); the product's record uploads each leaf row at
//! its place (src/shaderc/online/nir/from_ir/struct_uniforms.rs,
//! nir/io_offset.rs, nir/io_link.rs `lower_uniforms`, snir/select.rs
//! `ubo_layout`). A matrix member passed to an `in` matrix parameter is
//! copied through its chain (from_ir/matrix_params.rs). A sampler in the
//! structure is split out as before (from_ir/tex.rs).
//!
//! The references (tools/mali/testdata/, Mesa 26.2.1's G610 drm-shim,
//! the struct members set by gl_ref.py's `--uniform-values`) were drawn
//! with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_snir_suni_<name> --instrument shim`:
//! `rnd<N>` is `uniform_api.random.<N>` verbatim from the program set of
//! tools/cts/deqp-es2-programs.sh (`.70` and `.80` are
//! `deqp_snir_lstruct_rnd70` / `_rnd80`, the same texts); the shapes are
//! their own files:
//!
//! - `shape_members`: a float, vec3, int and bool member beside a vec2
//!   uniform, in a mediump fragment shader (the members 32-bit, read
//!   through `f2fmp`);
//! - `shape_nested`: a vertex shader's nested structure, an array of
//!   structures inside it and an array of the structure, partly read;
//! - `shape_matparam`: a structure's mediump `mat2` member passed to a
//!   `mat2` parameter;
//! - `shape_sampler`: a structure holding a sampler between two values;
//! - `shape_resize`: an array of structures `update_array_sizes` shortens
//!   to its last read element, then a uniform after it.
//!
//! Three checks:
//!
//! - [`MESA_IN_THE_PRODUCT`]: the program through the shader NIR path's
//!   product (`compile_program_stage` of each stage, the record's words,
//!   facts and uniform words) is Mesa's.
//! - [`MESA_ON_THE_PATH`]: the path's words are Mesa's (all but the FAU
//!   words, which the record fills), but the product's stage runs out of
//!   the compiler's scratch arena (each needs more than the store's
//!   scratch; the old walks then take the program as before). `.48`'s
//!   shows as the vertex link's "the fragment shader is not known".
//! - [`STILL_REFUSED`]: the group-E programs the path still refuses, with
//!   the place each stops now.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_struct_uniform
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// Mesa's words through the shader NIR path's product.
const MESA_IN_THE_PRODUCT: &[&str] = &[
    "deqp_snir_suni_shape_members",
    "deqp_snir_suni_shape_nested",
    "deqp_snir_suni_shape_matparam",
    "deqp_snir_suni_shape_sampler",
    "deqp_snir_suni_shape_resize",
    "deqp_snir_suni_rnd62",
    "deqp_snir_suni_rnd89",
];

/// The product's stage's refusal of a program larger than the store's
/// scratch arena.
const OUT_OF_SCRATCH: &str = "the scratch arena ran out";

/// The same, where the fragment shader's translation ran out of it: the
/// vertex shader's link goes on without it (snir/pipeline/vs.rs).
const FS_NOT_KNOWN: &str = "nir_opt_varyings: the fragment shader is not known";

/// Mesa's words on the path; the product's stage runs out of scratch
/// (each program's peak is above the store's 4 MiB), with this refusal.
const MESA_ON_THE_PATH: &[(&str, &str)] = &[
    ("deqp_snir_suni_rnd9", OUT_OF_SCRATCH),
    ("deqp_snir_suni_rnd13", OUT_OF_SCRATCH),
    ("deqp_snir_suni_rnd20", OUT_OF_SCRATCH),
    ("deqp_snir_suni_rnd27", OUT_OF_SCRATCH),
    ("deqp_snir_suni_rnd48", FS_NOT_KNOWN),
];

/// The stops of the programs the path still refuses.
const OPT_VARYINGS_DEREF: &str = "nir_opt_varyings: a code motion through a uniform array or structure element";
const SAMPLER_ARRAY_IN_STRUCT_ARRAY: &str = "a sampler array in an array of structures (an array of arrays)";
const SAMPLER_IN_NESTED_ARRAYS: &str = "a sampler in nested arrays of structures (an array of arrays)";
const UNREAD_STRUCT_SAMPLERS: &str = "a structure some of whose samplers no look-up of the stage reads";
const VERTEX_LOOK_UP: &str = "bi_emit_instr: a texture look-up in a vertex shader";
const ARRAY_OF_ONE_MATRIX: &str = "a matrix argument that is an expression or an element at a run-time index";
const RESIZED_ARRAY_LAYOUT: &str = "a uniform other than a float, vec2, vec3, vec4 or mat4";

/// Each group-E program the path still refuses, and where it stops.
const STILL_REFUSED: &[(&str, &str)] = &[
    /* u_var0.m0[k].m2 a sampler array inside an array of structures */
    ("deqp_snir_suni_rnd3", SAMPLER_ARRAY_IN_STRUCT_ARRAY),
    /* the uniform arrays update_array_sizes shortens (u_var1[2] the last
     * read), uploaded whole by the record's layout (select.rs
     * `UboLayout::from_loads`): the same stop as .80, which has no
     * structure */
    ("deqp_snir_suni_rnd4", RESIZED_ARRAY_LAYOUT),
    /* the link moves a fragment expression of a uniform's element or
     * member into the vertex shader: nir_opt_varyings' deref motion is
     * not built (.70 has no structure in it) */
    ("deqp_snir_suni_rnd8", OPT_VARYINGS_DEREF),
    ("deqp_snir_suni_rnd21", OPT_VARYINGS_DEREF),
    ("deqp_snir_lstruct_rnd70", OPT_VARYINGS_DEREF),
    ("deqp_snir_suni_rnd74", OPT_VARYINGS_DEREF),
    ("deqp_snir_suni_rnd75", OPT_VARYINGS_DEREF),
    /* a sampler in an array of structures inside an array of structures */
    ("deqp_snir_suni_rnd23", SAMPLER_IN_NESTED_ARRAYS),
    ("deqp_snir_suni_rnd79", SAMPLER_IN_NESTED_ARRAYS),
    /* a structure's sampler the stage does not look up (Mesa numbers
     * them all, tex.rs `struct_read_whole`) */
    ("deqp_snir_suni_rnd24", UNREAD_STRUCT_SAMPLERS),
    ("deqp_snir_suni_rnd41", UNREAD_STRUCT_SAMPLERS),
    /* a structure's sampler looked up in the vertex shader */
    ("deqp_snir_suni_rnd25", VERTEX_LOOK_UP),
    /* compare_matN(u_var[0], ...) of a `matN u_var[1]` (an array of one,
     * which the front end's row does not tell from a matrix) */
    ("deqp_snir_suni_rnd54", ARRAY_OF_ONE_MATRIX),
    ("deqp_snir_suni_rnd81", ARRAY_OF_ONE_MATRIX),
    /* as .4: u_var0[2] the last read of `ivec2 u_var0[5]` */
    ("deqp_snir_lstruct_rnd80", RESIZED_ARRAY_LAYOUT),
    ("deqp_snir_suni_rnd94", RESIZED_ARRAY_LAYOUT),
];

/// The refusals of a structure uniform before this change.
const STRUCT_UNIFORM_STOPS: &[&str] = &[
    "a struct or built-in uniform",
    "a matrix argument that is a structure uniform's member",
    "a structure holding a sampler and a value of the uniform block",
    "a uniform of a structure type",
];

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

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

/// The path's differences from reference `name`: every one but the FAU
/// words, which the product's record fills after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences_members(&r, &pair, true).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The program of reference `name` through the shader NIR path's product,
/// a record per stage (the GL core's link of a program the path owns),
/// or the first stage's refusal.
fn product_pair(name: &str) -> Result<mali_ref::Pair, String> {
    let r = mali_ref::Reference::load(name);
    let mut stages = Vec::new();
    for stage in [SHC_STAGE_VERTEX, SHC_STAGE_FRAGMENT] {
        let _keep = yakogl::shaderc::online::store::test_keep();
        let s = yakogl::shaderc::online::store::with_scratch(|a| {
            let src = product::Sources { vs: r.vs.as_bytes(), fs: r.fs.as_bytes(), map: None };
            let keep = yakogl::shaderc::online::store::keep();
            match yakogl::shaderc::online::mali::compile_program_stage(stage, src, 1, a, keep) {
                Ok((sh, _)) => Ok(mali_ref::stage_of(&sh)),
                Err(PassError::Refused { pass, shape }) => Err(format!("{pass}: {shape}")),
                Err(PassError::Mali(e)) => Err(format!("{e:?}")),
            }
        })
        .expect("the scratch arena is free")?;
        stages.push(s);
    }
    let fs = stages.pop().expect("two stages");
    let vs = stages.pop().expect("two stages");
    Ok(mali_ref::Pair { vs, fs })
}

#[test]
fn the_product_of_the_path_is_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in MESA_IN_THE_PRODUCT {
        let r = mali_ref::Reference::load(name);
        match product_pair(name) {
            Ok(pair) => {
                let d = mali_ref::differences_members(&r, &pair, true);
                if !d.is_empty() {
                    bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_large_programs_are_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in MESA_ON_THE_PATH.iter().map(|p| p.0).chain(MESA_IN_THE_PRODUCT.iter().copied()) {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
    }
    for &(name, stop) in MESA_ON_THE_PATH {
        match product_pair(name) {
            Err(e) if e.contains(stop) => {}
            Err(e) => bad.push(format!("{name}: the product stops elsewhere: {e}")),
            Ok(_) => println!("{name}: the product's stages fit the scratch now; move it to MESA_IN_THE_PRODUCT"),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The group-E programs still refused stop where the list says, none at a
/// structure uniform; one that compiles to Mesa's words is printed (an
/// improvement, for the list's next change).
#[test]
fn the_programs_still_refused_stop_where_listed() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, stop) in STILL_REFUSED {
        match path_differences(name) {
            Err(e) if STRUCT_UNIFORM_STOPS.iter().any(|s| e.contains(s)) => {
                bad.push(format!("{name}: the path stops at a structure uniform: {e}"))
            }
            Err(e) if e.contains(stop) => {}
            Err(e) => bad.push(format!("{name}: the path stops elsewhere than {stop:?}: {e}")),
            Ok(d) if d.is_empty() => println!("{name}: Mesa's words on the path now"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, differing:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// What the path does not build of a structure uniform is refused by name.
#[test]
fn what_is_not_built_is_refused_by_name() {
    let _one = serial();
    const VS: &str = "attribute highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
    let cases = [
        /* Mesa keeps the structure's words placed while a look-up reads
         * it; the path's structure variable goes with its last read */
        (
            "precision mediump float;\nstruct S { float a; sampler2D s; };\nuniform S u;\nuniform float k;\n\
             void main() { gl_FragColor = texture2D(u.s, vec2(0.5)) * k; }\n",
            "of which the stage reads no value",
        ),
        /* Mesa numbers the structure's samplers before `t`'s */
        (
            "precision mediump float;\nstruct S { float a; sampler2D s; };\nuniform S u;\nuniform sampler2D t;\n\
             void main() { gl_FragColor = texture2D(t, vec2(0.5)) * u.a; }\n",
            "a sampler looked up after a structure uniform none of whose samplers the stage looks up",
        ),
        /* an element of an array of structures at a run-time index:
         * the front end's select over the elements (aggregates.rs) */
        (
            "precision mediump float;\nstruct S { float a; };\nuniform S u[3];\nuniform int i;\n\
             void main() { gl_FragColor = vec4(u[i].a); }\n",
            "a select of a run-time index that is not the elements of one array",
        ),
    ];
    let mut bad = Vec::new();
    for (fs, want) in cases {
        match program(VS, fs) {
            Err(e) if e.contains(want) => {}
            Err(e) => bad.push(format!("{fs}: {e}, not a refusal for {want:?}")),
            Ok(_) => bad.push(format!("{fs}: compiles, not a refusal for {want:?}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
