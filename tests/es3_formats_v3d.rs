// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D 4.2 samples the ES 3.0 storage classes (`formats-v3d`): every
//! class the GL core stores natively on the V3D (`backend::V3D_SAMPLED_TEXFMTS`)
//! is a TMU texture type and a return size as Mesa's V3D 4.2 format table
//! has it for the pipe format of the same memory layout
//! (gallium/drivers/v3d/v3dx_format_table.c, Mesa 26.2.1), and the compiler
//! reads an integer sampler's result raw.
//!
//! Pinned here:
//! * the texture shader state record of a binding of each class
//!   (`v3d::texture::state`), packed by the real `driver/src/v3d/v3d_tex.c`
//!   (built by this test, as tests/v3d_depth_storage.rs builds it), decoded
//!   from its bits (v3d_packet.xml TEXTURE_SHADER_STATE, V3D 4.2: Texture
//!   type 100..106, Swizzle R/G/B/A 108..119, sRGB bit 3); and the row of
//!   the C format table for the class (`v3d_tex_format_get`), which
//!   tools/v3d/tex_check.c compares with Mesa's own table: the Rust row, the
//!   C row and Mesa's are one;
//! * the return size: the classes of 32-bit channels (R32F, RGBA32F,
//!   RGBA32UI, RGBA32I) need the 32-bit TMU output, the GL core keys the
//!   program for it (`backend::gles_texfmt_return_32`, LodKey::ret32), and
//!   a binding read at the other output is refused by name;
//! * on the QPU interpreter (`shaderc::online::v3d::sim`, the one
//!   tests/v3d_sim_mesa.rs validates on Mesa's code): an `isampler2D` /
//!   `usampler2D` look-up of a 16-bit-output texture reads each channel's
//!   16 bits sign- or zero-extended (Mesa's nir_lower_tex_packing_16), one
//!   of a 32-bit-output texture reads the words as they are, and an RGBA32F
//!   look-up keyed 32-bit reads its floats whole.
//!
//! The filterability rule (an integer or 32-bit float texture is complete
//! only with NEAREST filters, ES 3.0 3.8.13) is the GL core's
//! (`es3_formats::Es3Format::incomplete_with`); the V3D does not filter
//! 32-bit floats either (Mesa's v3d_screen.c sets no texture_float_linear).
//!
//! `gl_rig` (below) drives the GL API over the real V3D back end, with the job
//! builder faked: RGBA16F, R16F and R32F render targets are complete and read
//! back a clear. R32F is the one of them whose colour-renderability follows
//! the build: ES 3.0 makes it a colour target only under
//! GL_EXT_color_buffer_float (4.4.4), which no back end claims
//! (docs/notes/es3-float-targets.md); the r32f row reads the clear while a
//! 1x1 R32F colour attachment is complete and holds the extension's refusal
//! once the core gates it on the unclaimed extension (plan #360). RGB565,
//! RGBA16F and R16F textures reach the TMU either way.
//!
//! tools/check.sh runs this file in the V3D_CONFIG row. Compiles to nothing
//! under report-es2 (no ES 3.0 storage class is used there).
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(
    feature = "host-test",
    feature = "gpu-v3d",
    feature = "shaderc-online",
    not(feature = "report-es2"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
// The 4.2 table these tests drive (yakogl_backend_v3d) is not in a gpu-v3d71
// build, which has the 7.1 table instead (src/v3d/backend.rs).
#![cfg(not(feature = "gpu-v3d71"))]

use core::ffi::{c_char, c_int, c_void, CStr};
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, OnceLock};

use yakogl::backend::*;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::v3d::chain::{compile_program, Prim, Target};
use yakogl::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, Texture, LANES};
use yakogl::shaderc::online::{lower, sema};
use yakogl::shaderc::{set_compile_lod_key, LodKey};
use yakogl::v3d::ffi::*;
use yakogl::v3d::state;
use yakogl::v3d::texture;

/* ---- the real layout and packers, built from driver/src/v3d/v3d_tex.c ------ */

