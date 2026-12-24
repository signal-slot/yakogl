// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Bifrost's selection and the passes after it (select_bifrost.rs and
//! yakogl-mali-bi-ir's `early`) against Mesa's prints on the Mali-G31.
//!
//! For each arch-7 reference (`tools/mali/testdata/v7`, drawn by
//! `tools/mali/bir_refs.sh`): the arch-7 pipeline's NIR of each variant
//! (pipeline_tests.rs's run: the pair's link, the pipeline on arch 7), the
//! selection, `early::optimize`, and the print (`bi_ir::print::shader`)
//! compared byte for byte with Mesa's print before register allocation
//! (`<pair>.<variant>.prera.bir`, `BIFROST_MESA_DEBUG=shaders`,
//! bifrost_compile.c:4538-4539). A vertex shader's varying variant is
//! selected after its position variant, with the FAU layout the position
//! one left, as Mesa compiles them.
//!
//! The run is: features host-test,gpu-mali,shaderc-online,no-shader-table
//! (`cargo test -p yakogl-shaderc-mali --no-default-features --features
//! host-test,gpu-mali,shaderc-online,no-shader-table --lib select_bifrost`).

extern crate std;
use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use yakogl_mali_bi_ir::early::{self, FauLayout};
use yakogl_mali_bi_ir::print;

use super::pipeline::{self, Variant};
use super::pipeline_tests::{
    arch7_names, arch7_read, leak, mark_do_while, pair_link, read_back, refusal, varying_link, vertex_options, PairLink,
};
use super::select_bifrost::{select, Idvs, Options};
use super::Stage;
use crate::shaderc::online::arena::Arena;

/// The Mali-G31's GPU_ID (tools/mali/drm_shim_ref.sh --gpu g31).
const G31: u32 = 0x7093_0000;

/// The fragment shader's print, or the refusal.
fn fragment(p: &PairLink) -> Result<String, String> {
    let mut buf = std::vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let mut vbuf = std::vec![0u8; 16 << 20];
    let varena = Arena::new(&mut vbuf);
    let opts = pipeline::FragmentOptions { arch: 7, link: varying_link(&p.link), nr_cbufs_for_fragcolor: 1 };
    let mut fsh = read_back(&arena, Stage::Fragment, leak(p.fs_ssa.clone()))?;
    mark_do_while(&mut fsh, &p.fs_loops)?;
    let mut vsh = read_back(&varena, Stage::Vertex, leak(p.vs_ssa.clone()))?;
    mark_do_while(&mut vsh, &p.vs_loops)?;
    let info = pipeline::fragment(&mut fsh, Some(&mut vsh), &opts, None).map_err(refusal)?;
    let sel =
        Options { gpu_id: G31, idvs: Idvs::None, outputs_written: info.outputs_written, fau: FauLayout::default() };
    let mut ctx = select(&mut fsh, &sel).map_err(refusal)?;
    early::optimize(&mut ctx, true);
    Ok(print::shader(&ctx.shader))
}

/// One vertex variant's print, or the refusal; `fau` is the layout the
/// variant before it left, and the one this one leaves.
fn vertex_variant(p: &PairLink, variant: Variant, idvs: Idvs, fau: &mut FauLayout) -> Result<String, String> {
    let opts = pipeline::Options { arch: 7, ..vertex_options(&p.link) };
    let mut buf = std::vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let mut fbuf = std::vec![0u8; 16 << 20];
    let farena = Arena::new(&mut fbuf);
    let mut sh = read_back(&arena, Stage::Vertex, leak(p.vs_ssa.clone()))?;
    mark_do_while(&mut sh, &p.vs_loops)?;
    let mut fsh = read_back(&farena, Stage::Fragment, leak(p.fs_ssa.clone()))?;
    mark_do_while(&mut fsh, &p.fs_loops)?;
    pipeline::vertex(&mut sh, Some(&mut fsh), variant, &opts, None).map_err(refusal)?;
    let sel = Options { gpu_id: G31, idvs, outputs_written: 0, fau: fau.clone() };
    let mut ctx = select(&mut sh, &sel).map_err(refusal)?;
    early::optimize(&mut ctx, false);
    *fau = ctx.fau.clone();
    Ok(print::shader(&ctx.shader))
}

/// A vertex shader's two prints (position, varying), the varying variant
/// after the position one as Mesa compiles them.
fn vertex(p: &PairLink) -> [Result<String, String>; 2] {
    let mut fau = FauLayout::default();
    let position = vertex_variant(p, Variant::Position, Idvs::Position, &mut fau);
    let varying = vertex_variant(p, Variant::Varying, Idvs::Varying, &mut fau);
    [position, varying]
}

/// The first line that differs.
fn first_diff(want: &str, got: &str) -> String {
    for (n, (w, g)) in want.split('\n').zip(got.split('\n')).enumerate() {
        if w != g {
            return format!("line {}: Mesa `{w}`, ours `{g}`", n + 1);
        }
    }
    format!("lengths {} and {}", want.len(), got.len())
}

/// The verdict of one variant: `None` equal, else what differs or the
/// refusal.
fn verdict(got: std::thread::Result<Result<String, String>>, want: &str) -> Option<String> {
    match got {
        Err(_) => Some("a panic".to_string()),
        Ok(Err(r)) => Some(format!("refused: {r}")),
        Ok(Ok(g)) if g == want => None,
        Ok(Ok(g)) => Some(first_diff(want, &g)),
    }
}

/// Every arch-7 reference's variants, selected and passed, print as Mesa's
/// do before register allocation.
#[test]
fn the_bifrost_selection_on_the_arch_7_references() {
    let mut equal = 0;
    let mut fails = Vec::new();
    for n in &arch7_names(".fs.nir") {
        let read = |ext: &str| arch7_read(n, ext);
        let p = match pair_link(&read("vert"), &read("frag"), read("vs.ssa.nir"), &read("fs.ssa.nir")) {
            Ok(p) => p,
            Err(r) => {
                fails.push(format!("{n}: the link: {r}"));
                continue;
            }
        };
        let fs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fragment(&p)));
        let vs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| vertex(&p)));
        let (pos, var) = match vs {
            Ok([a, b]) => (Ok(a), Ok(b)),
            Err(_) => (Err(std::boxed::Box::new(()) as _), Err(std::boxed::Box::new(()) as _)),
        };
        for (variant, got) in [("fs", fs), ("vs.position", pos), ("vs.varying", var)] {
            match verdict(got, &read(&format!("{variant}.prera.bir"))) {
                None => equal += 1,
                Some(d) => fails.push(format!("{n}.{variant}: {d}")),
            }
        }
    }
    std::eprintln!("{equal} equal, {} not", fails.len());
    assert!(fails.is_empty(), "{} variants differ from Mesa's:\n{}", fails.len(), fails.join("\n"));
}
