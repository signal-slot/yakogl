// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pvr_proj_lod` for a native 3D look-up (`select::gradients_for`): an
//! implicit-level `texture(sampler3D, varying)` of a smooth varying takes
//! the exact plane gradients (`lodm = gradients`, three SampleGrad pairs)
//! under `pvr_native_3d` and `pvr_proj_lod` >= 2, as a cube does. The grid of
//! slices (`pvr_native_3d` 0), `pvr_proj_lod` < 2 and a look-up of a uniform
//! coordinate keep the TPU's own level, their code unchanged. dEQP
//! texture.mipmap.3d.projected (docs/notes/pvr-tex-mipmap-es3.md section 6).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_proj_lod_3d
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::shaderc::online::powervr::chain::compile_fragment;
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::isa_tables::ENUMS;
use yakogl::shaderc::online::powervr::sel::SelOp;
use yakogl::shaderc::online::powervr::select::select;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};

/// One compile at a time: the arena and the switches are process-wide.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// `f` with the switches set, and back at their defaults after it.
fn with<T>(native_3d: i32, proj_lod: i32, f: impl FnOnce() -> T) -> T {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            yakogl::shaderc::pvr_set_native_3d(yakogl::shaderc::PVR_NATIVE_3D_DEFAULT);
            yakogl::shaderc::pvr_set_proj_lod(yakogl::shaderc::PVR_PROJ_LOD_DEFAULT);
        }
    }
    let _r = Reset;
    yakogl::shaderc::pvr_set_native_3d(native_3d);
    yakogl::shaderc::pvr_set_proj_lod(proj_lod);
    f()
}

fn shader(coord: &str) -> String {
    format!(
        "#version 300 es\nprecision highp float;\nuniform highp sampler3D s;\nuniform vec3 u;\nin vec3 v;\n\
         out vec4 o;\nvoid main() {{ o = texture(s, {coord}); }}\n"
    )
}

/// The code image, the `smp` `lodm` values, and the number of SampleGrad
/// groups before the sample.
fn compile(src: &str) -> (Vec<u8>, Vec<u32>, usize) {
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| e.msg).unwrap();
        let grads = select(&l.module, a)
            .unwrap_or_else(|e| panic!("select refused: {e:?}"))
            .groups
            .iter()
            .filter(|g| g.op == SelOp::SampleGrad)
            .count();
        let rec = compile_fragment(&l.module, &l.reflection, a).unwrap_or_else(|e| panic!("chain: {e:?}"));
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut lodm = Vec::new();
        let mut off = 0;
        while off < image.len() {
            let g = decode_group(&image, off).expect("decodes");
            for (_, ph, r) in g.instrs() {
                if ops_for(r, ph).any(|o| o.name == "smp") {
                    lodm.push(r.get("lodm").unwrap_or(0));
                }
            }
            off += g.total;
        }
        (image, lodm, grads)
    })
    .unwrap()
}

fn lodm(name: &str) -> u32 {
    ENUMS
        .iter()
        .find(|e| e.name == "lodm")
        .and_then(|e| e.elems.iter().find(|(_, n)| *n == name))
        .map(|(v, _)| *v)
        .unwrap()
}

#[test]
fn a_native_volume_of_a_varying_samples_with_plane_gradients() {
    let (_, l, grads) = with(1, 2, || compile(&shader("v")));
    assert_eq!(l, [lodm("gradients")], "one smp, explicit gradients");
    assert_eq!(grads, 3, "d/dx and d/dy of u, v and w");
}

#[test]
fn the_grid_and_the_lower_modes_keep_the_tpus_level() {
    let src = shader("v");
    let (grid2, l, g) = with(0, 2, || compile(&src));
    assert!(l.iter().all(|m| *m == lodm("normal")), "{l:?}");
    assert_eq!(g, 0);
    let (grid0, _, _) = with(0, 0, || compile(&src));
    assert_eq!(grid2, grid0, "the grid's code does not depend on pvr_proj_lod");
    let (n1, l, g) = with(1, 1, || compile(&src));
    let (n0, _, _) = with(1, 0, || compile(&src));
    assert_eq!((l, g), (vec![lodm("normal")], 0));
    assert_eq!(n1, n0, "mode 1 is 2D only");
}

#[test]
fn a_uniform_coordinate_keeps_the_tpus_level() {
    let src = shader("u");
    let (on, l, g) = with(1, 2, || compile(&src));
    let (off, _, _) = with(1, 0, || compile(&src));
    assert_eq!((l, g), (vec![lodm("normal")], 0));
    assert_eq!(on, off);
}
