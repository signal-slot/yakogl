// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `StageMeta::of`'s varying counts (docs/notes/mali-draw-limits.md): a vertex
//! layout row of no component, which Mesa's link leaves out of the stored
//! varyings, is not a varying written. And the metas of records our
//! compiler makes, against the board's program and Mesa's draws.
//!
//! Feature set: `--no-default-features --features
//! host-test,gpu-mali,shaderc-online,no-shader-table`.

use super::*;
use crate::shaderc::online::mali::{VaryingSlot, MALI_RECORD_MAGIC};

fn record(stage: u32, varyings: &[VaryingSlot]) -> MaliShader<'_> {
    MaliShader {
        magic: MALI_RECORD_MAGIC,
        stage,
        preload: 0,
        work_reg_count: 0,
        secondary: None,
        no_psiz_offset: None,
        fau: &[],
        attributes: &[],
        varyings,
        colour_f16: false,
        colour_outputs: 0,
        compacted: false,
        moved: &[],
        sampler: None,
        samplers: &[],
        cube_samplers: 0,
        cube_layers: 0,
        helper_threads: false,
        can_discard: false,
        uses_flat_shading: false,
        ubo: &[],
        undef_inputs: false,
        forms_at_link: false,
        program: 0,
        awaits_program: None,
        tls_size: 0,
        arch7: None,
    }
}

const POS: VaryingSlot = VaryingSlot { varying: None, comps: 4, section: Section::Position, offset: 0, mask: 0xf };

fn generic(location: u8, mask: u8, offset: u16) -> VaryingSlot {
    VaryingSlot { varying: Some(location), comps: mask.count_ones() as u8, section: Section::Generic, offset, mask }
}

fn counts(stage: u32, rows: &[VaryingSlot]) -> (u32, u32) {
    let meta = StageMeta::of(&record(stage, rows)).expect("a valid record");
    let meta = meta.meta();
    (meta.info.varyings, meta.info.varying_bytes)
}

/// Every lane folded to a constant: the layout holds only placeholder rows,
/// so the vertex shader writes no varying (the 24 `shaders.matrix` cases).
#[test]
fn vertex_all_placeholders_write_no_varying() {
    let rows = [POS, generic(0, 0, 0), generic(1, 0, 0)];
    assert_eq!(counts(SHC_STAGE_VERTEX, &rows), (0, 0));
}

/// A placeholder beside a stored varying is not counted; the bytes are the
/// stored row's.
#[test]
fn vertex_placeholder_beside_stored_row() {
    let rows = [POS, generic(0, 0, 0), generic(1, 0x7, 0), generic(2, 0, 12)];
    assert_eq!(counts(SHC_STAGE_VERTEX, &rows), (1, 12));
}

/// Stored rows are all counted, partial masks by their components.
#[test]
fn vertex_stored_rows_counted() {
    let rows = [POS, generic(0, 0xf, 0), generic(1, 0x3, 16)];
    assert_eq!(counts(SHC_STAGE_VERTEX, &rows), (2, 24));
}

/// A fragment record's rows are the varyings read: counted as before, with
/// no bytes.
#[test]
fn fragment_rows_counted_as_read() {
    let rows = [generic(0, 0x7, 0), generic(1, 0x1, 12)];
    assert_eq!(counts(SHC_STAGE_FRAGMENT, &rows), (2, 0));
}

/* ---- the compiler's records (src/shaderc/online/mali/) ----------------
 *
 * The code generator's own tests hold these programs' words and records to
 * Mesa's (tests.rs there); these hold what the frame builder takes from the
 * same records. */

use crate::mali::frame::{PushWord, SecondaryProgram, Sysval};
use crate::shaderc::online::{codegen, store};
use crate::shaderc::ShcShader;

/// A file of tools/mali/testdata.
macro_rules! td {
    ($f:literal) => {
        include_str!(concat!("../../tools/mali/testdata/", $f))
    };
}

/// One stage compiled alone, by the code generator itself (no back-end
/// entry point, no cache, no link): its meta and its record's FAU slots.
fn alone(stage: u32, src: &str) -> (StageMeta, usize) {
    let _k = store::test_keep();
    let sh = store::with_scratch(|s| {
        codegen::compile_linked_blocks(stage, src.as_bytes(), 0, &[], s, store::keep()).map(|(sh, _)| sh)
    })
    .expect("the scratch arena is free")
    .expect("the code generator compiles it");
    let record = MaliShader::of(&sh).expect("a Mali record");
    (StageMeta::of(record).expect("the frame builder takes the record"), record.fau_slots())
}

