// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES3 `texture.filtering.3d` fragment programs (AM62P tree rows
//! 22-38) on the PowerVR online compiler with native 3D textures on
//! (`pvr_native_3d`, docs/notes/pvr-3d-native.md, docs/notes/pvr-3d-mipmap-hang.md).
//!
//! host-deqp-r22b measured: with native 3D on, every fragment program of those
//! rows compiles to exactly one `smp` with `dmn` 3d and 48 instruction groups;
//! on the grid of slices (switch off) it is 161 groups and two 2D `smp`. The
//! group count is what #1285's watchdog cost scales with, so this pins one 3D
//! `smp` and at most 48 groups (inv-1285-cost's request: "the dEQP 3D
//! filtering program is one smp dmn 3d, <= 48 groups"), and that the grid
//! is two 2D `smp` past that limit. The default is not changed here: each
//! compile sets the switch (`pvr_set_native_3d`) and puts the default back.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_3d_groups
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::shaderc::online::powervr::chain::compile_fragment;
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};

/// The most groups one program of rows 22-38 may take with native 3D on.
const MAX_GROUPS: usize = 48;

/// The compiler keeps its output in one arena and the switch is process-wide:
/// one compile at a time.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// dEQP's 3D filtering fragment shader: es3fTextureFilteringTests'
/// `Texture3DFilteringCase` draws through glsTextureTestUtil's
/// `TextureRenderer` (GLSL 300 es, `PRECISION_HIGHP`), whose 3D float
/// program is `vec4(texture(u_sampler, v_texCoord)) * u_scale + u_bias`.
/// The min filter (NEAREST, LINEAR, the four mipmap ones) is sampler state,
/// so every case of rows 22-38 compiles this one text.
fn deqp_fragment(lookup: &str) -> String {
    format!(
        "#version 300 es\nlayout(location = 0) out mediump vec4 dEQP_FragColor;\n\
         in highp vec3 v_texCoord;\nuniform highp sampler3D u_sampler;\n\
         uniform highp vec4 u_scale;\nuniform highp vec4 u_bias;\n\
         void main (void)\n{{\n\tdEQP_FragColor = vec4({lookup}) * u_scale + u_bias;\n}}\n"
    )
}

/// (instruction groups, `smp` count, `dmn` of each `smp`) of the program.
fn shape(src: &str, native_3d: bool, proj_lod: i32) -> (usize, Vec<u32>) {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    struct Default;
    impl Drop for Default {
        fn drop(&mut self) {
            yakogl::shaderc::pvr_set_native_3d(yakogl::shaderc::PVR_NATIVE_3D_DEFAULT);
            yakogl::shaderc::pvr_set_proj_lod(yakogl::shaderc::PVR_PROJ_LOD_DEFAULT);
        }
    }
    let _d = Default;
    yakogl::shaderc::pvr_set_native_3d(i32::from(native_3d));
    yakogl::shaderc::pvr_set_proj_lod(proj_lod);
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).expect("front end");
        let rec = compile_fragment(&l.module, &l.reflection, a).expect("chain");
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        let (mut off, mut groups, mut dmns) = (0usize, 0usize, Vec::new());
        while off < image.len() {
            let g = decode_group(&image, off).expect("decodes");
            for (_, ph, r) in g.instrs() {
                if ops_for(r, ph).any(|o| o.name == "smp") {
                    dmns.push(r.get("dmn").unwrap_or(0));
                }
            }
            groups += 1;
            off += g.total;
        }
        (groups, dmns)
    })
    .unwrap()
}

fn dmn_3d() -> u32 {
    yakogl::shaderc::online::powervr::isa_tables::ENUMS
        .iter()
        .find(|e| e.name == "dmn")
        .and_then(|e| e.elems.iter().find(|(_, n)| *n == "3d"))
        .map(|(v, _)| *v)
        .expect("dmn has 3d")
}

/// The representative programs, one sampler3D and no 2D sampler each: the
/// nearest/linear cases and the mipmap min-filter cases (the same text; the
/// filter differs only in sampler state, which the compile does not see).
const CASES: &[(&str, &str)] = &[
    ("nearest / linear", "texture(u_sampler, v_texCoord)"),
    ("nearest_mipmap_* / linear_mipmap_*", "texture(u_sampler, v_texCoord)"),
];

#[test]
fn native_3d_programs_are_one_3d_smp_in_at_most_48_groups() {
    let want = dmn_3d();
    for (name, lookup) in CASES {
        let (groups, dmns) = shape(&deqp_fragment(lookup), true, 0);
        assert_eq!(dmns, vec![want], "{name}: one smp with dmn 3d");
        eprintln!("{name}: native 3D, {groups} groups");
        assert!(groups <= MAX_GROUPS, "{name}: {groups} groups, limit {MAX_GROUPS}");
    }
}

#[test]
fn off_it_is_the_grid_of_slices_two_2d_smp() {
    let want = dmn_3d();
    let (groups, dmns) = shape(&deqp_fragment("texture(u_sampler, v_texCoord)"), false, 0);
    eprintln!("grid of slices: {groups} groups, {} smp", dmns.len());
    assert_eq!(dmns.len(), 2, "two 2D samples on the grid");
    assert!(dmns.iter().all(|d| *d != want));
    assert!(groups > MAX_GROUPS, "the grid is far past the limit ({groups} groups)");
}

/// With `pvr_proj_lod` at its default (2) a native volume of a varying takes
/// the exact plane gradients (tests/pvr_proj_lod_3d.rs): still one 3D `smp`,
/// more groups than the same program without them. Measured, and bounded here so a change
/// shows; a program whose vertex shader writes a constant W compiles without
/// the gradients (`set_fs_w_constant`) and is the shorter one.
#[test]
fn with_plane_gradients_it_is_still_one_3d_smp() {
    let src = deqp_fragment("texture(u_sampler, v_texCoord)");
    let (without, _) = shape(&src, true, 0);
    let (groups, dmns) = shape(&src, true, 2);
    eprintln!("native 3D with plane gradients: {groups} groups, {without} without");
    assert_eq!(dmns, vec![dmn_3d()]);
    assert!(groups > without && groups <= 96, "{groups} groups, {without} without");
}