extern "C" {
    fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// `driver/src/v3d/v3d_tex.c` and the Mesa tiling it includes, as a shared
/// object of this test's own, reached through the handle only (RTLD_LOCAL).
fn lib() -> *mut c_void {
    static L: OnceLock<usize> = OnceLock::new();
    *L.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_formats_v3d");
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let so = dir.join(format!("v3d_tex-{}.so", std::process::id()));
        let st = Command::new("cc")
            .current_dir(&root)
            .env("TMPDIR", &dir)
            .args(["-std=c11", "-O1", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror"])
            .args(["-Idriver/src/v3d", "-Idriver/src/v3d/generated"])
            .args(["-Ithird_party/mesa-26.2.1/src/broadcom", "-Ithird_party/mesa-26.2.1/src"])
            .arg("-Ithird_party/mesa-26.2.1/include")
            .args(["driver/src/v3d/v3d_tex.c", "driver/src/v3d/v3d_tiling_mesa.c", "-lm", "-o"])
            .arg(&so)
            .status()
            .expect("cc runs");
        assert!(st.success(), "driver/src/v3d/v3d_tex.c builds");
        let path = CString::new(so.to_str().expect("a utf-8 path")).unwrap();
        // SAFETY: a path of a library this test just built; RTLD_NOW.
        let h = unsafe { dlopen(path.as_ptr(), 2) };
        assert!(!h.is_null(), "the layout code loads");
        let _ = std::fs::remove_file(&so);
        h as usize
    }) as *mut c_void
}

fn sym(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    // SAFETY: a handle `lib` made and a NUL-terminated name.
    let p = unsafe { dlsym(lib(), c.as_ptr()) };
    assert!(!p.is_null(), "{name} in v3d_tex.c");
    p
}

/// The real packer: the 24 bytes of TEXTURE_SHADER_STATE, or None when it
/// refuses the record (a type no row of its table has, a field too wide).
fn pack(s: &V3dTexState) -> Option<[u8; V3D_TEX_STATE_BYTES]> {
    // SAFETY: the C function's signature (v3d_tex.h).
    let f: unsafe extern "C" fn(*mut u8, *const V3dTexState) -> bool =
        unsafe { std::mem::transmute(sym("v3d_tex_pack_state")) };
    let mut out = [0u8; V3D_TEX_STATE_BYTES];
    // SAFETY: 24 writable bytes and a live state.
    unsafe { f(out.as_mut_ptr(), s) }.then_some(out)
}

/// `struct v3d_tex_format` (v3d_tex.h).
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct CFormat {
    type_: u32,
    cpp: u32,
    swizzle: [u8; 4],
    return_size: u32,
}

/// The C table's row named `name` (`v3d_tex_format_name`), or None when the
/// table has the name but refuses it; panics on a name it does not have.
fn c_row(name: &str) -> Option<CFormat> {
    // SAFETY: the C functions' signatures (v3d_tex.h).
    let name_of: unsafe extern "C" fn(c_int) -> *const c_char =
        unsafe { std::mem::transmute(sym("v3d_tex_format_name")) };
    // SAFETY: as above.
    let get: unsafe extern "C" fn(c_int, *mut CFormat) -> bool =
        unsafe { std::mem::transmute(sym("v3d_tex_format_get")) };
    for id in 0..64 {
        // SAFETY: a static NUL-terminated name for every id.
        let n = unsafe { CStr::from_ptr(name_of(id)) }.to_str().unwrap();
        if n == "unknown" {
            break;
        }
        if n == name {
            let mut f = CFormat::default();
            // SAFETY: a live out-parameter.
            return unsafe { get(id, &mut f) }.then_some(f);
        }
    }
    panic!("v3d_tex.c has no format named {name}")
}

/// The fields of a packed record (v3d_packet.xml, Texture Shader State,
/// V3D 4.2): (Texture type, [Swizzle R, G, B, A], sRGB).
fn decode(rec: &[u8; V3D_TEX_STATE_BYTES]) -> (u32, [u8; 4], bool) {
    let mut lo = [0u8; 16];
    lo.copy_from_slice(&rec[..16]);
    let x = u128::from_le_bytes(lo);
    let field = |start: u32, size: u32| ((x >> start) & ((1u128 << size) - 1)) as u32;
    (
        field(100, 7),
        [field(108, 3) as u8, field(111, 3) as u8, field(114, 3) as u8, field(117, 3) as u8],
        field(3, 1) != 0,
    )
}

/* ---- the rows --------------------------------------------------------------- */

const XYZW: [u8; 4] = [2, 3, 4, 5];
const XYZ1: [u8; 4] = [2, 3, 4, 1];

/// (class, its name in v3d_tex.c, TEXTURE_DATA_FORMAT (v3d_packet.xml),
/// swizzle (v3d_translate_pipe_swizzle of Mesa's), bytes a texel, return
/// size 32). Mesa's rows, v3dx_format_table.c (Mesa 26.2.1):
type Row = (u8, &'static str, u32, [u8; 4], u32, bool);
const ROWS: [Row; 17] = [
    (GLES_TEXFMT_RGBA8, "RGBA8", 4, XYZW, 4, false), /* :65 R8G8B8A8_UNORM */
    (GLES_TEXFMT_RGB565, "RGB565", 6, XYZ1, 2, false), /* :81 B5G6R5_UNORM */
    (GLES_TEXFMT_R16F, "R16F", 16, [2, 0, 0, 1], 2, false), /* :90 R16_FLOAT */
    (GLES_TEXFMT_R32F, "R32F", 29, [2, 0, 0, 1], 4, true), /* :91 R32_FLOAT */
    (GLES_TEXFMT_RGBA16F, "RGBA16F", 18, XYZW, 8, false), /* :100 R16G16B16A16_FLOAT */
    (GLES_TEXFMT_RGBA32F, "RGBA32F", 31, XYZW, 16, true), /* :101 R32G32B32A32_FLOAT */
    (GLES_TEXFMT_R11G11B10F, "R11G11B10F", 19, XYZ1, 4, false), /* :146 R11G11B10_FLOAT */
    (GLES_TEXFMT_RGB9E5, "RGB9E5", 20, XYZ1, 4, false), /* :147 R9G9B9E5_FLOAT */
    (GLES_TEXFMT_RGB10A2, "RGB10A2", 9, XYZW, 4, false), /* :71 R10G10B10A2_UNORM */
    (GLES_TEXFMT_RGB10A2UI, "RGB10A2UI", 114, XYZW, 4, false), /* :75 R10G10B10A2_UINT */
    (GLES_TEXFMT_RGBA8_SNORM, "RGBA8_SNORM", 5, XYZW, 4, false), /* :69 R8G8B8A8_SNORM */
    (GLES_TEXFMT_RGBA8UI, "RGBA8UI", 101, XYZW, 4, false), /* :123 R8G8B8A8_UINT */
    (GLES_TEXFMT_RGBA8I, "RGBA8I", 100, XYZW, 4, false), /* :122 R8G8B8A8_SINT */
    (GLES_TEXFMT_RGBA16UI, "RGBA16UI", 107, XYZW, 8, false), /* :130 R16G16B16A16_UINT */
    (GLES_TEXFMT_RGBA16I, "RGBA16I", 106, XYZW, 8, false), /* :129 R16G16B16A16_SINT */
    (GLES_TEXFMT_RGBA32UI, "RGBA32UI", 113, XYZW, 16, true), /* :137 R32G32B32A32_UINT */
    (GLES_TEXFMT_RGBA32I, "RGBA32I", 112, XYZW, 16, true), /* :136 R32G32B32A32_SINT */
];

fn bind(format: u8, w: u32, h: u32) -> GlesTextureBind {
    GlesTextureBind {
        width: w,
        height: h,
        stride_texels: (w + 1) & !1,
        layers: 1,
        mip_levels: 1,
        format,
        /* the compare off, as the GL core binds every texture without
         * GL_COMPARE_REF_TO_TEXTURE (ZERO's 0 is NEVER with the compare on,
         * which makes a depth binding's R32F class the TMU's DEPTH_COMP32F:
         * tests/es3_shadow_type_v3d.rs) */
        compare_op: 16,
        ..GlesTextureBind::ZERO
    }
}

/// Every class of the mask is a row above, and the rows are the mask: what
/// the GL core stores natively on the V3D, its TMU samples. The four ETC2
/// block classes are in the mask (tests/es3_etc2_v3d.rs); the punch-through
/// class no GL name uses is refused by name. The one- and two-byte classes
/// (L8, A8, LA8, and R8 and RG8 since issue #29198) are TMU R8 / RG8 with a
/// swizzle each, pinned against Mesa's rows in src/v3d/texture.rs
/// (`each_format_samples_as_mesas_row`).
#[test]
fn the_sampled_mask_is_the_rows() {
    let rows = ROWS.iter().fold(0u64, |m, r| m | gles_texfmt_bit(r.0));
    let narrow = [
        GLES_TEXFMT_L8,
        GLES_TEXFMT_A8,
        GLES_TEXFMT_LA8,
        GLES_TEXFMT_R8,
        GLES_TEXFMT_RG8,
        GLES_TEXFMT_SRGB8_A8,
        GLES_TEXFMT_ETC2_RGB,
        GLES_TEXFMT_ETC2_RGBA,
        GLES_TEXFMT_ETC2_SRGB_RGB,
        GLES_TEXFMT_ETC2_SRGB_RGBA,
    ]
    .iter()
    .fold(0u64, |m, &f| m | gles_texfmt_bit(f));
    assert_eq!(
        V3D_SAMPLED_TEXFMTS,
        rows | narrow,
        "the mask is the rows, the one- and two-byte classes and the ETC2 blocks"
    );
    let b = bind(GLES_TEXFMT_ETC2_RGB_PT, 4, 4);
    let r = texture::refusal_for(&b, false).expect("refused");
    assert!(r.contains("does not sample"), "{r}");
}

/// Each class: the Rust row (`tmu_format`, `return_32`, `texel_bytes`) is
/// the C table's row (v3d_tex.c, which tex_check compares with Mesa's) and
/// Mesa's (ROWS); the binding lays out at its own size and is sampled only
/// at its own TMU output width.
#[test]
fn each_class_is_mesas_row_in_rust_and_in_c() {
    for (f, name, type_, swizzle, bytes, ret32) in ROWS {
        let b = bind(f, 8, 4);
        assert_eq!(texture::tmu_format(&b), (type_, swizzle), "{name}");
        assert_eq!((texture::texel_bytes(&b), texture::return_32(&b)), (bytes, ret32), "{name}");
        assert_eq!(gles_texfmt_return_32(f), ret32, "{name}: the GL core's key bit");
        let c = c_row(name).unwrap_or_else(|| panic!("v3d_tex.c refuses {name}"));
        assert_eq!(
            c,
            CFormat { type_, cpp: bytes, swizzle, return_size: if ret32 { 32 } else { 16 } },
            "{name}: v3d_tex.c's row"
        );
        assert_eq!(texture::refusal_for(&b, ret32), None, "{name}");
        let other = texture::refusal_for(&b, !ret32).expect("the other output width is refused");
        assert!(other.contains("look-up compiled for the"), "{name}: {other}");
        assert_eq!(texture::layout(&b).expect("lays out").cpp, bytes, "{name}: laid out at its own size");
    }
}

/// The texture shader state record of a binding of each class, packed by
/// v3d_tex.c's packer (Mesa's V3D42 TEXTURE_SHADER_STATE packer): its type
/// and swizzle fields are the row's, the sRGB bit is set for the sRGB class
/// only, and it packs at all (the packer refuses a type no row has).
#[test]
fn each_classs_record_carries_its_type_and_swizzle() {
    let mut rows: Vec<(u8, u32, [u8; 4], bool)> = ROWS.iter().map(|r| (r.0, r.2, r.3, false)).collect();
    rows.push((GLES_TEXFMT_SRGB8_A8, 4, XYZW, true));
    for (f, type_, swizzle, srgb) in rows {
        for (w, h) in [(4, 4), (64, 32), (13, 7)] {
            let b = bind(f, w, h);
            let l = texture::layout(&b).expect("lays out");
            let st = texture::state(&b, &l, 0x0010_0000);
            let rec = pack(&st).unwrap_or_else(|| panic!("format {f} {w}x{h}: the packer refused {st:?}"));
            assert_eq!(decode(&rec), (type_, swizzle, srgb), "format {f} {w}x{h}");
        }
    }
    /* the packer refuses a type no row of its table has (R8 SNORM, 1) */
    let b = bind(GLES_TEXFMT_RGBA8, 4, 4);
    let l = texture::layout(&b).unwrap();
    assert!(pack(&V3dTexState { type_: 1, ..texture::state(&b, &l, 0x0010_0000) }).is_none());
}

/// A depth texture's R32F binding keeps its two swizzles (ES 3.0 red, ES 2.0
/// luminance) at the 32-bit output, as before this item (with the compare
/// off; a shadow binding is DEPTH_COMP32F, tests/es3_shadow_type_v3d.rs).
#[test]
fn the_depth_binding_is_unchanged() {
    let es3 = bind(GLES_TEXFMT_R32F, 4, 4);
    let es2 = GlesTextureBind { depth_luminance: 1, ..es3 };
    assert_eq!(texture::tmu_format(&es3), (29, [2, 0, 0, 1]));
    assert_eq!(texture::tmu_format(&es2), (29, [2, 2, 2, 1]));
}

/* ---- 2D arrays and 3D textures on the real layout (v3d-tex-3d-array) ------- */

/* The layered images of docs/notes/v3d-tex-layout-es3.md, as `v3d::texture`
 * places them over the real C's levels: the numbers are derived by hand from
 * Mesa's v3d_setup_slices (gallium/drivers/v3d/v3d_resource.c, Mesa 26.2.1;
 * the same numbers tools/v3d/tex_check.c pins on the C), and the Rust
 * placing (`layout`, `image_offset`, `state`) is compared with the C's own
 * 3D arm (v3d_tex_layout_3d, v3d_tex_slice_offset, v3d_tex_level_depth,
 * v3d_tex_state_from_layout_3d), which the backend does not link. Both are
 * still refused by name for sampling; this pins what the look-up items will
 * build on. */

/// A 2D array of RGBA8, `layers` layers and `levels` levels.
fn array(w: u32, h: u32, layers: u32, levels: u32) -> GlesTextureBind {
    GlesTextureBind {
        type_: GLES_TEXTYPE_2D_ARRAY,
        layers: layers as u16,
        mip_levels: levels as u8,
        mip_filter: u8::from(levels > 1),
        ..bind(GLES_TEXFMT_RGBA8, w, h)
    }
}

/// A 3D texture of RGBA8, `depth` deep (`layers`, src/core/backend.rs), `levels`
/// levels.
fn vol(w: u32, h: u32, depth: u32, levels: u32) -> GlesTextureBind {
    GlesTextureBind { type_: GLES_TEXTYPE_3D, ..array(w, h, depth, levels) }
}

/// The C's v3d_tex_layout_3d.
fn c_layout_3d(w: u32, h: u32, depth: u32, levels: u32, cpp: u32) -> Option<V3dTexLayout> {
    // SAFETY: the C function's signature (v3d_tex.h).
    let f: unsafe extern "C" fn(u32, u32, u32, u32, u32, *mut V3dTexLayout) -> bool =
        unsafe { std::mem::transmute(sym("v3d_tex_layout_3d")) };
    let mut l = V3dTexLayout::default();
    // SAFETY: a live out-parameter.
    unsafe { f(w, h, depth, levels, cpp, &mut l) }.then_some(l)
}

/// The C's v3d_tex_slice_offset.
fn c_slice_offset(l: &V3dTexLayout, level: u32, slice: u32, depth: u32) -> Option<u32> {
    // SAFETY: the C function's signature (v3d_tex.h).
    let f: unsafe extern "C" fn(*const V3dTexLayout, u32, u32, u32, *mut u32) -> bool =
        unsafe { std::mem::transmute(sym("v3d_tex_slice_offset")) };
    let mut out = 0u32;
    // SAFETY: a live layout and out-parameter.
    unsafe { f(l, level, slice, depth, &mut out) }.then_some(out)
}

/// The C's v3d_tex_layer_offset.
fn c_layer_offset(l: &V3dTexLayout, level: u32, layer: u32, layers: u32) -> Option<u32> {
    // SAFETY: the C function's signature (v3d_tex.h).
    let f: unsafe extern "C" fn(*const V3dTexLayout, u32, u32, u32, *mut u32) -> bool =
        unsafe { std::mem::transmute(sym("v3d_tex_layer_offset")) };
    let mut out = 0u32;
    // SAFETY: a live layout and out-parameter.
    unsafe { f(l, level, layer, layers, &mut out) }.then_some(out)
}

/// The C's v3d_tex_level_depth.
fn c_level_depth(depth: u32, level: u32) -> u32 {
    // SAFETY: the C function's signature (v3d_tex.h).
    let f: unsafe extern "C" fn(u32, u32) -> u32 = unsafe { std::mem::transmute(sym("v3d_tex_level_depth")) };
    // SAFETY: two integers.
    unsafe { f(depth, level) }
}

/// The C's v3d_tex_load_box: the w x h box of `level` at (0, 0), read out of
/// the tiled level that starts (with its slice offset) at `image`, into rows
/// `stride` bytes apart.
fn c_load_level(image: &[u8], l: &V3dTexLayout, level: u32, w: u32, h: u32, stride: u32) -> Vec<u8> {
    // SAFETY: the C function's signature (v3d_tex.h).
    let f: unsafe extern "C" fn(*const u8, *const V3dTexLayout, u32, u32, u32, u32, u32, *mut u8, u32) -> bool =
        unsafe { std::mem::transmute(sym("v3d_tex_load_box")) };
    let mut out = vec![0u8; (stride * h) as usize];
    // SAFETY: the image holds the level (the caller offset it to the slice)
    // and `out` holds h rows of `stride`.
    assert!(unsafe { f(image.as_ptr(), l, level, 0, 0, w, h, out.as_mut_ptr(), stride) }, "load_box");
    out
}

/// The dimension fields of a packed record (v3d_packet.xml, Texture Shader
/// State, V3D 4.2): (Array Stride (64-byte aligned) bits 32..57, Image
/// Width 58..71, Image Height 72..85, Image Depth 86..99).
fn decode_dims(rec: &[u8; V3D_TEX_STATE_BYTES]) -> (u32, u32, u32, u32) {
    let mut lo = [0u8; 16];
    lo.copy_from_slice(&rec[..16]);
    let x = u128::from_le_bytes(lo);
    let field = |start: u32, size: u32| ((x >> start) & ((1u128 << size) - 1)) as u32;
    (field(32, 26), field(58, 14), field(72, 14), field(86, 14))
}

/// A 2D array is Mesa's cube path with its layer count (v3d_resource.c:
/// 757-764, :778-779). 64x32 x7 RGBA8 (utile 4x4, UIF block 8x8), smallest
/// level first: 1x1 LT 64 B, 2x1 LT 64, 4x2 LT 64, 8x4 LT 32x4 = 128, 16x8
/// UB2 64x8 = 512, 32x16 UIF 128x16 = 2048 (2 UB rows: no pad, no XOR; 32
/// wide: no page alignment), 64x32 UIF 256x32 = 8192 (4 rows): offsets 0,
/// 64, 128, 192, 320, 832, 2880, 11072 in all; level 0 to a page shifts
/// every offset by 1216 (:749-755): 1216, 1280, 1344, 1408, 1536, 2048,
/// 4096, 12288 bytes. The tree stride is align(4096 + 8192, 64) = 12288
/// (:762-763); 4 layers are 12288 + 3 * 12288 = 49152 (:764); level 2 of
/// layer 3 is at 1536 + 3 * 12288 = 38400 (:778-779). The record: Image
/// Depth 4 (v3dx_state.c:937-938), Array Stride 12288 / 64 = 192 (:961),
/// the base level 0 of layer 0 (:957-960), max level 6.
#[test]
fn a_2d_array_is_mesas_layout_with_the_layer_count() {
    let b = array(64, 32, 4, 7);
    let l = texture::layout(&b).expect("lays out");
    let offsets: [u32; 7] = core::array::from_fn(|i| l.slices[i].offset);
    assert_eq!(offsets, [4096, 2048, 1536, 1408, 1344, 1280, 1216]);
    assert_eq!(l.size, 12288);
    assert_eq!(texture::image_bytes(&b, &l), Some(49152));
    assert_eq!(texture::image_offset(&b, &l, 2, 3), Some(38400));
    for level in 0..7 {
        for f in 0..5 {
            assert_eq!(
                texture::image_offset(&b, &l, level, f),
                c_layer_offset(&l, level, f, 4),
                "level {level} layer {f}"
            );
        }
    }
    assert_eq!(texture::image_offset(&b, &l, 0, 4), None);
    let st = texture::state(&b, &l, 0x0010_0000);
    assert_eq!((st.base, st.depth, st.max_level, st.array_stride_64), (0x0010_0000 + 4096, 4, 6, 192));
    let rec = pack(&st).expect("packs");
    assert_eq!(decode_dims(&rec), (192, 64, 32, 4));
    assert_eq!(decode(&rec), (4, XYZW, false));
    /* the non-power-of-two 13x7 x3 (level 0 UB2 64x8 = 512 at 4096, level
     * 1 LT 32x4 = 128 at 3968, level 2 LT 64 at 3904; 4608) with 3 layers:
     * the tree stride align(4608, 64) = 4608, 13824 bytes, level 1 of layer
     * 2 at 3968 + 2 * 4608 = 13184; Array Stride 72 */
    let b = array(13, 7, 3, 3);
    let l = texture::layout(&b).expect("lays out");
    assert_eq!((l.slices[0].offset, l.slices[1].offset, l.slices[2].offset, l.size), (4096, 3968, 3904, 4608));
    assert_eq!(texture::image_bytes(&b, &l), Some(13824));
    assert_eq!(texture::image_offset(&b, &l, 1, 2), Some(13184));
    let st = texture::state(&b, &l, 0x0010_0000);
    assert_eq!((st.depth, st.array_stride_64), (3, 72));
    assert_eq!(decode_dims(&pack(&st).expect("packs")), (72, 13, 7, 3));
}

/// A 3D texture is Mesa's per-level stack (v3d_resource.c:609-611, :636-639,
/// :722, :729-734, :749-755, :765-767): the Rust placing over the C's
/// one-slice levels equals the C's own v3d_tex_layout_3d, struct for struct,
/// and `image_offset` equals v3d_tex_slice_offset for every slice Mesa
/// allocates. By hand:
/// * 32x32x8 x6: pot_depth = 2 * next_pow2(4) = 8, so 8, 4, 2, 1, 1, 1
///   slices. Smallest first: 1x1 LT 64 x1, 2x2 LT 64 x1, 4x4 LT 64 x1, 8x8
///   UB1 32x8 = 256 x2 = 512, 16x16 UB2 64x16 = 1024 x4 = 4096, 32x32 UIF
///   128x32 = 4096 x8 = 32768: offsets 0, 64, 128, 192, 704, 4800, 37568 in
///   all; +3392 to put level 0 at 8192: 3392, 3456, 3520, 3584, 4096, 8192,
///   40960 bytes.
/// * 13x7x6 x4 (non-power-of-two): pot_depth = 2 * next_pow2(3) = 8, so 6,
///   4, 2, 1 slices (GL fills 6, 3, 1, 1). 2x1 LT 64 x1, 4x2 LT 64 x2 =
///   128, 6x3 LT 32x4 = 128 x4 = 512, 13x7 UB2 64x8 = 512 x6 = 3072:
///   offsets 0, 64, 192, 704, 3776 in all; +3392: 3392, 3456, 3584, 4096,
///   7168 bytes.
/// * 4x4x16 x5 (the depth outlasts the sides): 16, 8, 4, 2, 1 slices of
///   LT 64 B levels (4x4, 2x2, then 1x1): totals 1024, 512, 256, 128, 64:
///   offsets 960, 448, 192, 64, 0; +3136: 4096, 3584, 3328, 3200, 3136,
///   5120 bytes.
/// * 80x656x3 x2: level 1 (40x328, UIF 256x328 = 83968, 64 wide and 328
///   rows: the page rule) holds 1 slice (pot_depth 2 * next_pow2(1) = 2)
///   and its TOTAL is rounded to 86016 (:729-734); level 0 (UIF 384x656 =
///   251904) holds 3: 755712 at 86016, 841728 bytes (86016 is 21 pages).
#[test]
fn a_3d_texture_is_mesas_stack_in_rust_and_in_c() {
    for depth in 1..=20 {
        for level in 0..8 {
            assert_eq!(texture::level_depth(depth, level), c_level_depth(depth, level), "depth {depth} level {level}");
        }
    }
    /// (width, height, depth, levels, the offsets of levels 0.., the size).
    type Stack = (u32, u32, u32, u32, &'static [u32], u32);
    let cases: [Stack; 4] = [
        (32, 32, 8, 6, &[8192, 4096, 3584, 3520, 3456, 3392], 40960),
        (13, 7, 6, 4, &[4096, 3584, 3456, 3392], 7168),
        (4, 4, 16, 5, &[4096, 3584, 3328, 3200, 3136], 5120),
        (80, 656, 3, 2, &[86016, 0], 841728),
    ];
    for (w, h, depth, levels, offsets, size) in cases {
        let b = vol(w, h, depth, levels);
        let l = texture::layout(&b).expect("lays out");
        let c = c_layout_3d(w, h, depth, levels, 4).expect("the C lays out");
        assert_eq!(l, c, "{w}x{h}x{depth} x{levels}: the Rust stack is the C's");
        let got: Vec<u32> = (0..levels as usize).map(|i| l.slices[i].offset).collect();
        assert_eq!(got, offsets, "{w}x{h}x{depth} x{levels}");
        assert_eq!((l.size, texture::image_bytes(&b, &l)), (size, Some(size)), "{w}x{h}x{depth} x{levels}");
        for level in 0..levels {
            let n = texture::level_depth(depth, level);
            for k in 0..n + 1 {
                assert_eq!(
                    texture::image_offset(&b, &l, level, k),
                    c_slice_offset(&l, level, k, depth),
                    "{w}x{h}x{depth} level {level} slice {k}"
                );
            }
            assert_eq!(texture::image_offset(&b, &l, level, n), None);
            assert_eq!(
                texture::image_offset(&b, &l, level, 0),
                Some(l.slices[level as usize].offset),
                "slice 0 is the level"
            );
        }
        assert_eq!(texture::image_offset(&b, &l, levels, 0), None);
    }
    /* 32x32x8: level 0 slice 7 at 8192 + 7 * 4096 (:776-777), level 1 slice
     * 3 at 4096 + 3 * 1024, level 2 slice 1 at 3584 + 256 */
    let b = vol(32, 32, 8, 6);
    let l = texture::layout(&b).unwrap();
    assert_eq!(texture::image_offset(&b, &l, 0, 7), Some(36864));
    assert_eq!(texture::image_offset(&b, &l, 1, 3), Some(7168));
    assert_eq!(texture::image_offset(&b, &l, 2, 1), Some(3840));
    /* a depth of 1 is the 2D layout */
    let one = vol(32, 32, 1, 6);
    let flat = GlesTextureBind { mip_levels: 6, mip_filter: 1, ..bind(GLES_TEXFMT_RGBA8, 32, 32) };
    assert_eq!(texture::layout(&one), texture::layout(&flat));
}

/// The 3D record: Image Depth the level 0 depth (v3dx_state.c:935-936) and
/// Array Stride level 0's slice size / 64 (v3d_resource.c:765-766, "the
/// stride between slices of miplevel 0"; v3dx_state.c:961), 4096 / 64 = 64
/// for 32x32x8, where the array rule on the same stack would give (8192 +
/// 4096) / 64 = 192 (tex_check's control); the Rust record equals the C's
/// v3d_tex_state_from_layout_3d.
#[test]
fn a_3d_records_array_stride_is_level_0s_slice_size() {
    let b = vol(32, 32, 8, 6);
    let l = texture::layout(&b).unwrap();
    let st = texture::state(&b, &l, 0x0010_0000);
    assert_eq!((st.base, st.width, st.height, st.depth), (0x0010_0000 + 8192, 32, 32, 8));
    assert_eq!((st.base_level, st.max_level, st.array_stride_64), (0, 5, 64));
    let rec = pack(&st).expect("packs");
    assert_eq!(decode_dims(&rec), (64, 32, 32, 8));
    assert_eq!(decode(&rec), (4, XYZW, false));
    // SAFETY: the C function's signature (v3d_tex.h).
    let from_3d: unsafe extern "C" fn(*mut V3dTexState, *const V3dTexLayout) =
        unsafe { std::mem::transmute(sym("v3d_tex_state_from_layout_3d")) };
    let mut c = V3dTexState {
        base: st.base,
        width: 32,
        height: 32,
        depth: 8,
        max_level: 5,
        type_: st.type_,
        swizzle: st.swizzle,
        ..V3dTexState::default()
    };
    // SAFETY: live values of the mirrored types.
    unsafe { from_3d(&mut c, &l) };
    assert_eq!(c, st, "the C's 3D record");
    /* the same texture as a 2D array of 8 layers has the tree stride: its
     * one-layer tree puts level 0 (4096 B) at 4096, so align(4096 + 4096,
     * 64) / 64 = 128 */
    let a = array(32, 32, 8, 6);
    let la = texture::layout(&a).unwrap();
    let sa = texture::state(&a, &la, 0x0010_0000);
    assert_eq!((la.slices[0].offset, sa.depth, sa.array_stride_64), (4096, 8, 128));
    assert_eq!(decode_dims(&pack(&sa).expect("packs")), (128, 32, 32, 8));
    /* 13x7x6: 512 / 64 = 8; 4x4x16: 64 / 64 = 1 */
    for (w, h, d, lv, stride64) in [(13, 7, 6, 4, 8), (4, 4, 16, 5, 1), (80, 656, 3, 2, 251904 / 64)] {
        let b = vol(w, h, d, lv);
        let l = texture::layout(&b).unwrap();
        let st = texture::state(&b, &l, 0x0010_0000);
        assert_eq!((st.depth, st.array_stride_64), (d, stride64), "{w}x{h}x{d}");
        assert_eq!(decode_dims(&pack(&st).expect("packs")), (stride64, w, h, d), "{w}x{h}x{d}");
    }
}

/// `tile` on the real C puts every slice GL fills where Mesa's
/// v3d_layer_offset reads it: 13x7x6 x4 tiled from a GL-core-shaped source
/// (`gl_level_layered`: 6 slots a level, slot k of level L the k-th
/// `rows x pitch` block), then each slice read back through the C's
/// v3d_load_tiled_image at `image_offset` equals the slot it came from; the
/// padding slices and the bytes outside every slice keep their fill. The
/// same for the 13x7 x3 array of 3 layers at the tree stride.
#[test]
fn tile_places_every_slice_and_layer_where_mesa_reads_it() {
    for (b, slots) in [(vol(13, 7, 6, 4), 6u32), (array(13, 7, 3, 3), 3)] {
        let l = texture::layout(&b).unwrap();
        let n = texture::gl_bytes(&b) as usize;
        let src: Vec<u8> = (0..n).map(|i| (i as u32).wrapping_mul(2654435761).to_le_bytes()[1]).collect();
        let bytes = texture::image_bytes(&b, &l).unwrap() as usize;
        let mut image = vec![0x5au8; bytes];
        // SAFETY: the image is image_bytes long and the source gl_bytes.
        unsafe { texture::tile(&b, &l, image.as_mut_ptr(), src.as_ptr()) };
        let mut written = vec![false; bytes];
        for level in 0..l.levels {
            let (off, pitch, rows) = texture::gl_level_layered(13, 7, slots, 4, level);
            let (lw, lh) = ((13 >> level).max(1), (7 >> level).max(1));
            let filled = if b.type_ == GLES_TEXTYPE_3D { (slots >> level).max(1) } else { slots };
            for k in 0..filled {
                let at = texture::image_offset(&b, &l, level, k).unwrap() as usize;
                let s = l.slices[level as usize];
                /* the level's slice: v3d_tex_load_box reads at the level's
                 * offset from the pointer it is given */
                let base = at - s.offset as usize;
                let back = c_load_level(&image[base..], &l, level, lw, lh, pitch * 4);
                let slot = (off + k * rows * pitch * 4) as usize;
                for y in 0..lh as usize {
                    let (row, want) = (y * pitch as usize * 4, slot + y * pitch as usize * 4);
                    assert_eq!(
                        &back[row..row + lw as usize * 4],
                        &src[want..want + lw as usize * 4],
                        "level {level} slice {k} row {y}"
                    );
                }
                for w in &mut written[at..at + s.size as usize] {
                    *w = true;
                }
            }
        }
        let outside = image.iter().zip(&written).filter(|(_, &w)| !w).all(|(&x, _)| x == 0x5a);
        assert!(outside, "nothing outside the filled slices is written");
        assert!(written.iter().filter(|&&w| w).count() < bytes, "and there is an outside");
    }
}

/* ---- the compiler on the interpreter ----------------------------------------- */

/// One compile or GL call at a time in this file. The compile's look-up key
/// (`set_compile_lod_key`) is one process global, as the GL and its compiler
/// are one per process (single-threaded by contract, src/gl/context.rs): a
/// compile here and a GL call of `gl_rig` (which compiles at glLinkProgram
/// and at draw time, under its own key) on two test threads would each
/// compile under the other's key. `run` and `gl_rig::rig` both hold it.
static COMPILING: Mutex<()> = Mutex::new(());

const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";

/// What the fragment shader `fs` (one look-up of texture unit 0 at (0.25,
/// 0.25), a NEAREST 2x2 texture whose texel (0, 0) is `texel`) wrote to the
/// TLB for lane 0, compiled with `ret32` as the binding's key bit, and the
/// P0/P1 words of its stream. `integer`: the texture is of an integer type.
/// The coordinate is a constant, so the look-up is uniform and P1's
/// per-pixel mask enable (bit 2) is clear, as Mesa's (no_add_divergence of
/// nir_opt_load_skip_helpers; prepare.rs `skip_helpers`).
fn run(fs: &str, ret32: bool, texel: [f32; 4], integer: bool) -> (Vec<u32>, Vec<(u32, u32)>) {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    let old = set_compile_lod_key(LodKey { ret32: u32::from(ret32), ..LodKey::NONE });
    struct Restore(LodKey);
    impl Drop for Restore {
        fn drop(&mut self) {
            set_compile_lod_key(self.0);
        }
    }
    let _restore = Restore(old);
    let mut mem = vec![0u8; 16 << 20];
    let a = Arena::new(&mut mem);
    let vs = a.alloc_str(VS).expect("arena");
    let fs = a.alloc_str(fs).expect("arena");
    let v = lower::compile_to_ir(&a, sema::Stage::Vertex, vs).map_err(|e| e.msg.to_string()).expect("the VS lowers");
    let f = lower::compile_to_ir(&a, sema::Stage::Fragment, fs).map_err(|e| e.msg.to_string()).expect("the FS lowers");
    let p = compile_program(&v.module, &f.module, Prim::Triangles, Target { vpm_size: 65536 }, &a)
        .unwrap_or_else(|e| panic!("the program compiles: {e:?}"));
    let cfg: Vec<(u32, u32)> =
        p.fs.code.uniforms.iter().filter(|u| matches!(u.contents, 40 | 41)).map(|u| (u.contents, u.data)).collect();
    let uniforms: Vec<u32> =
        p.fs.code
            .uniforms
            .iter()
            .map(|u| match u.contents {
                0 | 40 | 41 => u.data,
                c => panic!("uniform contents {c} not modelled by this test"),
            })
            .collect();
    let inputs = FsInputs {
        w: [1.0f32.to_bits(); LANES],
        w_centroid: [1.0f32.to_bits(); LANES],
        z: [0; LANES],
        x: [0; LANES],
        y: [0; LANES],
        back_facing: [false; LANES],
        varyings: Vec::new(),
    };
    let other = [7.0f32, 7.0, 7.0, 7.0];
    let tex = Texture::flat(2, 2, vec![texel, other, other, other]);
    let env =
        Env { threads: p.fs.threads, textures: vec![tex], integer_textures: u32::from(integer), ..Env::default() };
    let o = sim::run(p.fs.code.words, &uniforms, &Inputs::Fragment(Box::new(inputs)), &env)
        .unwrap_or_else(|e| panic!("the fragment program runs: {e}"));
    (o.tlb.iter().map(|w| w.value[0].expect("a defined colour word")).collect(), cfg)
}

const ISAMPLER: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
    uniform highp isampler2D s;\nout ivec4 o;\nvoid main() { o = texture(s, vec2(0.25, 0.25)); }\n";
const USAMPLER: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
    uniform highp usampler2D s;\nout uvec4 o;\nvoid main() { o = texture(s, vec2(0.25, 0.25)); }\n";

/// RGBA8I / RGBA16I at the 16-bit output: two channels a word, each read
/// back sign-extended from its 16 bits; the TLB gets the four integers as
/// 32-bit words (the integer output). Two result words, P1 without the
/// 32-bit bit. Revert check: with the f16 unpack of a float sampler the
/// words are float bits, and with a zero extension -5 reads 65531.
#[test]
fn an_isampler_reads_16_bit_channels_sign_extended() {
    let texel = [-5.0, 7.0, -32768.0, 32767.0];
    let (tlb, cfg) = run(ISAMPLER, false, texel, true);
    assert_eq!(cfg, [(40, 0x3), (41, 0x0)], "two words, 16-bit output");
    assert_eq!(tlb, [-5i32 as u32, 7, -32768i32 as u32, 32767]);
}

/// RGBA8UI / RGBA16UI / RGB10A2UI at the 16-bit output: zero-extended.
#[test]
fn a_usampler_reads_16_bit_channels_zero_extended() {
    let texel = [65535.0, 0.0, 1.0, 1023.0];
    let (tlb, cfg) = run(USAMPLER, false, texel, true);
    assert_eq!(cfg, [(40, 0x3), (41, 0x0)]);
    assert_eq!(tlb, [65535, 0, 1, 1023]);
}

/// RGBA32I / RGBA32UI, keyed for the 32-bit output (the GL core sets the
/// key bit from `gles_texfmt_return_32`): four words, P1's "Output Type
/// 32-bit", and each channel its word as it is.
#[test]
fn a_32_bit_integer_texture_reads_its_words_whole() {
    let (tlb, cfg) = run(ISAMPLER, true, [-2.0, 2_000_000.0, -70000.0, 1.0], true);
    assert_eq!(cfg, [(40, 0xf), (41, 0x1)], "four words, 32-bit output");
    assert_eq!(tlb, [-2i32 as u32, 2_000_000, -70000i32 as u32, 1]);
    let (tlb, _) = run(USAMPLER, true, [3_000_000_000.0, 70000.0, 0.0, 1.0], true);
    assert_eq!(tlb, [3_000_000_000, 70000, 0, 1]);
}

/// RGBA32F keyed 32-bit: the channels are the words, the TLB's f16 output
/// packs them as any float colour; at the 16-bit output (RGBA16F) the same
/// shader reads f16 halves, as before.
#[test]
fn an_rgba32f_texture_reads_32_bit_floats() {
    const FS: &str = "#version 300 es\nprecision highp float;\nuniform highp sampler2D s;\nout vec4 o;\n\
        void main() { o = texture(s, vec2(0.25, 0.25)); }\n";
    let texel = [1.5, -2.0, 1024.0, 0.25];
    let h = |x: f32| u32::from(sim::f32_to_half(x));
    let want = [h(1.5) | h(-2.0) << 16, h(1024.0) | h(0.25) << 16];
    let (tlb32, cfg32) = run(FS, true, texel, false);
    assert_eq!(cfg32, [(40, 0xf), (41, 0x1)]);
    assert_eq!(tlb32, want);
    let (tlb16, cfg16) = run(FS, false, texel, false);
    assert_eq!(cfg16, [(40, 0x3), (41, 0x0)]);
    assert_eq!(tlb16, want);
}

/* ---- the GL API over the V3D back end ---------------------------------------
 * The real back end (`yakogl_backend_v3d`) behind the GL core, the job
 * builder (v3d_job.c) stood in for by fakes, as tests/depth_resolve_v3d.rs
 * does, and a "GPU" that stores a typed clear into the raster target. */

mod gl_rig {
    #![allow(clippy::too_many_arguments)]
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{MutexGuard, Once};
    use yakogl::gl::consts::*;
    use yakogl::gl::context::{self, GlContext};
    use yakogl::gl::draw::glDrawArrays;
    use yakogl::gl::framebuffer::*;
    use yakogl::gl::program::*;
    use yakogl::gl::shader::*;
    use yakogl::gl::state::*;
    use yakogl::gl::texture::*;
    use yakogl::gl::types::*;
    use yakogl::gl::vertex::*;
    use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
    use yakogl::v3d::backend::*;
    use yakogl::v3d::kick::V3dKick;

    /// The trampolines: the library's `extern "C"` texture functions
    /// (src/v3d/ffi.rs), each handed to the real C. `v3d_tex_pack_state` also
    /// records the state it packed, by the record's address, for the checks.
    macro_rules! trampoline {
    ($name:ident ( $($arg:ident : $ty:ty),* ) $(-> $ret:ty)?) => {
        #[no_mangle]
        unsafe extern "C" fn $name($($arg: $ty),*) $(-> $ret)? {
            // SAFETY: the C function's own signature, as src/v3d/ffi.rs declares it.
            let f: unsafe extern "C" fn($($ty),*) $(-> $ret)? =
                unsafe { std::mem::transmute(sym(stringify!($name))) };
            // SAFETY: the library's call, passed on.
            unsafe { f($($arg),*) }
        }
    };
}

    /* The signatures are src/v3d/ffi.rs's. Kept as written: a macro call wider
     * than the width is wrapped by some rustfmt releases and left by others, so
     * the gate's `cargo fmt --check` must not depend on the host's release. */
    #[rustfmt::skip]
mod trampolines {
    use super::*;

    trampoline!(v3d_tex_layout(width: u32, height: u32, levels: u32, cpp: u32, l: *mut V3dTexLayout) -> bool);
    trampoline!(v3d_tex_layout_msaa(width: u32, height: u32, cpp: u32, l: *mut V3dTexLayout) -> bool);
    trampoline!(v3d_tex_store_level(image: *mut u8, l: *const V3dTexLayout, level: u32, src: *const u8, stride: u32));
    trampoline!(v3d_tex_tfu_pack(l: *const V3dTexLayout, ttype: u32, src: u32, stride: u32, dst: u32,
                                 j: *mut V3dTexTfuJob) -> bool);
    trampoline!(v3d_tex_tfu_pack_mipmap(l: *const V3dTexLayout, ttype: u32, image: u32, j: *mut V3dTexTfuJob) -> bool);
    trampoline!(v3d_tex_layer_stride(l: *const V3dTexLayout) -> u32);
    trampoline!(v3d_tex_layers_size(l: *const V3dTexLayout, layers: u32, out: *mut u32) -> bool);
    trampoline!(v3d_tex_store_box(image: *mut u8, l: *const V3dTexLayout, level: u32, x: u32, y: u32, w: u32, h: u32,
                                  src: *const u8, stride: u32) -> bool);
    trampoline!(v3d_tex_load_box(image: *const u8, l: *const V3dTexLayout, level: u32, x: u32, y: u32, w: u32, h: u32,
                                 dst: *mut u8, stride: u32) -> bool);
    trampoline!(v3d_tex_state_from_layout(s: *mut V3dTexState, l: *const V3dTexLayout));
    trampoline!(v3d_tex_pack_sampler(out: *mut u8, s: *const V3dSampler) -> bool);
    trampoline!(v3d_tex_pack_sampler_compare(out: *mut u8, s: *const V3dSampler, compare_op: u32) -> bool);
}

    #[no_mangle]
    unsafe extern "C" fn v3d_tex_pack_state(out: *mut u8, s: *const V3dTexState) -> bool {
        // SAFETY: the C function's signature.
        let f: unsafe extern "C" fn(*mut u8, *const V3dTexState) -> bool =
            unsafe { std::mem::transmute(sym("v3d_tex_pack_state")) };
        // SAFETY: the library's call, passed on.
        unsafe { f(out, s) }
    }

    /* ---- the job builder, stood in for (driver/src/v3d/v3d_job.c) -------------- */

    #[derive(Clone, Debug)]
    struct SeenJob {
        target: V3dJobTarget,
        clear: Option<V3dJobClear>,
        /// The FS texture records of each draw, in order.
        tmu: Vec<Vec<V3dJobTmu>>,
    }

    static JOBS: Mutex<Vec<SeenJob>> = Mutex::new(Vec::new());

    fn jobs() -> MutexGuard<'static, Vec<SeenJob>> {
        JOBS.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[no_mangle]
    unsafe extern "C" fn v3d_job_begin(
        j: *mut V3dJob,
        t: *const V3dJobTarget,
        bcl: *mut V3dCl,
        rcl: *mut V3dCl,
        ind: *mut V3dCl,
    ) -> bool {
        // SAFETY: the backend passes its live job, target and lists.
        let (j, t) = unsafe { (&mut *j, *t) };
        *j = V3dJob { bcl, rcl, ind, t, draws: 0, defaults: 0, broken: false, pack: V3dJobPack::ZERO };
        // SAFETY: as above.
        unsafe {
            (*bcl).used = 16;
            (*ind).used = 256;
        }
        jobs().push(SeenJob { target: t, clear: None, tmu: Vec::new() });
        t.width != 0 && t.height != 0
    }

    #[no_mangle]
    unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
        // SAFETY: the backend passes its live job and a draw whose pointers live for the call.
        let (j, d) = unsafe { (&mut *j, &*d) };
        let tmu = if d.tmu.is_null() || d.num_tmu == 0 {
            Vec::new()
        } else {
            // SAFETY: `num_tmu` records, live for the call.
            unsafe { std::slice::from_raw_parts(d.tmu, d.num_tmu as usize) }.to_vec()
        };
        j.draws += 1;
        // SAFETY: the job's BCL is live.
        unsafe { (*j.bcl).used += 120 };
        if let Some(job) = jobs().last_mut() {
            job.tmu.push(tmu);
        }
        V3D_JOB_OK
    }

    #[no_mangle]
    unsafe extern "C" fn v3d_job_end(
        j: *mut V3dJob,
        c: *const V3dJobClear,
        _tile_list_start: *mut u32,
        _tile_list_end: *mut u32,
    ) -> bool {
        // SAFETY: the backend passes its live job and clear.
        let (j, c) = unsafe { (&mut *j, *c) };
        // SAFETY: the job's lists are live.
        unsafe {
            (*j.bcl).used += 1;
            (*j.rcl).used = 200;
        }
        if let Some(job) = jobs().last_mut() {
            job.clear = Some(c);
        }
        true
    }

    #[no_mangle]
    unsafe extern "C" fn v3d_frame_tiling(width: u32, height: u32, t: *mut V3dTiling) {
        // SAFETY: the backend's out-parameter, passed on.
        unsafe { v3d_frame_tiling_bpp(width, height, 1, false, 0, t) }
    }

    #[no_mangle]
    unsafe extern "C" fn v3d_frame_tiling_rts(width: u32, height: u32, rts: u32, t: *mut V3dTiling) {
        // SAFETY: the backend's out-parameter, passed on.
        unsafe { v3d_frame_tiling_bpp(width, height, rts, false, 0, t) }
    }

    #[no_mangle]
    unsafe extern "C" fn v3d_frame_tiling_ms(width: u32, height: u32, rts: u32, msaa: bool, t: *mut V3dTiling) {
        // SAFETY: the backend's out-parameter, passed on.
        unsafe { v3d_frame_tiling_bpp(width, height, rts, msaa, 0, t) }
    }

    /// The tile-size table of v3d_frame.c (Mesa's v3d_choose_tile_size), as
    /// the backend's unit tests fake it.
    #[no_mangle]
    unsafe extern "C" fn v3d_frame_tiling_bpp(
        width: u32,
        height: u32,
        rts: u32,
        msaa: bool,
        max_bpp: u32,
        t: *mut V3dTiling,
    ) {
        const SIZES: [(u32, u32); 7] = [(64, 64), (64, 32), (32, 32), (32, 16), (16, 16), (16, 8), (8, 8)];
        let idx = match rts {
            0 | 1 => 0,
            2 => 1,
            _ => 2,
        } + if msaa { 2 } else { 0 }
            + max_bpp.min(2) as usize;
        let (tw, th) = SIZES[idx];
        let tiles = V3dTiling {
            tile_w: tw,
            tile_h: th,
            tiles_x: width.div_ceil(tw),
            tiles_y: height.div_ceil(th),
            supertile_w: 1,
            supertile_h: 1,
            frame_w_supertiles: width.div_ceil(tw),
            frame_h_supertiles: height.div_ceil(th),
        };
        // SAFETY: the backend's out-parameter.
        unsafe { *t = tiles };
    }

    #[no_mangle]
    unsafe extern "C" fn v3d_frame_alloc_sizes(
        t: *const V3dTiling,
        _draws: u32,
        _page: u32,
        ta: *mut u32,
        ts: *mut u32,
    ) {
        // SAFETY: the backend's parameters.
        unsafe {
            let n = (*t).tiles_x * (*t).tiles_y;
            *ta = n * 128 + 8192;
            *ts = n * 256;
        }
    }

    /* ---- the platform ------------------------------------------------------------ */

    /// GPU addresses are 32-bit (the V3D's MMU), from here up.
    const GPU_BASE: u64 = 0x0100_0000;

    struct Alloc {
        /// u64 backing: every u32 view of it is aligned.
        mem: Box<[u64]>,
        size: usize,
    }

    #[derive(Default)]
    struct Platform {
        next: u64,
        allocs: BTreeMap<u64, Alloc>,
        kicks: Vec<V3dKick>,
        log: Vec<String>,
    }

    static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

    fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
        let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
        f(g.get_or_insert_with(Platform::default))
    }

    /// The CPU view of `n` bytes at GPU address `gpu`.
    fn platform_cpu(p: &mut Platform, gpu: u64, n: usize) -> *mut u8 {
        let (base, a) = p.allocs.range_mut(..=gpu).next_back().expect("an allocation below the address");
        let off = (gpu - base) as usize;
        assert!(off + n <= a.size, "0x{gpu:x}+{n} is past its allocation");
        // SAFETY: inside the allocation.
        unsafe { (a.mem.as_mut_ptr() as *mut u8).add(off) }
    }

    unsafe extern "C" fn p_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
        with_platform(|p| {
            if size == 0 || size > 256 << 20 {
                return -12;
            }
            let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
            let gpu = GPU_BASE + p.next;
            p.next += (size as u64).div_ceil(4096) * 4096;
            let cpu = mem.as_mut_ptr() as *mut c_void;
            // SAFETY: the caller passes a writable descriptor.
            unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
            p.allocs.insert(gpu, Alloc { mem, size });
            0
        })
    }

    unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
        // SAFETY: the caller passes its descriptor.
        let m = unsafe { *mem };
        if !m.impl_.is_null() {
            with_platform(|p| p.allocs.remove(&m.gpu));
        }
        0
    }

    unsafe extern "C" fn p_gpu_write(mem: *mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32 {
        // SAFETY: the caller passes its descriptor.
        let m = unsafe { *mem };
        if m.cpu.is_null() || off.checked_add(n).is_none_or(|e| e > m.size) {
            return -22;
        }
        // SAFETY: inside the allocation (checked above).
        unsafe { core::ptr::copy_nonoverlapping(src as *const u8, (m.cpu as *mut u8).add(off), n) };
        0
    }

    unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

    /// The "GPU": every job completes inside its submit (as src/osal/linux.c),
    /// and a job that stores a typed colour target with a clear leaves the
    /// clear's texel (the tile buffer words `V3dJobClear::clear_rt[0]`, in the
    /// output format the target names) in every pixel of the raster store.
    unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
        if len != size_of::<V3dKick>() {
            return -22;
        }
        // SAFETY: the backend's live descriptor of that size.
        let k = unsafe { *(kick as *const V3dKick) };
        let fence = with_platform(|p| {
            p.kicks.push(k);
            p.kicks.len()
        });
        let job = jobs().get(fence - 1).cloned().expect("the job this kick runs was begun and ended");
        let (t, c) = (job.target, job.clear.expect("the job was ended"));
        if t.typed && !c.load_rt0 && t.address != 0 {
            let w = c.clear_rt[0];
            let texel: Vec<u8> = match t.rt_format[0] {
                V3D_OUTPUT_IMAGE_FORMAT_RGBA16F => w[..2].iter().flat_map(|x| x.to_le_bytes()).collect(),
                V3D_OUTPUT_IMAGE_FORMAT_R16F => w[0].to_le_bytes()[..2].to_vec(),
                V3D_OUTPUT_IMAGE_FORMAT_R32F => w[0].to_le_bytes().to_vec(),
                _ => Vec::new(),
            };
            if !texel.is_empty() {
                with_platform(|p| {
                    let row = (t.stride as usize).max(t.width as usize * texel.len());
                    let base = platform_cpu(p, u64::from(t.address), row * t.height as usize);
                    for y in 0..t.height as usize {
                        for x in 0..t.width as usize {
                            // SAFETY: inside the span platform_cpu checked.
                            unsafe {
                                core::ptr::copy_nonoverlapping(
                                    texel.as_ptr(),
                                    base.add(y * row + x * texel.len()),
                                    texel.len(),
                                )
                            };
                        }
                    }
                });
            }
        }
        fence as i64
    }

    unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
        0
    }

    unsafe extern "C" fn p_completed() -> i64 {
        with_platform(|p| p.kicks.len() as i64)
    }

    unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
        use yakogl::osal::{
            OSAL_QUERY_V3D_BIN_POOL, OSAL_QUERY_V3D_CPU_OF_GPU, OSAL_QUERY_V3D_JOB_OPEN, OSAL_QUERY_V3D_VPM_BYTES,
        };
        if what == OSAL_QUERY_V3D_VPM_BYTES && out_sz == 4 {
            // SAFETY: a u32 out-parameter.
            unsafe { *(out as *mut u32) = 65536 };
            return 0;
        }
        if what == OSAL_QUERY_V3D_CPU_OF_GPU && out_sz == size_of::<OsalV3dCpuOf>() {
            // SAFETY: the backend's in/out struct of that size.
            let q = unsafe { &mut *(out as *mut OsalV3dCpuOf) };
            return with_platform(|p| match p.allocs.range(..=q.gpu).next_back() {
                Some((base, a)) if q.gpu + q.bytes <= base + a.size as u64 => {
                    // SAFETY: inside the allocation.
                    q.cpu = unsafe { (a.mem.as_ptr() as *mut u8).add((q.gpu - base) as usize) } as *mut c_void;
                    0
                }
                _ => -22,
            });
        }
        if what == OSAL_QUERY_V3D_JOB_OPEN && out_sz == 4 {
            return 0;
        }
        if what == OSAL_QUERY_V3D_BIN_POOL {
            return -61; /* ENODATA, as zephyr_v3d.c answers before the first job */
        }
        -22 /* no TFU, the default budgets, no clock */
    }

    /// The library logs every line as `log("%s", line)` (`osal::log_str`), so a
    /// two-pointer function takes it; on x86-64 and AArch64 Linux a variadic call
    /// passes those two arguments as a plain one does.
    unsafe extern "C" fn p_log2(_fmt: *const c_char, line: *const c_char) {
        // SAFETY: the library passes a NUL-terminated line.
        let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
        with_platform(|p| p.log.push(s));
    }

    type LogFn = unsafe extern "C" fn(*const c_char, ...);

    unsafe extern "C" fn p_init(_platform_arg: *mut c_void) -> i32 {
        0
    }

    /// The platform's table (made once, at run time: the log hook is a cast).
    fn osal() -> &'static OsalOps {
        // SAFETY: see p_log2: the library only ever calls it with ("%s", line).
        let log = unsafe { core::mem::transmute::<unsafe extern "C" fn(*const c_char, *const c_char), LogFn>(p_log2) };
        Box::leak(Box::new(OsalOps {
            init: Some(p_init),
            shutdown: None,
            gpu_alloc: Some(p_gpu_alloc),
            gpu_free: Some(p_gpu_free),
            mmu_map: None,
            map_phys: None,
            gpu_write: Some(p_gpu_write),
            gpu_read: None,
            cache_flush: Some(p_cache),
            cache_invd: Some(p_cache),
            submit: Some(p_submit),
            wait: Some(p_wait),
            completed: Some(p_completed),
            reg_read: None,
            reg_write: None,
            query: Some(p_query),
            log: Some(log),
            wait_vblank: None,
            present: None,
            lock: None,
            unlock: None,
            thread_id: None,
            display_busy: None,
        }))
    }

    /* ---- the context ------------------------------------------------------------- */

    /// pair of the same shape keeps the test quick.
    const CANVAS: (i32, i32) = (16, 16);

    static ONCE: Once = Once::new();
    static mut CTX: *mut GlContext = core::ptr::null_mut();

    /// The one context and backend of the file, set up once; the tests take
    /// turns with each other and with `run`'s compiles (`COMPILING`).
    fn rig() -> MutexGuard<'static, ()> {
        let g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
        ONCE.call_once(|| {
            // SAFETY: statics; the lock serialises every GL call of the file.
            unsafe {
                osal_set_ops(osal());
                yakogl::backend::g_backend = &yakogl_backend_v3d;
                assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
                CTX = context::gl_context_create(CANVAS.0 as u32, CANVAS.1 as u32);
                assert!(!CTX.is_null(), "{:?}", logs());
            }
        });
        // SAFETY: plain GL calls.
        unsafe {
            glFinish();
            while glGetError() != GL_NO_ERROR {}
        }
        g
    }

    fn logs() -> Vec<String> {
        with_platform(|p| p.log.clone())
    }

    /* ---- the pins ---------------------------------------------------------- */

    fn shader(type_: GLenum, src: &str) -> GLuint {
        let c = CString::new(src).unwrap();
        // SAFETY: plain GL calls; the string lives for the call.
        unsafe {
            let s = glCreateShader(type_);
            let srcs = [c.as_ptr()];
            glShaderSource(s, 1, srcs.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "compile 0x{type_:x}: {src}\n{:?}", logs());
            s
        }
    }

    fn program(vs: &str, fs: &str) -> GLuint {
        let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
        // SAFETY: plain GL calls on valid handles.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            glBindAttribLocation(p, 0, c"a_position".as_ptr());
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "link failed: {:?}", logs());
            p
        }
    }

    const SIDE: i32 = 8;

    /// Is `token` in this build's GL_EXTENSIONS (what dEQP's completeness
    /// cases read to decide what a float colour format must be)?
    fn ext_claimed(token: &str) -> bool {
        // SAFETY: GL_EXTENSIONS is a static NUL-terminated string the GL owns.
        unsafe {
            let s = CStr::from_ptr(glGetString(GL_EXTENSIONS) as *const c_char);
            s.to_str().unwrap_or_default().split(' ').any(|t| t == token)
        }
    }

    /// Is GL_R32F a colour target of this build: does a 1x1 GL_R32F texture
    /// attached as colour attachment 0 complete its framebuffer? ES 3.0 makes
    /// R32F colour-renderable under GL_EXT_color_buffer_float only, which this
    /// build does not claim; the core nevertheless completes it today, and
    /// plan #360's core-claim gates it on the extension
    /// (docs/notes/es3-float-targets.md). The probe answers for both states,
    /// so the r32f target row below reads its clear while the target is
    /// renderable and holds the extension's ES 3.0 refusal once it is not.
    /// Needs the rig.
    fn r32f_colour_renderable() -> bool {
        let (mut tex, mut fbo) = (0u32, 0u32);
        // SAFETY: plain GL calls with live out pointers; null pixels only
        // allocate.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glTexImage2D(GL_TEXTURE_2D, 0, GL_R32F as GLint, 1, 1, 0, GL_RED, GL_FLOAT, core::ptr::null());
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
            let status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fbo);
            glDeleteTextures(1, &tex);
            while glGetError() != GL_NO_ERROR {}
            status == GL_FRAMEBUFFER_COMPLETE
        }
    }

    /// A texture of `internal` (`format`/`type_`, no texels) attached to a
    /// framebuffer: the status the GL core gives it, and what a clear to
    /// (0.5, 0.25, 0.75, 1) reads back as RGBA/FLOAT.
    fn clear_and_read(internal: GLenum, format: GLenum, type_: GLenum) -> (GLenum, Vec<f32>) {
        let (mut tex, mut fbo) = (0u32, 0u32);
        let mut px = vec![-1.0f32; (SIDE * SIDE * 4) as usize];
        // SAFETY: plain GL calls with live out pointers and a buffer of SIDE x SIDE RGBA floats.
        let status = unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, SIDE, SIDE, 0, format, type_, core::ptr::null());
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
            let status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
            if status == GL_FRAMEBUFFER_COMPLETE {
                glViewport(0, 0, SIDE, SIDE);
                glClearColor(0.5, 0.25, 0.75, 1.0);
                glClear(GL_COLOR_BUFFER_BIT);
                glReadPixels(0, 0, SIDE, SIDE, GL_RGBA, GL_FLOAT, px.as_mut_ptr() as *mut c_void);
            }
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fbo);
            glDeleteTextures(1, &tex);
            status
        };
        (status, px)
    }

    /// The last draw's first texture shader state record, as the TMU reads it.
    fn last_tmu_record() -> Option<[u8; V3D_TEX_STATE_BYTES]> {
        let t = jobs().iter().flat_map(|j| j.tmu.iter().flatten()).last().cloned()?;
        let mut rec = [0u8; V3D_TEX_STATE_BYTES];
        with_platform(|p| {
            let src = platform_cpu(p, u64::from(t.tex_state), V3D_TEX_STATE_BYTES);
            // SAFETY: platform_cpu checked the span.
            unsafe { core::ptr::copy_nonoverlapping(src, rec.as_mut_ptr(), V3D_TEX_STATE_BYTES) };
        });
        Some(rec)
    }

    /// Is `needle` anywhere in the GPU memory the back end was given?
    fn memory_has(needle: &[u8]) -> bool {
        with_platform(|p| {
            p.allocs.values().any(|a| {
                // SAFETY: the allocation's own u64 backing, `size` bytes of it in use.
                let m = unsafe { std::slice::from_raw_parts(a.mem.as_ptr() as *const u8, a.size) };
                m.windows(needle.len()).any(|w| w == needle)
            })
        })
    }

    /// A GL_RGB10_A2 texture of `words`, bound to unit 0.
    fn upload_rgb10a2(w: i32, h: i32, words: &[u32]) -> GLuint {
        let mut tex = 0u32;
        let b: Vec<u8> = words.iter().flat_map(|x| x.to_le_bytes()).collect();
        // SAFETY: plain GL calls; `b` holds w x h packed words.
        unsafe {
            glGenTextures(1, &mut tex);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGB10_A2 as GLint,
                w,
                h,
                0,
                GL_RGBA,
                GL_UNSIGNED_INT_2_10_10_10_REV,
                b.as_ptr() as *const c_void,
            );
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        }
        tex
    }

    fn word(r: u32, g: u32, b: u32, a: u32) -> u32 {
        r | g << 10 | b << 20 | a << 30
    }

    /// GL_RGB10_A2 in its own class (docs/notes/v3d-rgb10a2.md, the flip): a
    /// texture of 10-bit values that 8 bits lose reaches the TMU as Mesa's
    /// R10G10B10A2_UNORM row (type 9), unrounded.
    #[test]
    fn an_rgb10a2_texture_keeps_its_ten_bit_words_and_samples_as_type_9() {
        let _g = rig();
        let words = [
            word(0x3ff, 0x201, 0x001, 3),
            word(0x000, 0x202, 0x002, 2),
            word(0x0ff, 0x203, 0x003, 1),
            word(0x100, 0x1ff, 0x3fe, 0),
        ];
        let tex = upload_rgb10a2(2, 2, &words);
        let prog = program(VS, FS);
        // SAFETY: plain GL calls; the quad lives for the call.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glViewport(0, 0, CANVAS.0, CANVAS.1);
            glUseProgram(prog);
            glUniform1i(glGetUniformLocation(prog, c"s".as_ptr()), 0);
            glVertexAttribPointer(0, 3, GL_FLOAT, 0, 12, QUAD.as_ptr() as *const c_void);
            glEnableVertexAttribArray(0);
            glDrawArrays(GL_TRIANGLES, 0, 6);
            glFinish();
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
            glDeleteProgram(prog);
        }
        let rec = last_tmu_record().expect("the draw carries a texture record");
        assert_eq!(decode(&rec), (9, XYZW, false), "R10G10B10A2_UNORM, not the RGBA8 row (4)");
        for w in words {
            assert!(memory_has(&w.to_le_bytes()), "word {w:#010x} is in the texture's memory unrounded");
        }
        let refused: Vec<_> = logs().into_iter().filter(|l| l.contains("does not sample")).collect();
        assert!(refused.is_empty(), "{refused:?}");
        // SAFETY: a name made above.
        unsafe { glDeleteTextures(1, &tex) };
    }

    /// An RGB10_A2 attachment is a complete framebuffer and the job renders
    /// the 10/10/10/2 output format.
    #[test]
    fn an_rgb10a2_attachment_renders_the_ten_bit_surface() {
        let _g = rig();
        let tex = upload_rgb10a2(SIDE, SIDE, &[0; (SIDE * SIDE) as usize]);
        let mut fbo = 0u32;
        // SAFETY: plain GL calls on names made here.
        unsafe {
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
            glViewport(0, 0, SIDE, SIDE);
            glClearColor(0.5, 0.25, 0.75, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glFinish();
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fbo);
            glDeleteTextures(1, &tex);
        }
        let t = jobs().last().map(|j| j.target).expect("the clear made a job");
        assert!(t.typed, "a typed job");
        assert_eq!(t.rt_format[0], V3D_OUTPUT_IMAGE_FORMAT_RGB10_A2, "the 10/10/10/2 output format");
    }

    /// A framebuffer of `texs` as colour attachments 0.., bound and sized.
    fn attach(texs: &[GLuint]) -> GLuint {
        let mut fbo = 0u32;
        // SAFETY: plain GL calls on names made here.
        unsafe {
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            for (i, &t) in texs.iter().enumerate() {
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_TEXTURE_2D, t, 0);
            }
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
            glViewport(0, 0, SIDE, SIDE);
        }
        fbo
    }

    fn detach(fbo: GLuint, texs: &[GLuint]) {
        // SAFETY: names made by the caller.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fbo);
            glDeleteTextures(texs.len() as i32, texs.as_ptr());
        }
    }

    /// The job of an RGB10_A2 target holds Mesa's tile-buffer words for the
    /// output format (v3dx_format_table.c:71, :250-260): output 3 over a 16F,
    /// 64-bpp tile buffer, clamp NONE, four bytes a pixel in memory. The job
    /// builder takes the output format; `state::rt_format` is the row it (and
    /// v3d_job.c's `rt_internal`) derive the rest from.
    #[test]
    fn an_rgb10a2_jobs_tlb_words_are_the_16f_64_bpp_none_row() {
        let _g = rig();
        let tex = upload_rgb10a2(SIDE, SIDE, &[0; (SIDE * SIDE) as usize]);
        let fbo = attach(&[tex]);
        // SAFETY: plain GL calls on names made here.
        unsafe {
            glClearColor(0.5, 0.25, 0.75, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glFinish();
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        }
        let j = jobs().last().cloned().expect("the clear made a job");
        let r = state::rt_format(GLES_SURF_RGB10_A2).expect("a row");
        assert_eq!(j.target.rt_format[0], r.output);
        assert_eq!(
            (r.output, r.internal_type, r.internal_bpp, r.clamp, r.bytes),
            (3, V3D_INTERNAL_TYPE_16F, V3D_INTERNAL_BPP_64, V3D_RENDER_TARGET_CLAMP_NONE, 4)
        );
        assert!(!gles_surf_is_integer(GLES_SURF_RGB10_A2), "not an integer class");
        /* the clear colour as the 16F tile buffer holds it: four halves */
        let c = j.clear.expect("the job ended");
        assert_eq!(c.clear_rt[0][..2], [0x3400_3800, 0x3c00_3a00], "0.5, 0.25, 0.75, 1.0 as halves");
        detach(fbo, &[tex]);
    }

    /// The clear colour of a fixed-point buffer is clamped to [0, 1] (ES 3.0
    /// 4.2.3), so the 16F words are the clamped ones, never 2.0 or -1.0.
    #[test]
    fn an_rgb10a2_clear_is_clamped_to_unit_range() {
        let _g = rig();
        let tex = upload_rgb10a2(SIDE, SIDE, &[0; (SIDE * SIDE) as usize]);
        let fbo = attach(&[tex]);
        // SAFETY: plain GL calls on names made here.
        unsafe {
            glClearColor(2.0, -1.0, 0.5, 4.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glFinish();
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        }
        let c = jobs().last().and_then(|j| j.clear).expect("a clear");
        assert_eq!(c.clear_rt[0][..2], [0x0000_3c00, 0x3c00_3800], "1.0, 0.0, 0.5, 1.0 as halves");
        detach(fbo, &[tex]);
    }

    /// A GL_RGB10_A2 renderbuffer is the same surface as the texture level.
    #[test]
    fn an_rgb10a2_renderbuffer_renders_the_ten_bit_surface() {
        let _g = rig();
        let (mut rb, mut fbo) = (0u32, 0u32);
        // SAFETY: plain GL calls on names made here.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGB10_A2, SIDE, SIDE);
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
            glViewport(0, 0, SIDE, SIDE);
            glClearColor(0.0, 1.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glFinish();
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fbo);
            glDeleteRenderbuffers(1, &rb);
        }
        let t = jobs().last().map(|j| j.target).expect("a job");
        assert!(t.typed);
        assert_eq!(t.rt_format[0], V3D_OUTPUT_IMAGE_FORMAT_RGB10_A2);
    }

    /// RGB10_A2 beside an RGBA8 attachment: each render target carries its
    /// own output format and its own clear words (RT 0 two words of halves,
    /// RT 1 the RGBA8 word).
    #[test]
    fn an_rgb10a2_attachment_beside_an_rgba8_one_keeps_each_targets_words() {
        let _g = rig();
        let t0 = upload_rgb10a2(SIDE, SIDE, &[0; (SIDE * SIDE) as usize]);
        let mut t1 = 0u32;
        // SAFETY: plain GL calls on names made here.
        unsafe {
            glGenTextures(1, &mut t1);
            glBindTexture(GL_TEXTURE_2D, t1);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGBA8 as GLint,
                SIDE,
                SIDE,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                core::ptr::null(),
            );
        }
        let fbo = attach(&[t0, t1]);
        // SAFETY: plain GL calls on names made here.
        unsafe {
            let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
            glDrawBuffers(2, bufs.as_ptr());
            glClearColor(1.0, 0.0, 0.5, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glFinish();
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        }
        let j = jobs().last().cloned().expect("a job");
        assert!(j.target.typed);
        assert_eq!(j.target.rts, 2);
        assert_eq!(j.target.rt_format[..2], [V3D_OUTPUT_IMAGE_FORMAT_RGB10_A2, V3D_OUTPUT_IMAGE_FORMAT_RGBA8]);
        let c = j.clear.expect("the job ended");
        assert_eq!(c.clear_rt[0][..2], [0x0000_3c00, 0x3c00_3800], "RT 0: 16F halves");
        assert_eq!(c.clear_rt[1][0], 0xff80_00ff, "RT 1: the RGBA8 word");
        detach(fbo, &[t0, t1]);
    }

    /// glGenerateMipmap on the class averages each 10-bit field (the CPU
    /// chain; es3_format_tests.rs has the same numbers over the GL core).
    #[test]
    fn generate_mipmap_of_an_rgb10a2_texture_averages_the_ten_bit_fields() {
        let _g = rig();
        let t = [word(1023, 512, 0, 3), word(0, 513, 1, 2), word(10, 514, 1, 2), word(20, 515, 1, 0)];
        let tex = upload_rgb10a2(2, 2, &t);
        // SAFETY: plain GL calls.
        unsafe {
            glGenerateMipmap(GL_TEXTURE_2D);
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        }
        assert!(memory_has(&word(263, 514, 1, 2).to_le_bytes()), "level 1 is the field-wise average");
        // SAFETY: a name made above.
        unsafe { glDeleteTextures(1, &tex) };
    }

    #[test]
    fn rgba16f_target_is_complete_and_clears() {
        let _g = rig();
        let (status, px) = clear_and_read(GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT);
        assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
        assert!(px.chunks(4).all(|p| p == [0.5, 0.25, 0.75, 1.0]), "{:?}", &px[..8]);
    }

    #[test]
    fn r16f_target_is_complete_and_clears() {
        let _g = rig();
        let (status, px) = clear_and_read(GL_R16F, GL_RED, GL_HALF_FLOAT);
        assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
        assert!(px.chunks(4).all(|p| p == [0.5, 0.0, 0.0, 1.0]), "{:?}", &px[..8]);
    }

    /// An R32F colour attachment is complete and a clear reads back. The
    /// target follows the build: [`r32f_colour_renderable`] probes a 1x1 R32F
    /// colour texture, and while it completes the row reads the clear as
    /// today; once the core gates R32F on the unclaimed
    /// GL_EXT_color_buffer_float the row asserts that refusal (no extension
    /// listed) and skips — neither a pass of a wrong answer nor a failure of
    /// the gate.
    #[test]
    fn r32f_target_is_complete_and_clears() {
        let _g = rig();
        if !r32f_colour_renderable() {
            /* ES 3.0 4.4.4 with no GL_EXT_color_buffer_float in GL_EXTENSIONS:
             * R32F is not colour-renderable and its attachment is incomplete.
             * Hold that much, then skip the row: it is neither a pass nor a
             * failure then. */
            assert!(
                !ext_claimed("GL_EXT_color_buffer_float"),
                "the r32f row skips only while GL_EXT_color_buffer_float is unclaimed"
            );
            eprintln!("skipping r32f: a GL_R32F texture is no colour target of this build (GL_EXT_color_buffer_float not claimed)");
            return;
        }
        let (status, px) = clear_and_read(GL_R32F, GL_RED, GL_FLOAT);
        assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
        assert!(px.chunks(4).all(|p| p == [0.5, 0.0, 0.0, 1.0]), "{:?}", &px[..8]);
    }

    const VS: &str =
        "#version 300 es\nlayout(location = 0) in vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
    const FS: &str = "#version 300 es\nprecision highp float;\nuniform sampler2D s;\nout vec4 o;\n\
        void main() { o = texture(s, vec2(0.5)); }\n";
    static QUAD: [f32; 18] = [
        -1.0, -1.0, 0.0, 1.0, -1.0, 0.0, -1.0, 1.0, 0.0, //
        -1.0, 1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0,
    ];

    /// A SIDE x SIDE texture of `internal` filled from `texels`, sampled by
    /// a draw into the canvas: the texture reaches the TMU (a texture record
    /// in the draw) and the back end says nothing about refusing it.
    fn sampled(internal: GLenum, format: GLenum, type_: GLenum, texels: &[u8]) {
        let prog = program(VS, FS);
        let mut tex = 0u32;
        let before = jobs().iter().map(|j| j.tmu.len()).sum::<usize>();
        // SAFETY: plain GL calls; `texels` is a SIDE x SIDE image of the type.
        unsafe {
            glGenTextures(1, &mut tex);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                internal as GLint,
                SIDE,
                SIDE,
                0,
                format,
                type_,
                texels.as_ptr() as *const c_void,
            );
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glViewport(0, 0, CANVAS.0, CANVAS.1);
            glUseProgram(prog);
            glUniform1i(glGetUniformLocation(prog, c"s".as_ptr()), 0);
            glVertexAttribPointer(0, 3, GL_FLOAT, 0, 12, QUAD.as_ptr() as *const c_void);
            glEnableVertexAttribArray(0);
            glDrawArrays(GL_TRIANGLES, 0, 6);
            glFinish();
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        }
        let after: Vec<_> = jobs().iter().flat_map(|j| j.tmu.iter().cloned()).collect();
        assert!(after.len() > before, "the draw reached the job builder: {:?}", logs());
        assert!(after.last().is_some_and(|t| !t.is_empty()), "the draw carries a texture record: {:?}", logs());
        let refused: Vec<_> =
            logs().into_iter().filter(|l| l.contains("does not sample") || l.contains("refus")).collect();
        assert!(refused.is_empty(), "{refused:?}");
        // SAFETY: names made above.
        unsafe {
            glDeleteTextures(1, &tex);
            glDeleteProgram(prog);
        }
    }

    #[test]
    fn an_rgb565_texture_is_sampled() {
        let _g = rig();
        sampled(GL_RGB565, GL_RGB, GL_UNSIGNED_SHORT_5_6_5, &vec![0x55u8; (SIDE * SIDE * 2) as usize]);
    }

    #[test]
    fn an_rgba16f_texture_is_sampled() {
        let _g = rig();
        sampled(GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, &vec![0x11u8; (SIDE * SIDE * 8) as usize]);
    }

    #[test]
    fn an_r16f_texture_is_sampled() {
        let _g = rig();
        sampled(GL_R16F, GL_RED, GL_HALF_FLOAT, &vec![0x11u8; (SIDE * SIDE * 2) as usize]);
    }
}