/// A program's vertex and fragment metas through the back end's entry
/// points, in the order the GL core calls them (glCompileShader of each
/// stage, then glLinkProgram: `compile_vs_linked` with no attribute map,
/// where 1 keeps the vertex shader's own record, then `link`, which may
/// replace the fragment record). Every record is released before the
/// compiler's lock is.
fn linked(vs: &str, fs: &str) -> (StageMeta, StageMeta) {
    use crate::shaderc::online::backend::{release, retain, SHC_ONLINE};
    let _serial = store::test_lock();
    let (vsrc, fsrc) = (format!("{vs}\0"), format!("{fs}\0"));
    let mut log = [0 as core::ffi::c_char; 512];
    let (compile, vs_linked, link) = (
        SHC_ONLINE.compile.expect("the back end compiles"),
        SHC_ONLINE.compile_vs_linked.expect("the back end builds the program's vertex shader"),
        SHC_ONLINE.link.expect("the back end links"),
    );
    let (mut v, mut f) = (ShcShader::ZERO, ShcShader::ZERO);
    // SAFETY: NUL-terminated sources, real outputs, a log of the announced size.
    let rc = unsafe { compile(SHC_STAGE_VERTEX, vsrc.as_ptr().cast(), &mut v, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the vertex shader compiles");
    // SAFETY: as above.
    let rc = unsafe { compile(SHC_STAGE_FRAGMENT, fsrc.as_ptr().cast(), &mut f, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the fragment shader compiles");
    /* the shader object keeps its record; the program holds its own copy,
     * which the link may replace */
    let object = f;
    retain(&object);
    let mut pv = ShcShader::ZERO;
    // SAFETY: a NUL-terminated source, the program's fragment shader, a
    // real output and a log of the announced size.
    let rc = unsafe { vs_linked(vsrc.as_ptr().cast(), core::ptr::null(), &f, &mut pv, log.as_mut_ptr(), log.len()) };
    match rc {
        0 => {
            release(&v);
            v = pv;
        }
        1 => {}
        _ => panic!("the program's vertex shader is refused: {rc}"),
    }
    // SAFETY: two distinct valid shaders and a log of the announced size.
    let rc = unsafe { link(&v, &mut f, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the program links");
    let meta = |sh: &ShcShader| {
        StageMeta::of(MaliShader::of(sh).expect("a Mali record")).expect("the frame builder takes the record")
    };
    let metas = (meta(&v), meta(&f));
    for sh in [&v, &f, &object] {
        release(sh);
    }
    metas
}

/// What the frame builder's `ShaderMeta` takes from tri's records: the
/// register allocation (32 per thread), the preloaded r48-r63 and every
/// push word in FAU order. The vertex shader's sysval words are exactly the
/// ones frame_tests.rs pushes for the board's 25.0.7 program (`VS_PUSH`:
/// scale.x, offset.x, scale.y, offset.y, offset.z; sysval 0 = scale, 1 =
/// offset), then the three promoted store offsets 4, 8, 12; the fragment
/// shader's are the four blend constants (sysval 0 of its block, Mesa's
/// first fragment slot) and the promoted 1.0h. A varying program exists
/// only with a varying (tri_varying's at byte 256, generic size 12 bytes
/// for its vec3).
#[test]
fn the_record_meets_the_frame_builder_s_meta() {
    let ((vm, v_slots), (fm, f_slots)) =
        (alone(SHC_STAGE_VERTEX, td!("tri.vert")), alone(SHC_STAGE_FRAGMENT, td!("tri.frag")));
    let (vm, fm) = (vm.meta(), fm.meta());
    assert_eq!((vm.stage, fm.stage), (ShaderStage::VERTEX, ShaderStage::FRAGMENT));
    assert_eq!(vm.register_allocation, ShaderRegisterAllocation::_32_PER_THREAD);
    assert_eq!(fm.register_allocation, ShaderRegisterAllocation::_32_PER_THREAD);
    assert_eq!((vm.preload, fm.preload), (0x3800, 0x3000));
    let s = |sysval, component| PushWord::Sysval { sysval, component };
    assert_eq!(vm.info.sysvals, [Sysval::ViewportScale, Sysval::ViewportOffset]);
    assert_eq!(
        vm.info.push,
        [
            s(0, 0),
            s(1, 0),
            s(0, 1),
            s(1, 1),
            s(1, 2),
            PushWord::Constant(4),
            PushWord::Constant(8),
            PushWord::Constant(12)
        ]
    );
    assert_eq!(fm.info.sysvals, [Sysval::BlendConstants]);
    assert_eq!(fm.info.push, [s(0, 0), s(0, 1), s(0, 2), s(0, 3), PushWord::Constant(0x3c00)]);
    assert_eq!((v_slots, f_slots), (4, 3));
    assert_eq!((vm.info.varyings, vm.info.varying_bytes, vm.secondary, fm.info.varyings), (0, 0, None, 0));
    assert_eq!(fm.info.colour_outputs, 1);

    let ((vm, _), (fm, _)) =
        (alone(SHC_STAGE_VERTEX, td!("tri_varying.vert")), alone(SHC_STAGE_FRAGMENT, td!("tri_varying.frag")));
    let (vm, fm) = (vm.meta(), fm.meta());
    assert_eq!(
        vm.secondary,
        Some(SecondaryProgram {
            offset: 256,
            preload: 0x3800,
            register_allocation: ShaderRegisterAllocation::_32_PER_THREAD
        })
    );
    assert_eq!((vm.info.varyings, vm.info.varying_bytes, fm.info.varyings), (1, 12, 1));
}

/// The varying population of the code generator's tests (vertex shaders
/// writing several varyings, each fragment shader reading every one): the
/// bytes the frame builder allocates for a vertex are the trace's "Varying
/// allocation" of Mesa 26.2.1's draw of the same program (the IDVS
/// VARY_SIZE; drawn with `drm_shim_ref.sh run`).
#[test]
fn the_varying_population_s_bytes_are_mesa_s_varying_allocation() {
    let population: [(&str, &str, &str, u32); 13] = [
        ("sel_v_color_uv", td!("sel_v_color_uv.vert"), td!("sel_v_color_uv.frag"), 24),
        (
            "sel_v_color_uv_declared_reversed",
            td!("sel_v_color_uv_declared_reversed.vert"),
            td!("sel_v_color_uv_declared_reversed.frag"),
            24,
        ),
        (
            "sel_v_color_uv_written_reversed",
            td!("sel_v_color_uv_written_reversed.vert"),
            td!("sel_v_color_uv_written_reversed.frag"),
            24,
        ),
        ("sel_v_v4v4", td!("sel_v_v4v4.vert"), td!("sel_v_v4v4.frag"), 32),
        (
            "sel_v_v4v4_written_reversed",
            td!("sel_v_v4v4_written_reversed.vert"),
            td!("sel_v_v4v4_written_reversed.frag"),
            32,
        ),
        ("sel_v_v4_float", td!("sel_v_v4_float.vert"), td!("sel_v_v4_float.frag"), 20),
        ("sel_v_v4_vec3", td!("sel_v_v4_vec3.vert"), td!("sel_v_v4_vec3.frag"), 28),
        ("sel_v_v4v4v2", td!("sel_v_v4v4v2.vert"), td!("sel_v_v4v4v2.frag"), 40),
        ("sel_v_attr_times_uniform", td!("sel_v_attr_times_uniform.vert"), td!("sel_v_attr_times_uniform.frag"), 16),
        ("sel_v_attr_plus_const", td!("sel_v_attr_plus_const.vert"), td!("sel_v_attr_plus_const.frag"), 8),
        ("sel_v_swizzle", td!("sel_v_swizzle.vert"), td!("sel_v_swizzle.frag"), 8),
        (
            "sel_v_shared_with_position",
            td!("sel_v_shared_with_position.vert"),
            td!("sel_v_shared_with_position.frag"),
            16,
        ),
        ("sel_v_attr_fma", td!("sel_v_attr_fma.vert"), td!("sel_v_attr_fma.frag"), 16),
    ];
    for (name, vs, fs, bytes) in population {
        let (vm, _) = linked(vs, fs);
        assert_eq!(vm.meta().info.varying_bytes, bytes, "{name}: VARY_SIZE");
    }
}

/// Case 19's tex pair: the vertex shader stores `Tint` and two lanes of
/// `TexCoord` and not the unread `Unused`, so a vertex's generic varyings
/// are the six stored words (pan_csf.c `generic_size_B`, the frame's
/// VARY_SIZE).
#[test]
fn case_19_s_stored_varyings_are_six_words() {
    let (vm, _) = linked(td!("vsfp16_19_tex.vert"), td!("vsfp16_19_tex.frag"));
    assert_eq!(vm.meta().info.varying_bytes, 24, "VARY_SIZE");
}

/// A fragment shader that reads none of the vertex shader's varyings: the
/// frame builder takes the record, which has no varying program (it
/// refuses varyings without one), and counts no varying.
#[test]
fn a_program_that_reads_no_varying_stores_none() {
    let (vm, _) = linked(td!("route_none_read.vert"), td!("route_none_read.frag"));
    let vm = vm.meta();
    assert_eq!((vm.info.varyings, vm.info.varying_bytes), (0, 0));
}

/// A vertex shader whose only varying is a constant (route_const_only):
/// Mesa's link moves the constant into the fragment shader, so neither
/// stage's meta counts a varying and there is no varying program. The frame
/// builder refuses a draw whose stages list varyings without a varying
/// program (`frame::INVALID_VARYINGS`), which a vertex record listing the
/// varying with no component would be.
#[test]
fn a_varying_of_constants_only_is_in_neither_stage_s_meta() {
    let (vm, fm) = linked(td!("route_const_only.vert"), td!("route_const_only.frag"));
    let (vm, fm) = (vm.meta(), fm.meta());
    assert_eq!((vm.info.varyings, vm.info.varying_bytes, vm.secondary, fm.info.varyings), (0, 0, None, 0));
}
