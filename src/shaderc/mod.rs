// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Shader back-end interface (`include/gles_shaderc.h`): GLSL ES -> PowerVR
//! USC + the wiring metadata the GPU backend needs.
//!
//! Two back ends: [`online`], our own compiler, and [`offline`], which looks a
//! shader up by the SHA-256 of its GLSL in the Mesa reference table. The
//! structs are `#[repr(C)]`: they are the shader ABI shared with C consumers
//! and the generated tables.
//!
//! The Mesa reference ([`mesa_reference`]) is what Mesa's compilers made of
//! the source list, kept as host-test material in `tests/reference/`:
//! `blobs.rs`, the PowerVR one (`yakogl-tools glsl2usc`), and
//! `vivante_blobs.rs`, the GC7000 one (`tools/vivante/gen_shader_table.py`).
//! Exactly one GPU's is compiled, and only into the host tests or a build that
//! asks for it as its table (`mesa-reference-table`, the measurement images):
//! no other product build links a Mesa-built row.

use core::ffi::c_char;

#[cfg(all(test, mesa_reference))]
mod es100_twins;
pub mod link;

/* The Mesa reference table, under `cfg(mesa_reference)`, which build.rs sets
 * for `mesa-reference-table` and for `host-test` without `no-shader-table`.
 * It is the largest single thing the library could carry (6.9 MB of PowerVR
 * instruction words, 258,000 bytes of GC7000) and nothing links it out on
 * its own, because `g_shaderc`'s initialiser below names the offline back
 * end: so it is not compiled at all where it is not asked for. */
/// The Mesa reference table of this build's GPU (`tests/reference/`): the
/// PowerVR one from pco_shc, or the GC7000 one from etna_shc.
#[cfg(all(mesa_reference, not(feature = "gpu-vivante")))]
#[path = "../../tests/reference/blobs.rs"]
pub mod mesa_reference;
/// The Mesa reference table of this build's GPU (`tests/reference/`): the
/// PowerVR one from pco_shc, or the GC7000 one from etna_shc.
#[cfg(all(mesa_reference, feature = "gpu-vivante"))]
#[path = "../../tests/reference/vivante_blobs.rs"]
pub mod mesa_reference;
#[cfg(mesa_reference)]
pub mod offline;
/// The in-process compiler, when this build has one (`shaderc-online`).
#[cfg(feature = "shaderc-online")]
pub mod online;
pub mod packing;
/// The precompiled table (`precompiled-shaders`): the tier in front of the
/// compiler, or, in an image without one, the whole back end.
pub mod precompiled;
pub mod record_key;
pub mod sha256;
pub mod viv_rows;

pub use yakogl_core::shaderc::*;

/// The PowerVR's native cube (`gl::native_cube`), default ON since step C
/// (2026-09-25; the AM62P's 333 dEQP cube cases at 9548e106: 323/10 with
/// it, 276/57 without, no case failing that the stacked image passes;
/// am62p-board): the online compiler samples a samplerCube as the TPU's own
/// cube (three coordinates, `smp` 3d) and says so in the record
/// (`ShcShader::native_cube`), and the draw binds a twiddled TEXTYPE_CUBE
/// copy for such a program. The table's cube programs are native too
/// (glsl2usc no longer rewrites samplerCube). Read when a shader COMPILES;
/// a program compiled with it off keeps the stacked cube.
#[no_mangle]
pub static mut pvr_native_cube: i32 = PVR_NATIVE_CUBE_DEFAULT;

/// [`pvr_native_cube`]'s value at boot.
pub const PVR_NATIVE_CUBE_DEFAULT: i32 = 1;

/// Set [`pvr_native_cube`].
#[no_mangle]
pub extern "C" fn pvr_set_native_cube(on: core::ffi::c_int) {
    // SAFETY: single-threaded by contract; a plain store of an int.
    unsafe { core::ptr::addr_of_mut!(pvr_native_cube).write(i32::from(on != 0)) }
}

/// Is [`pvr_native_cube`] on?
pub fn native_cube_enabled() -> bool {
    // SAFETY: a plain read of an int only the setter writes.
    (unsafe { core::ptr::addr_of!(pvr_native_cube).read() }) != 0
}

/// The PowerVR's native 2D array (`gl::native_array`,
/// docs/es3/pvr-2darray.md), default ON (since the compile cache key covers
/// the switch, `tests/pvr_native_switch_cache.rs`, and `guard_sample` keeps a
/// sample's SampleAddr group with it): the online compiler samples a
/// sampler2DArray / sampler2DArrayShadow as Mesa's pco does, an ordinary 2D
/// image whose layer is reached by the texture address override (`smp`
/// `tao`, the layer's address in the data block, the layer count from the
/// image word's `depth` field), and says so in the record
/// (`ShcShader::native_cube` bit 1); the draw binds a twiddled layer-major
/// copy for such a program. Off (`pvr_set_native_array(0)`, still reachable
/// for the host tests and the board's DEQP_PVR_NATIVE_ARRAY=0), a 2D array
/// stays the stacked image glsl2usc's pvr_arr samples, filtered across
/// layers. Read when a shader COMPILES.
#[no_mangle]
pub static mut pvr_native_array: i32 = PVR_NATIVE_ARRAY_DEFAULT;

/// [`pvr_native_array`]'s value at boot.
pub const PVR_NATIVE_ARRAY_DEFAULT: i32 = 1;

/// Set [`pvr_native_array`].
#[no_mangle]
pub extern "C" fn pvr_set_native_array(on: core::ffi::c_int) {
    // SAFETY: single-threaded by contract; a plain store of an int.
    unsafe { core::ptr::addr_of_mut!(pvr_native_array).write(i32::from(on != 0)) }
}

/// Is [`pvr_native_array`] on?
pub fn native_array_enabled() -> bool {
    // SAFETY: a plain read of an int only the setter writes.
    (unsafe { core::ptr::addr_of!(pvr_native_array).read() }) != 0
}

/// The most constants one stage reads past its uniform array
/// ([`compiler_constants`]): what the GL core keeps room for in a program's
/// arrays. One row of the PowerVR's shared-register allocation, which is
/// counted in sixteens. 0 on a build whose compiler places none.
pub const COMPILER_CONSTANTS_MAX: usize =
    if cfg!(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "gpu-mali"))) { 16 } else { 0 };

/// Whether whoever draws appends [`compiler_constants`] to a stage's uniform
/// array. Off at boot: a program the PowerVR's compiler makes then loads
/// every number itself and needs nothing of its caller (the precompiled
/// tables, whose rows carry no such list, and the back end's own programs).
/// The GL core turns it on with its first context.
static CONSTANTS_APPENDED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Promise to append [`compiler_constants`] at every draw from now on, or
/// take the promise back; returns what it was.
pub fn set_constants_appended(on: bool) -> bool {
    CONSTANTS_APPENDED.swap(on, core::sync::atomic::Ordering::Relaxed)
}

/// [`set_constants_appended`]'s promise.
pub fn constants_appended() -> bool {
    CONSTANTS_APPENDED.load(core::sync::atomic::Ordering::Relaxed)
}

/// The numbers `sh`'s code reads from the shared registers right past the
/// `uniform_dwords` dwords of its uniform array, at most
/// [`COMPILER_CONSTANTS_MAX`]: a number the PowerVR has no constant register
/// for, read where a uniform is (`powervr::prepare::constants_in_place`)
/// instead of loaded by an instruction group of its own. Every draw with
/// `sh` hands the array over with these behind it.
pub fn compiler_constants(sh: &ShcShader) -> &'static [u32] {
    #[cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "gpu-mali")))]
    {
        online::backend::pvr_constants(sh)
    }
    #[cfg(not(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "gpu-mali"))))]
    {
        let _ = sh;
        &[]
    }
}

/// The PowerVR's native 3D texture (`gl::native_vol`,
/// docs/notes/pvr-3d-native.md), default ON (since the compile cache key
/// covers the switch, `tests/pvr_native_switch_cache.rs`, and a volume drawn
/// into in the open frame is bound as the image that was drawn,
/// `tests/es3_pvr_3d_rt.rs`): the online compiler samples a sampler3D as
/// Mesa's pco does, an `smp` with `dmn` 3d over a TEXTYPE_3D image, so the
/// TPU picks the mip level, filters across slices and applies the wrap mode
/// on every axis, and says so in the record (`ShcShader::native_cube` bit
/// 2); the draw binds a twiddled copy of the volume. Off
/// (`pvr_set_native_3d(0)`, still reachable for the host tests, the host's
/// `YAKOGL_PVR_NATIVE_3D=0` and the board's DEQP_PVR_NATIVE_3D=0), a 3D
/// texture stays the grid of slices glsl2usc's pvr_vol samples: level 0
/// only, REPEAT lost. Read when a shader COMPILES.
#[no_mangle]
pub static mut pvr_native_3d: i32 = PVR_NATIVE_3D_DEFAULT;

/// [`pvr_native_3d`]'s value at boot.
pub const PVR_NATIVE_3D_DEFAULT: i32 = 1;

/// Set [`pvr_native_3d`].
#[no_mangle]
pub extern "C" fn pvr_set_native_3d(on: core::ffi::c_int) {
    NATIVE_3D_ASKED.store(true, core::sync::atomic::Ordering::Relaxed);
    // SAFETY: single-threaded by contract; a plain store of an int.
    unsafe { core::ptr::addr_of_mut!(pvr_native_3d).write(i32::from(on != 0)) }
}

/// Is [`pvr_native_3d`] on?
pub fn native_3d_enabled() -> bool {
    native_3d_from_env();
    // SAFETY: a plain read of an int only the setter writes.
    (unsafe { core::ptr::addr_of!(pvr_native_3d).read() }) != 0
}

/// [`pvr_native_3d`] was set ([`pvr_set_native_3d`]) or the environment
/// was read ([`native_3d_from_env`]): the environment is not read again.
static NATIVE_3D_ASKED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The host's way to set [`pvr_native_3d`] without a call: a library built
/// with the Linux OSAL (the host dEQP run's, `tools/cts/host-deqp-run.sh
/// --native-3d=1`) reads `YAKOGL_PVR_NATIVE_3D`, `0` or `1`, once, when the
/// switch is first asked for. Any other value, or none, leaves the default;
/// a [`pvr_set_native_3d`] call made before wins, and one made after
/// replaces it. Boards set the switch by the call (`CONFIG_DEQP_PVR_NATIVE_3D`).
fn native_3d_from_env() {
    use core::sync::atomic::Ordering;
    let first = !NATIVE_3D_ASKED.swap(true, Ordering::Relaxed);
    #[cfg(all(feature = "osal-linux", not(target_os = "none")))]
    if first {
        extern "C" {
            fn getenv(name: *const core::ffi::c_char) -> *const core::ffi::c_char;
        }
        // SAFETY: a NUL-terminated name; getenv returns NULL or a
        // NUL-terminated string that lives while the environment is not
        // changed, read before anything here could change it.
        let on = unsafe {
            let v = getenv(c"YAKOGL_PVR_NATIVE_3D".as_ptr());
            switch_setting((!v.is_null()).then(|| core::ffi::CStr::from_ptr(v)))
        };
        if let Some(on) = on {
            // SAFETY: single-threaded by contract; a plain store of an int.
            unsafe { core::ptr::addr_of_mut!(pvr_native_3d).write(on) }
        }
    }
    #[cfg(not(all(feature = "osal-linux", not(target_os = "none"))))]
    let _ = first;
}

/// An environment switch's value as [`native_3d_from_env`] takes it: exactly
/// `0` or `1`, else none (unset, empty, or anything else: the default
/// stands).
pub fn switch_setting(v: Option<&core::ffi::CStr>) -> Option<i32> {
    match v?.to_bytes() {
        b"0" => Some(0),
        b"1" => Some(1),
        _ => None,
    }
}

/// The PowerVR's `texture2DProj`, default OFF: the online compiler divides
/// in the shader (frcp(q) * s, frcp(q) * t) and samples the quotient without
/// `smp`'s `proj`, instead of pco's form (q in the data block, the TPU
/// divides). The TPU then takes the level from the quotient's own quad
/// derivatives, which is what dEQP's reference computes. With `proj` the
/// AM62P drew mipmap.2d.projected.* (all 12) with a thin band of pixels on
/// every level boundary in the other level (93 of 65,536 in
/// nearest_nearest_clamp, a60104c2): the boundary isolines are shifted,
/// the picture otherwise right. Whether the in-shader divide moves them
/// back is the board's measurement. Read when a shader COMPILES.
#[no_mangle]
pub static mut pvr_proj_divide: i32 = 0;

/// Set [`pvr_proj_divide`].
#[no_mangle]
pub extern "C" fn pvr_set_proj_divide(on: core::ffi::c_int) {
    // SAFETY: single-threaded by contract; a plain store of an int.
    unsafe { core::ptr::addr_of_mut!(pvr_proj_divide).write(i32::from(on != 0)) }
}

/// Is [`pvr_proj_divide`] on?
pub fn proj_divide_enabled() -> bool {
    // SAFETY: a plain read of an int only the setter writes.
    (unsafe { core::ptr::addr_of!(pvr_proj_divide).read() }) != 0
}

/// The level of an implicit-level sample of a smooth varying, on the
/// PowerVR online compiler: 0 = the TPU's own (`smp lodm = normal`),
/// 1 = exact per-pixel gradients for a 2D sample, 2 = for a native cube
/// (`native_cube_enabled`) and a native volume (`native_3d_enabled`) too.
/// A `textureProj` of a native volume takes the exact projected LOD at 2
/// (its gradients are the quotient p.xyz / p.w's); the 2D and cube
/// `textureProj` keep the TPU's level. A grid-of-slices 3D texture (native
/// 3D off) keeps the TPU's level as well.
///
/// The TPU's implicit level takes one set of derivatives per 2x2 quad. For a
/// perspective-interpolated coordinate the derivatives change from pixel to
/// pixel, and the pixel diagonal to the quad's anchor got a level dEQP's
/// verifier rejects (texture.mipmap.2d.projected.*, one fixed quad slot;
/// RESULTS.md at 275bb1519, 1m). With this on, the shader computes each coordinate's
/// derivatives from the plane equations the iterator evaluates -- u = P/Q
/// with P, Q linear in x and y gives du/dx = (A_P - u A_Q) / Q -- and samples
/// with `lodm = gradients`. Read when a shader COMPILES.
#[no_mangle]
pub static mut pvr_proj_lod: i32 = PVR_PROJ_LOD_DEFAULT;

/// [`pvr_proj_lod`]'s default.
pub const PVR_PROJ_LOD_DEFAULT: i32 = 2;

/// Set [`pvr_proj_lod`].
#[no_mangle]
pub extern "C" fn pvr_set_proj_lod(mode: core::ffi::c_int) {
    // SAFETY: single-threaded by contract; a plain store of an int.
    unsafe { core::ptr::addr_of_mut!(pvr_proj_lod).write(mode) }
}

/// [`pvr_proj_lod`]'s value.
pub fn proj_lod_mode() -> i32 {
    // SAFETY: a plain read of an int only the setter writes.
    unsafe { core::ptr::addr_of!(pvr_proj_lod).read() }
}

/// Set by the online back end around a fragment compile for a program whose
/// vertex shader writes a constant `gl_Position.w`
/// (`ir::Module::constant_position_w`, decided at link): every varying is
/// then affine in screen space, the TPU's quad derivatives are exact, and
/// [`pvr_proj_lod`]'s gradients are not emitted -- the program is the one
/// `pvr_proj_lod = 0` compiles. Not a user switch.
static FS_W_CONSTANT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Set [`FS_W_CONSTANT`] for the compiles that follow; returns the old value
/// for the caller to put back.
pub fn set_fs_w_constant(on: bool) -> bool {
    FS_W_CONSTANT.swap(on, core::sync::atomic::Ordering::Relaxed)
}

/// Is [`FS_W_CONSTANT`] set?
pub fn fs_w_constant() -> bool {
    FS_W_CONSTANT.load(core::sync::atomic::Ordering::Relaxed)
}

/* ---- how an `if` with arithmetic arms is lowered (PowerVR online) -------- */

/// How the PowerVR online compiler lowers an `if` whose two arms are
/// straight-line arithmetic (`powervr::select`, `predicable`). Both forms
/// are pco's (Mesa `src/imagination/pco/pco_cf.c`): the arms run
/// predicated, every arm group issued under `if(!p0)` / `if(p0)`
/// (`lower_if_pred_exec`), or under the execution mask with a branch past
/// each arm no instance runs (`lower_if_cond_exec`). The values are
/// `PVR_IF_LOWERING_*` in `pvr_backend.h` (`PVR_BACKEND_OPT_IF_LOWERING`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IfLowering {
    /// The compiler chooses by the arms' sizes: it branches only when
    /// skipping either arm saves more than the branch costs
    /// (`powervr::select::branch_pays`, gl_test 194/195's constants), and
    /// predicates otherwise, as pco does.
    Default,
    /// Always predicate.
    Predicate,
    /// Always branch (pco's `PCO_DEBUG=no_pred_cf`).
    Branch,
}

impl IfLowering {
    /// From the option's value; anything but 1 and 2 is the default.
    pub const fn from_u32(v: u32) -> IfLowering {
        match v {
            1 => IfLowering::Predicate,
            2 => IfLowering::Branch,
            _ => IfLowering::Default,
        }
    }

    /// The option's value.
    pub const fn as_u32(self) -> u32 {
        match self {
            IfLowering::Default => 0,
            IfLowering::Predicate => 1,
            IfLowering::Branch => 2,
        }
    }
}

/// The user's switch (`PVR_BACKEND_OPT_IF_LOWERING`): read when a shader is
/// compiled from its source, and kept by everything compiled again from it
/// (a blend variant, a link's substitution, a sampler-state variant), so
/// the same source can be compiled both ways on one context.
static IF_LOWERING: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Set the user's [`IfLowering`] (a value from `PVR_IF_LOWERING_*`).
pub fn set_if_lowering(v: u32) {
    IF_LOWERING.store(IfLowering::from_u32(v).as_u32(), core::sync::atomic::Ordering::Relaxed);
}

/// The user's [`IfLowering`].
pub fn if_lowering() -> IfLowering {
    IfLowering::from_u32(IF_LOWERING.load(core::sync::atomic::Ordering::Relaxed))
}

/// The [`IfLowering`] the online compile in progress was asked for; set by
/// the online back end around a compile, like [`FS_W_CONSTANT`]. Not a user
/// switch.
static COMPILE_IF_LOWERING: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Set the compile's [`IfLowering`]; returns the old one for the caller to
/// put back.
pub fn set_compile_if_lowering(l: IfLowering) -> IfLowering {
    IfLowering::from_u32(COMPILE_IF_LOWERING.swap(l.as_u32(), core::sync::atomic::Ordering::Relaxed))
}

/// The compile's [`IfLowering`].
pub fn compile_if_lowering() -> IfLowering {
    IfLowering::from_u32(COMPILE_IF_LOWERING.load(core::sync::atomic::Ordering::Relaxed))
}

/* ---- sampler-state variants (ShcBackend::lod_sensitivity) ------------------ */

/// The draw-time facts about the samplers a shader reads that its code
/// depends on, one bit per texture binding of the stage (bit b = binding b,
/// the `ShcShader::sampler_bindings` numbering). As a key, a set bit asks for
/// the variant behaviour at that binding; as a sensitivity, it says the
/// binding's state can change the code. The C ABI carries it as one
/// `uint64_t` ([`LodKey::bits`]): `mip_free` in bits 0..15 and `ret32` in
/// bits 16..31 (bindings 0..15 each: the GL core keys bindings below
/// `CAP_SAMPLERS`, 16, and no other), `mag_switch` in bits 32..47 (the same
/// bindings), `cube_noseam` in bits 48..62 (bindings 0..14), `sample_kill`
/// in bit 63. A V3D build carries `fixed_depth` in bits 0..15 in place of
/// `mip_free`, and every other build carries `shadow_linear` in bits 16..31
/// in place of `ret32`: the word is full, the two of a pair are never keyed
/// by one build (exactly one GPU is in a build, Cargo.toml; `mip_free` and
/// `shadow_linear` are the PowerVR's, `fixed_depth` and `ret32` the V3D's,
/// and the V3D refuses a variant that asks for `mip_free`), and
/// [`LodKey::bits`] of the other field of a pair is 0 in that build.
///
/// [`LodKey::compare_func`] does not fit in that word: it is four bits a
/// binding, 64 bits for the 16 the GL core keys. The C ABI carries it as a
/// second `uint64_t` beside the first (`ShcBackend::sampler_variant`). The
/// sensitivity stays one word: a binding sensitive to
/// [`LodKey::shadow_linear`] is sensitive to its compare function too.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct LodKey {
    /// PowerVR, fragment: the binding's sampler has no mipmap filter (or one
    /// level), so the exact per-pixel gradients of [`pvr_proj_lod`] cannot
    /// change a texel and the look-up samples with the TPU's own level --
    /// the program `pvr_proj_lod = 0` compiles. A shadow look-up's compare
    /// per texel then gathers one footprint at the base level, with no
    /// level of detail (`online::powervr::select` `pcf_taps`). For that, on
    /// a shadow sampler the GL core sets the bit only when the minification
    /// and magnification filters are also the same within a level (both
    /// NEAREST or both LINEAR: the level of detail chooses between them),
    /// and when TEXTURE_COMPARE_MODE is COMPARE_REF_TO_TEXTURE, so the
    /// variant compares always ([`Self::shadow_linear`] says which filter).
    pub mip_free: u32,
    /// PowerVR, fragment: a shadow binding keyed [`Self::mip_free`] filters
    /// LINEAR within its level (minification and magnification); clear, it
    /// filters NEAREST. The variant then compiles only the look-up that
    /// filter takes: for LINEAR the compare per texel of one gathered
    /// footprint, without the plain sample; for NEAREST the plain sample's
    /// one compare, without the gather (`online::powervr::select`
    /// `shadow_compare`). Meaningless without `mip_free` at the binding.
    /// Bits 16..31 of [`Self::bits`] in every build but the V3D's, which
    /// keeps [`Self::ret32`] there.
    pub shadow_linear: u32,
    /// GL ES 2.0 3.7.8 / ES 3.0 3.8.11: TEXTURE_MAG_FILTER LINEAR with
    /// TEXTURE_MIN_FILTER NEAREST_MIPMAP_NEAREST or NEAREST_MIPMAP_LINEAR puts
    /// the magnification/minification switch at c = 0.5, where the PowerVR
    /// TPU and the GC7000 TE switch at 0. An explicit-level look-up of the
    /// binding has its level remapped, `lod <= 0.5 ? -1.0 : lod`
    /// (`online::lodkey`), so the hardware magnifies where GL does. Only in a
    /// build that reports ES 2.0 (`crate::REPORT_ES2`): dEQP judges an
    /// ES 3-capable context against its seamless cube reference, whose
    /// switch is at 0 (tcuTexture.cpp sampleLevelArrayCubeSeamless), and
    /// there the hardware's own switch passes.
    pub mag_switch: u32,
    /// PowerVR, fragment: not a sampler fact but the draw's sample state,
    /// carried in the same key because it is the same kind of variant (the
    /// stage compiled again, everything else as it was). Set: the fragment
    /// shader is compiled with pco's per-sample kill epilogue even when it
    /// has no `discard` of its own, so the per-draw control word's sample
    /// mask and alpha-to-coverage bit take effect (GL ES 2.0 4.1.3,
    /// glSampleCoverage / SAMPLE_ALPHA_TO_COVERAGE on a multisampled
    /// target; Mesa's pvr compiles that epilogue into every fragment
    /// shader, `pco_nir_pfo` `lower_isp_fb`). Bit 63 of [`Self::bits`], so
    /// `mag_switch` keys bindings 0..30 only (the GL core keys fewer,
    /// `CAP_SAMPLERS`).
    pub sample_kill: bool,
    /// V3D: the binding's texture is a format the TMU returns at 32 bits a
    /// channel (R32F, a depth texture as the GL core keeps it; Mesa's return
    /// size 32, v3dx_format_table.c), so its look-ups set TMU Config
    /// Parameter 1's "Output Type 32-bit" (v3d_packet.xml) and read one word
    /// per channel instead of two f16 channels a word (`online::v3d::select`).
    /// Bindings 0..15, in bits 16..31 of a V3D build's [`Self::bits`].
    pub ret32: u32,
    /// V3D, ES 2.0 builds (`crate::REPORT_ES2`): the binding is a cube map
    /// whose sampler state can differ between the hardware's seamless
    /// filtering and GL ES 2.0 3.7.5's per-face rule (mag LINEAR, or min
    /// LINEAR / LINEAR_MIPMAP_*): its look-ups are compiled as 2D-array
    /// look-ups of the face the compiler selects, so the sampler's wrap
    /// modes apply inside the face (docs/v3d-noseamless-cube.md). Bindings
    /// 0..14: binding 15 of a stage stays seamless.
    pub cube_noseam: u32,
    /// V3D: the binding's texture is a fixed-point depth
    /// (DEPTH_COMPONENT16, DEPTH_COMPONENT24, DEPTH24_STENCIL8; not
    /// DEPTH_COMPONENT32F or DEPTH32F_STENCIL8), so a shadow look-up of it
    /// clamps its reference to [0, 1] before TMUDREF: "If the texture's
    /// internal format indicates a fixed-point depth texture, then Dt and
    /// Dref are clamped to the range [0, 1]; otherwise no clamping is
    /// performed" (ES 3.0.6 3.8.15.1). The TMU compares the reference as
    /// written (Mesa writes the comparator as it is), so the compiler clamps
    /// (`online::v3d::select`; docs/notes/v3d-shadow.md (d), (f)). Bindings
    /// 0..15, in bits 0..15 of a V3D build's [`Self::bits`].
    pub fixed_depth: u32,
    /// PowerVR, fragment: the compare function of a shadow binding keyed
    /// [`Self::mip_free`], four bits a binding (binding b in bits 4b..4b+3).
    /// 0: the function is read when the shader runs, from sampler meta dword
    /// 12 bits 0..2, and compared by `alphatst` (pco's form, which serves
    /// every function). 1 + (TEXTURE_COMPARE_FUNC - GL_NEVER), for LESS,
    /// EQUAL, LEQUAL, GREATER, NOTEQUAL and GEQUAL: the function is that
    /// one, and the variant compiles a plain float compare for it
    /// (`online::powervr::select` `shadow_compare`; [`Self::compare_func_at`]).
    /// NEVER and ALWAYS are not keyed: their compare is a constant, and the
    /// NEAREST variant would then sample nothing and lose the sampler from
    /// its uniform rows, which the base program has; `alphatst` serves them.
    /// The GL core sets it with `mip_free` at every shadow binding sensitive
    /// to [`Self::shadow_linear`] ([`Self::compare_func_of`]). Not part of
    /// [`Self::bits`]: the C ABI's second word.
    ///
    /// Bit 63 of the word is not a binding's ([`LOD_KEY_NO_KILL`],
    /// [`Self::no_kill`]): a function's code is 0 or 2..=7, so the top bit
    /// of each four is free, and the first word is full.
    pub compare_func: u64,
}

/// Does [`LodKey::bits`] carry [`LodKey::fixed_depth`] in bits 0..15 (a V3D
/// build), rather than [`LodKey::mip_free`]?
const LOD_KEY_LOW_IS_FIXED_DEPTH: bool = cfg!(feature = "gpu-v3d");

/// Does [`LodKey::bits`] carry [`LodKey::ret32`] in bits 16..31 (a V3D
/// build), rather than [`LodKey::shadow_linear`]?
const LOD_KEY_MID_IS_RET32: bool = cfg!(feature = "gpu-v3d");

/// [`LodKey::sample_kill`]'s bit in [`LodKey::bits`].
pub const LOD_KEY_SAMPLE_KILL: u64 = 1 << 63;

/// [`LodKey::no_kill`]'s bit in [`LodKey::compare_func`], the C ABI's
/// second word.
pub const LOD_KEY_NO_KILL: u64 = 1 << 63;

impl LodKey {
    pub const NONE: LodKey = LodKey {
        mip_free: 0,
        shadow_linear: 0,
        mag_switch: 0,
        sample_kill: false,
        ret32: 0,
        cube_noseam: 0,
        fixed_depth: 0,
        compare_func: 0,
    };

    /// [`Self::compare_func`]'s value for a binding keyed to `func`, a GL
    /// compare function, at `binding`: 0 (read when the shader runs) for
    /// GL_NEVER, GL_ALWAYS, any other value and a binding past 15.
    pub const fn compare_func_of(binding: u8, func: u32) -> u64 {
        use crate::gl::consts::{GL_ALWAYS, GL_NEVER};
        if binding >= 16 || func <= GL_NEVER || func >= GL_ALWAYS {
            return 0;
        }
        (1 + (func - GL_NEVER) as u64) << (4 * binding as u32)
    }

    /// The compare function keyed at `binding`, less GL_NEVER (bit 0 less,
    /// bit 1 equal, bit 2 greater: 1 LESS .. 6 GEQUAL), or `None` when the
    /// function is read when the shader runs ([`Self::compare_func`]; any
    /// value but those six).
    pub const fn compare_func_at(self, binding: u8) -> Option<u8> {
        if binding >= 16 {
            return None;
        }
        /* the top bit of binding 15's four is `LOD_KEY_NO_KILL` */
        match ((self.compare_func & !LOD_KEY_NO_KILL) >> (4 * binding as u32)) & 0xf {
            n @ 2..=7 => Some((n - 1) as u8),
            _ => None,
        }
    }

    /// Fragment: not a sampler fact but what the draw's uniform values say
    /// about the shader's discards, carried in the same key as
    /// [`Self::sample_kill`] is, because it is the same kind of variant
    /// (the stage compiled again, everything else as it was). Set: no
    /// `discard` of the shader can be reached in this draw
    /// (`online::kill_guard`, issue #31633), and the variant is compiled
    /// with every discard removed (`online::dead_branch::fold`), so it is
    /// a program that does not discard: the PowerVR runs it TRANSLUCENT or
    /// OPAQUE where the shader itself is PUNCH_THROUGH. A draw asks for it
    /// only when the shader's own plan says so for the values it has
    /// (`gl::draw`), never together with [`Self::sample_kill`].
    pub const fn no_kill(self) -> bool {
        self.compare_func & LOD_KEY_NO_KILL != 0
    }

    /// The key with [`Self::no_kill`] set.
    pub const fn with_no_kill(self) -> LodKey {
        LodKey { compare_func: self.compare_func | LOD_KEY_NO_KILL, ..self }
    }

    /// The C ABI's first `uint64_t`: every field but [`Self::compare_func`],
    /// which is the second.
    pub const fn bits(self) -> u64 {
        let low = if LOD_KEY_LOW_IS_FIXED_DEPTH { self.fixed_depth } else { self.mip_free };
        let mid = if LOD_KEY_MID_IS_RET32 { self.ret32 } else { self.shadow_linear };
        (low & 0xffff) as u64
            | ((mid & 0xffff) as u64) << 16
            | ((self.mag_switch & 0xffff) as u64) << 32
            | ((self.cube_noseam & 0x7fff) as u64) << 48
            | if self.sample_kill { LOD_KEY_SAMPLE_KILL } else { 0 }
    }

    /// [`Self::bits`] read back ([`Self::compare_func`] 0: see
    /// [`Self::from_words`]).
    pub const fn from_bits(b: u64) -> LodKey {
        let low = b as u32 & 0xffff;
        let mid = (b >> 16) as u32 & 0xffff;
        LodKey {
            mip_free: if LOD_KEY_LOW_IS_FIXED_DEPTH { 0 } else { low },
            shadow_linear: if LOD_KEY_MID_IS_RET32 { 0 } else { mid },
            ret32: if LOD_KEY_MID_IS_RET32 { mid } else { 0 },
            mag_switch: (b >> 32) as u32 & 0xffff,
            cube_noseam: (b >> 48) as u32 & 0x7fff,
            sample_kill: b & LOD_KEY_SAMPLE_KILL != 0,
            fixed_depth: if LOD_KEY_LOW_IS_FIXED_DEPTH { low } else { 0 },
            compare_func: 0,
        }
    }

    /// The key from the C ABI's two words, [`Self::bits`] and
    /// [`Self::compare_func`].
    pub const fn from_words(bits: u64, compare_func: u64) -> LodKey {
        LodKey { compare_func, ..LodKey::from_bits(bits) }
    }

    pub const fn is_none(self) -> bool {
        self.mip_free == 0
            && self.shadow_linear == 0
            && self.mag_switch == 0
            && !self.sample_kill
            && self.ret32 == 0
            && self.cube_noseam == 0
            && self.fixed_depth == 0
            && self.compare_func == 0
    }
}

/// Switch (a) of the sampler-state variants, PowerVR online compiler: a
/// draw whose fragment look-up with exact gradients, or whose shadow
/// look-up, reads a sampler with no mipmap filter takes the fragment shader
/// compiled without the gradients and with the shadow compare on one level
/// ([`LodKey::mip_free`]). 1 on (default), 0 off. Read when a program is
/// first drawn after its link (the program's sensitivity is cached then).
#[no_mangle]
pub static mut shc_lod_mip_variant: i32 = 1;

/// Switch (b): a draw whose explicit-level look-up reads a sampler with
/// mag LINEAR and min NEAREST_MIPMAP_* takes the stage compiled with the
/// c = 0.5 remap ([`LodKey::mag_switch`]), PowerVR and GC7000 online
/// compilers. 1 on (default; host-verified only), 0 off. Read as switch (a).
#[no_mangle]
pub static mut shc_lod_switch_variant: i32 = 1;

/// Set [`shc_lod_mip_variant`] and [`shc_lod_switch_variant`] (a negative
/// value keeps a switch as it is).
#[no_mangle]
pub extern "C" fn shc_set_lod_variants(mip: core::ffi::c_int, switch: core::ffi::c_int) {
    // SAFETY: single-threaded by contract; plain stores of ints.
    unsafe {
        if mip >= 0 {
            core::ptr::addr_of_mut!(shc_lod_mip_variant).write(i32::from(mip != 0));
        }
        if switch >= 0 {
            core::ptr::addr_of_mut!(shc_lod_switch_variant).write(i32::from(switch != 0));
        }
    }
}

/// Are switches (a) and (b) on?
pub fn lod_variants_enabled() -> (bool, bool) {
    // SAFETY: plain reads of ints only the setter writes.
    unsafe {
        (core::ptr::addr_of!(shc_lod_mip_variant).read() != 0, core::ptr::addr_of!(shc_lod_switch_variant).read() != 0)
    }
}

/// The [`LodKey`] the online compile in progress was asked for; set by the
/// online back end around a compile, like [`FS_W_CONSTANT`]. Not a user
/// switch.
static COMPILE_MIP_FREE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static COMPILE_SHADOW_LINEAR: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static COMPILE_MAG_SWITCH: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static COMPILE_SAMPLE_KILL: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static COMPILE_RET32: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static COMPILE_CUBE_NOSEAM: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static COMPILE_FIXED_DEPTH: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static COMPILE_COMPARE_FUNC: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Set the compile's [`LodKey`]; returns the old one for the caller to put
/// back.
pub fn set_compile_lod_key(k: LodKey) -> LodKey {
    use core::sync::atomic::Ordering::Relaxed;
    LodKey {
        mip_free: COMPILE_MIP_FREE.swap(k.mip_free, Relaxed),
        shadow_linear: COMPILE_SHADOW_LINEAR.swap(k.shadow_linear, Relaxed),
        mag_switch: COMPILE_MAG_SWITCH.swap(k.mag_switch, Relaxed),
        sample_kill: COMPILE_SAMPLE_KILL.swap(k.sample_kill, Relaxed),
        ret32: COMPILE_RET32.swap(k.ret32, Relaxed),
        cube_noseam: COMPILE_CUBE_NOSEAM.swap(k.cube_noseam, Relaxed),
        fixed_depth: COMPILE_FIXED_DEPTH.swap(k.fixed_depth, Relaxed),
        compare_func: COMPILE_COMPARE_FUNC.swap(k.compare_func, Relaxed),
    }
}

/// The compile's [`LodKey`].
pub fn compile_lod_key() -> LodKey {
    use core::sync::atomic::Ordering::Relaxed;
    LodKey {
        mip_free: COMPILE_MIP_FREE.load(Relaxed),
        shadow_linear: COMPILE_SHADOW_LINEAR.load(Relaxed),
        mag_switch: COMPILE_MAG_SWITCH.load(Relaxed),
        sample_kill: COMPILE_SAMPLE_KILL.load(Relaxed),
        ret32: COMPILE_RET32.load(Relaxed),
        cube_noseam: COMPILE_CUBE_NOSEAM.load(Relaxed),
        fixed_depth: COMPILE_FIXED_DEPTH.load(Relaxed),
        compare_func: COMPILE_COMPARE_FUNC.load(Relaxed),
    }
}

/// The V3D's render-target key of the program compile in progress: bit n,
/// render target n is a 32-bit float target (R32F, RG32F, RGBA32F), and the
/// fragment shader writes its float output there as 32-bit TLB words (Mesa's
/// `f32_color_rb` key, gallium/drivers/v3d/v3d_program.c:683-686; the
/// compiler's `rt_f32`, `online::v3d::chain::compile_program_rt`). Set by
/// the online back end around the link of a draw-time variant
/// (`online::backend::v3d_rt_variant`), like the [`LodKey`] above; 0
/// everywhere else, and then the program is the plain link's, word for word.
/// Not a user switch, and not part of [`LodKey::bits`]: the V3D back end
/// asks for the variant itself, from the formats of the draw's targets.
static COMPILE_RT_F32: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// Set the compile's 32-bit float render-target key ([`COMPILE_RT_F32`]);
/// returns the old one for the caller to put back.
pub fn set_compile_rt_f32(mask: u8) -> u8 {
    COMPILE_RT_F32.swap(mask, core::sync::atomic::Ordering::Relaxed)
}

/// The compile's 32-bit float render-target key ([`COMPILE_RT_F32`]).
pub fn compile_rt_f32() -> u8 {
    COMPILE_RT_F32.load(core::sync::atomic::Ordering::Relaxed)
}

/// The V3D's dropped render-target key of the program compile in progress:
/// bit n, the draw has no attachment slot for render target n, and the
/// fragment shader leaves its output out: no TLB write and none of the code
/// that only fed it (ES 3.0 4.2.1 drops a write with no draw buffer; Mesa's
/// `fs_key->cbufs`, gallium/drivers/v3d/v3d_program.c:635-644, read in
/// nir_to_vir.c `vir_emit_tlb_color_write`). Set by the online back end
/// around the link of a draw-time variant (`online::backend::v3d_rt_variant`)
/// beside [`COMPILE_RT_F32`]; 0 everywhere else, and then the program is the
/// plain link's, word for word.
static COMPILE_RT_DROP: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// Set the compile's dropped render-target key ([`COMPILE_RT_DROP`]);
/// returns the old one for the caller to put back.
pub fn set_compile_rt_drop(mask: u8) -> u8 {
    COMPILE_RT_DROP.swap(mask, core::sync::atomic::Ordering::Relaxed)
}

/// The compile's dropped render-target key ([`COMPILE_RT_DROP`]).
pub fn compile_rt_drop() -> u8 {
    COMPILE_RT_DROP.load(core::sync::atomic::Ordering::Relaxed)
}

/// The V3D's alpha-to-coverage key of the program compile in progress: the
/// draw is into a 4x target with GL_SAMPLE_ALPHA_TO_COVERAGE on, and the
/// fragment shader turns render target 0's alpha into a coverage mask and
/// ANDs it into the multisample flags, `SETMSF(MSF & FTOC(alpha))` (Mesa's
/// `fs_key->sample_alpha_to_coverage`, set with `msaa` in
/// gallium/drivers/v3d/v3d_program.c:615-617 and read in nir_to_vir.c
/// emit_frag_end:2054-2063, Mesa 26.2.1). Set by the online back end around
/// the link of a draw-time variant (`online::backend::v3d_rt_variant`)
/// beside [`COMPILE_RT_F32`]; false everywhere else, and then the program is
/// the plain link's, word for word.
static COMPILE_A2C: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Set the compile's alpha-to-coverage key ([`COMPILE_A2C`]); returns the
/// old one for the caller to put back.
pub fn set_compile_a2c(on: bool) -> bool {
    COMPILE_A2C.swap(on, core::sync::atomic::Ordering::Relaxed)
}

/// The compile's alpha-to-coverage key ([`COMPILE_A2C`]).
pub fn compile_a2c() -> bool {
    COMPILE_A2C.load(core::sync::atomic::Ordering::Relaxed)
}

/// The program glLinkProgram is linking captures vertex outputs by
/// transform feedback (ES 3.0 2.15): set by the GL core around its
/// `compile_vs_linked` calls (gl/program.rs), false everywhere else. The
/// PowerVR's link then keeps every varying the vertex shader writes (the
/// online back end's `pvr_vs_for_fragment`): the capture runs the vertex
/// shader on the CPU (gl/tf_capture.rs) and reads the program's vertex
/// record for the samplers and uniforms the captured values use, which a
/// dropped varying would take out of it.
static LINK_CAPTURES: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Set [`LINK_CAPTURES`]; returns the old value for the caller to put back.
pub fn set_link_captures(on: bool) -> bool {
    LINK_CAPTURES.swap(on, core::sync::atomic::Ordering::Relaxed)
}

/// [`LINK_CAPTURES`].
pub fn link_captures() -> bool {
    LINK_CAPTURES.load(core::sync::atomic::Ordering::Relaxed)
}

/* ---- vertex-input variants (ShcBackend::vertex_variant) ------------------- */

/// The source format of one vertex attribute array, as the vertex stage
/// decodes it from the raw words the vertex fetch moved into its input
/// registers (issue #29188). Mesa's pvr driver does the same: the PDS DMAs
/// the element's bytes as dwords and the shader unpacks them
/// (`pco_nir_pvfio.c`, `pco_nir_pvi` / `unpack_from_format`). One byte a
/// location in a [`VtxKey`]:
///
/// - bits 0..3, the type: one of the `VTX_*` constants below, 0 for an
///   input read as the float32 words it is (the plain program);
/// - bits 4..5, the array's size (components) less one;
/// - bit 6, normalized (glVertexAttribPointer's `normalized`);
/// - bit 7, integer (glVertexAttribIPointer: the value as an integer, not
///   converted to float).
///
/// The meaning of each type is the GL core's CPU conversion
/// (`gl::draw::attrib_row`), which stays the oracle: ES 3.0 2.1.6 for the
/// integer types and the packed ones, 2.1.2 for GL_HALF_FLOAT, GL_FIXED as
/// a 16.16 fixed-point value; a component the array does not supply reads
/// 0, and the fourth 1 (1.0, or 1 for an integer array).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VtxFormat(pub u8);

/// [`VtxFormat`] types.
pub const VTX_BYTE: u8 = 1;
pub const VTX_UBYTE: u8 = 2;
pub const VTX_SHORT: u8 = 3;
pub const VTX_USHORT: u8 = 4;
pub const VTX_INT: u8 = 5;
pub const VTX_UINT: u8 = 6;
pub const VTX_FIXED: u8 = 7;
pub const VTX_HALF: u8 = 8;
/// GL_FLOAT with fewer components than the input reads.
pub const VTX_FLOAT: u8 = 9;
pub const VTX_INT_2_10_10_10: u8 = 10;
pub const VTX_UINT_2_10_10_10: u8 = 11;

impl VtxFormat {
    /// The plain float32 input.
    pub const NONE: VtxFormat = VtxFormat(0);

    /// The format of `size` (1..=4) components of type `kind`.
    pub const fn new(kind: u8, size: u8, normalized: bool, integer: bool) -> VtxFormat {
        let size = if size == 0 {
            1
        } else if size > 4 {
            4
        } else {
            size
        };
        VtxFormat((kind & 0xf) | ((size - 1) << 4) | if normalized { 0x40 } else { 0 } | if integer { 0x80 } else { 0 })
    }

    pub const fn kind(self) -> u8 {
        self.0 & 0xf
    }

    pub const fn size(self) -> u8 {
        ((self.0 >> 4) & 3) + 1
    }

    pub const fn normalized(self) -> bool {
        self.0 & 0x40 != 0
    }

    pub const fn integer(self) -> bool {
        self.0 & 0x80 != 0
    }

    pub const fn is_none(self) -> bool {
        self.kind() == 0
    }

    /// The bytes one element occupies in the array: `size` components of
    /// the type, or the one word of a packed type.
    pub const fn element_bytes(self) -> u32 {
        let size = self.size() as u32;
        match self.kind() {
            VTX_BYTE | VTX_UBYTE => size,
            VTX_SHORT | VTX_USHORT | VTX_HALF => 2 * size,
            VTX_INT_2_10_10_10 | VTX_UINT_2_10_10_10 => 4,
            _ => 4 * size,
        }
    }

    /// The dwords the vertex fetch moves for one element: the element's
    /// bytes rounded up to whole dwords (Mesa's
    /// `DIV_ROUND_UP(util_format_get_blocksize(format), 4)`), at most 4.
    pub const fn dwords(self) -> u32 {
        self.element_bytes().div_ceil(4)
    }
}

/// The vertex-input key of a vertex shader: the [`VtxFormat`] of each
/// attribute location 0..15 (the GL core keys no other:
/// `MAX_VERTEX_ATTRIBS`). A location whose format is [`VtxFormat::NONE`]
/// reads its input registers as float32 words, as every program does
/// without a key. The C ABI carries it as two `uint64_t` ([`Self::words`]):
/// locations 0..7 in the first, a byte each from bit 0, 8..15 in the
/// second.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct VtxKey {
    pub fmt: [u8; 16],
}

impl VtxKey {
    pub const NONE: VtxKey = VtxKey { fmt: [0; 16] };

    pub const fn is_none(self) -> bool {
        let mut i = 0;
        while i < 16 {
            if self.fmt[i] & 0xf != 0 {
                return false;
            }
            i += 1;
        }
        true
    }

    /// The format at `location` ([`VtxFormat::NONE`] past 15).
    pub const fn at(self, location: u8) -> VtxFormat {
        if location >= 16 {
            return VtxFormat::NONE;
        }
        VtxFormat(self.fmt[location as usize])
    }

    /// Key `location` with `f` (nothing past 15).
    pub fn set(&mut self, location: u8, f: VtxFormat) {
        if let Some(b) = self.fmt.get_mut(usize::from(location)) {
            *b = f.0;
        }
    }

    /// The C ABI's two words.
    pub fn words(self) -> [u64; 2] {
        let lo: [u8; 8] = self.fmt[..8].try_into().unwrap_or([0; 8]);
        let hi: [u8; 8] = self.fmt[8..].try_into().unwrap_or([0; 8]);
        [u64::from_le_bytes(lo), u64::from_le_bytes(hi)]
    }

    /// [`Self::words`] read back.
    pub fn from_words(lo: u64, hi: u64) -> VtxKey {
        let mut fmt = [0u8; 16];
        fmt[..8].copy_from_slice(&lo.to_le_bytes());
        fmt[8..].copy_from_slice(&hi.to_le_bytes());
        VtxKey { fmt }
    }
}

/// The [`VtxKey`] of the online compile in progress; set by the online back
/// end around a compile, as the [`LodKey`] is. Not a user switch.
static COMPILE_VTX_KEY: [core::sync::atomic::AtomicU64; 2] =
    [core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0)];

/// Set the compile's [`VtxKey`]; returns the old one for the caller to put
/// back.
pub fn set_compile_vtx_key(k: VtxKey) -> VtxKey {
    use core::sync::atomic::Ordering::Relaxed;
    let [lo, hi] = k.words();
    VtxKey::from_words(COMPILE_VTX_KEY[0].swap(lo, Relaxed), COMPILE_VTX_KEY[1].swap(hi, Relaxed))
}

/// The compile's [`VtxKey`].
pub fn compile_vtx_key() -> VtxKey {
    use core::sync::atomic::Ordering::Relaxed;
    VtxKey::from_words(COMPILE_VTX_KEY[0].load(Relaxed), COMPILE_VTX_KEY[1].load(Relaxed))
}

/// Words of a stage's uniform array a [`UniKey`] can hold.
pub const UNI_KEY_WORDS: usize = 4;

/// The values of a few words of a stage's uniform array that a shader is
/// compiled for (issue #29236): each word, a dword offset in the stage's
/// flat uniform array (`ShcUniform::dword_off` plus the lane; a block
/// member's row too), reads as the constant here, so a branch on it folds
/// (`online::dead_branch`). The words are the ones the shader's own
/// [`online::backend::uniform_sensitivity`] named, in its order; a bool is
/// keyed as its array holds it (0 or `UNIFORM_TRUE`). An empty key (`n`
/// 0) is a compile of the shader as it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct UniKey {
    /// Words in use, at most [`UNI_KEY_WORDS`].
    pub n: u8,
    pub dword: [u16; UNI_KEY_WORDS],
    pub value: [u32; UNI_KEY_WORDS],
}

impl UniKey {
    pub const NONE: UniKey = UniKey { n: 0, dword: [0; UNI_KEY_WORDS], value: [0; UNI_KEY_WORDS] };

    pub const fn is_none(&self) -> bool {
        self.n == 0
    }

    /// The value the key gives word `dword`, if it keys it.
    pub fn value_of(&self, dword: u16) -> Option<u32> {
        let n = usize::from(self.n).min(UNI_KEY_WORDS);
        self.dword[..n].iter().position(|&d| d == dword).map(|k| self.value[k])
    }

    /// The key's bytes, for a record key: each word and its value, little
    /// endian.
    pub fn bytes(&self) -> [u8; 6 * UNI_KEY_WORDS + 1] {
        let mut b = [0u8; 6 * UNI_KEY_WORDS + 1];
        b[0] = self.n;
        for k in 0..usize::from(self.n).min(UNI_KEY_WORDS) {
            b[1 + 6 * k..3 + 6 * k].copy_from_slice(&self.dword[k].to_le_bytes());
            b[3 + 6 * k..7 + 6 * k].copy_from_slice(&self.value[k].to_le_bytes());
        }
        b
    }
}

/// [`set_compile_const_regs`] with no budget of its own: the stage may take
/// the GC7000's whole constant file, as every compile but a link's does.
pub const CONST_REGS_FILE: u16 = u16::MAX;

/// The constant registers the GC7000 compile in progress may take
/// (select.rs `select_from`): [`CONST_REGS_FILE`], or what the link leaves
/// a stage of the file the two stages share (online/backend.rs
/// `link_checked`, `vs_for_constant_file`; docs/notes/gc-uniform-budget.md).
/// Set by the online back end around a compile. Not a user switch.
static COMPILE_CONST_REGS: core::sync::atomic::AtomicU16 = core::sync::atomic::AtomicU16::new(CONST_REGS_FILE);

/// Set the compile's constant register budget; returns the old one for the
/// caller to put back.
pub fn set_compile_const_regs(n: u16) -> u16 {
    COMPILE_CONST_REGS.swap(n, core::sync::atomic::Ordering::Relaxed)
}

/// The compile's constant register budget ([`CONST_REGS_FILE`]: none).
pub fn compile_const_regs() -> u16 {
    COMPILE_CONST_REGS.load(core::sync::atomic::Ordering::Relaxed)
}

/// The [`UniKey`] of the online compile in progress; set by the online back
/// end around a compile, as the [`VtxKey`] is. Not a user switch.
static COMPILE_UNI_KEY: crate::util::Global<UniKey> = crate::util::Global::new(UniKey::NONE);

/// Set the compile's [`UniKey`]; returns the old one for the caller to put
/// back.
pub fn set_compile_uni_key(k: UniKey) -> UniKey {
    // SAFETY: single-threaded by contract.
    core::mem::replace(unsafe { COMPILE_UNI_KEY.get() }, k)
}

/// The compile's [`UniKey`].
pub fn compile_uni_key() -> UniKey {
    // SAFETY: single-threaded by contract.
    *unsafe { COMPILE_UNI_KEY.get() }
}

/// The fragment shader's packed varying rows of the online compile in
/// progress (GC7000, [`viv_rows::VivRows`]); set by the online back end
/// around a compile, as the [`UniKey`] is. Not a user switch.
static COMPILE_VIV_ROWS: crate::util::Global<viv_rows::VivRows> = crate::util::Global::new(viv_rows::VivRows::NONE);

/// Set the compile's [`viv_rows::VivRows`]; returns the old one for the
/// caller to put back.
pub fn set_compile_viv_rows(r: viv_rows::VivRows) -> viv_rows::VivRows {
    // SAFETY: single-threaded by contract.
    core::mem::replace(unsafe { COMPILE_VIV_ROWS.get() }, r)
}

/// The compile's [`viv_rows::VivRows`].
pub fn compile_viv_rows() -> viv_rows::VivRows {
    // SAFETY: single-threaded by contract.
    *unsafe { COMPILE_VIV_ROWS.get() }
}

/// The uniform blocks of `sh`: empty -- never an error -- for a shader of
/// the offline tables, and in a build without the online
/// compiler.
pub fn uniform_blocks(sh: &ShcShader) -> ShcBlocks {
    #[cfg(feature = "shaderc-online")]
    {
        online::backend::blocks_of(sh)
    }
    /* without the compiler, a precompiled row's (the compiler made it) */
    #[cfg(not(feature = "shaderc-online"))]
    {
        precompiled::view(sh).map_or(ShcBlocks::EMPTY, |r| r.blocks)
    }
}

/// The ES 3.00 fragment outputs of `sh`, as glGetFragDataLocation reads
/// them ([`ShcFragOutput`]): from our compiler's record or precompiled row
/// ([`uniform_blocks`]). Empty for a vertex shader, for an ES 1.00 one and
/// for an offline table shader (the Mesa reference), whose outputs are not
/// known.
pub fn fragment_outputs(sh: &ShcShader) -> &'static [ShcFragOutput] {
    uniform_blocks(sh).outputs
}

/// Whether `sh`'s code reads its uniform-block members in place, from the
/// ranges bound to its blocks, and if so, the dwords of its flat uniform
/// array the code reads: the draw then copies no member into the array,
/// hands over no more of it than these, and hands over the bound ranges
/// instead (`GlesDraw::vs_ubos`). `None` for every other shader: its code
/// reads the member rows of the flat array, which the GL core fills from
/// the bound ranges at each draw.
///
/// - The PowerVR's online compiler: its record says so
///   (`UboRecord::array_dwords`, docs/notes/pvr-ubo-memory-load.md §9).
/// - The GC7000: every shader that declares a uniform block, whether our
///   compiler made it now or made the precompiled row; the dwords are its
///   `uniform_sh_dwords` (`codegen::array_dwords`,
///   docs/notes/gc-ubo-const-limit.md §9).
pub fn block_reads_in_place(sh: &ShcShader) -> Option<u16> {
    #[cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "gpu-mali")))]
    {
        online::backend::pvr_ubo_record(sh).map(|r| r.array_dwords)
    }
    #[cfg(feature = "gpu-vivante")]
    {
        if uniform_blocks(sh).blocks.is_empty() {
            None
        } else {
            Some(sh.uniform_sh_dwords)
        }
    }
    #[cfg(not(any(
        all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "gpu-mali")),
        feature = "gpu-vivante"
    )))]
    {
        let _ = sh;
        None
    }
}

/// The whole name of row `row` of a list whose fixed field is `field`:
/// the record's [`ShcLongName`] when the field could not hold the name,
/// else the field's bytes, which then are the name whole (the writer,
/// `util::set_name`, stores every name shorter than the field's last byte
/// in full). A table shader (the Mesa reference) has no record: its
/// generator refuses a name its field cannot hold
/// (`tools/yakogl-tools/src/emit.rs`), so its fields are whole.
fn whole_name<'s>(list: &'static [ShcLongName], row: usize, field: &'s [c_char]) -> &'s [u8] {
    match ShcNames::find(list, row) {
        Some(n) => n.name.as_bytes(),
        None => crate::util::name_bytes(field),
    }
}

/// The names `sh`'s record keeps beside its fixed fields ([`ShcNames`]):
/// empty for a table shader and for a shader whose names all fit.
pub fn long_names(sh: &ShcShader) -> ShcNames {
    uniform_blocks(sh).names
}

/// Row `k` of `sh`'s uniform table as the source names it, whatever its
/// length: the 64-byte [`ShcUniform::name`] field holds 63 characters, and
/// the record of a shader our compiler made keeps the whole name of every
/// row the field cannot hold ([`ShcNames::uniforms`]), a precompiled row
/// too, so a build without the online compiler answers the same. Empty for
/// a `k` the table has no row at.
///
/// The GL core names, matches and reports uniform rows through this, never
/// through the field (docs/notes/reflection-long-names.md).
pub fn uniform_row_name(sh: &ShcShader, k: usize) -> &[u8] {
    match sh.uniform_table().get(k) {
        Some(u) => whole_name(long_names(sh).uniforms, k, &u.name),
        None => &[],
    }
}

/// Row `i` of `sh`'s varyings (vertex outputs, fragment inputs) as the
/// source names it ([`uniform_row_name`]'s rule); empty for an unnamed row
/// (a matrix's later column) and for an `i` past `num_varyings`. The link
/// pairs the two stages on this, never on the 32-byte field.
pub fn varying_name(sh: &ShcShader, i: usize) -> &[u8] {
    match sh.varyings[..usize::from(sh.num_varyings).min(sh.varyings.len())].get(i) {
        Some(v) => whole_name(long_names(sh).varyings, i, &v.name),
        None => &[],
    }
}

/// Row `i` of `sh`'s attributes as the source names it ([`varying_name`]).
pub fn attrib_name(sh: &ShcShader, i: usize) -> &[u8] {
    match sh.attribs[..usize::from(sh.num_attribs).min(sh.attribs.len())].get(i) {
        Some(a) => whole_name(long_names(sh).attribs, i, &a.name),
        None => &[],
    }
}

/// The attribute row `i`'s index in the source's declarations, for the
/// link's map ([`ShcAttribBinding::decl`]): known for a row whose name the
/// field cannot hold, [`SHC_ATTRIB_NO_DECL`] for every other (its field
/// names it whole).
pub fn attrib_decl(sh: &ShcShader, i: usize) -> u8 {
    ShcNames::find(long_names(sh).attribs, i).map_or(SHC_ATTRIB_NO_DECL, |n| n.decl)
}

/// The declared attributes of a vertex shader whose layout waits for the
/// link (`ShcShader::declared`, `layout_at_link`); empty for every other.
pub fn declared(sh: &ShcShader) -> &[ShcAttribBinding] {
    if sh.declared.is_null() {
        return &[];
    }
    // SAFETY: the compile's list of num_declared entries, kept with the shader.
    unsafe { core::slice::from_raw_parts(sh.declared, usize::from(sh.num_declared)) }
}

/// Entry `i` of `sh`'s declared attributes ([`declared`]) as the source
/// names it ([`varying_name`]).
pub fn declared_name(sh: &ShcShader, i: usize) -> &[u8] {
    match declared(sh).get(i) {
        Some(d) => whole_name(long_names(sh).declared, i, &d.name),
        None => &[],
    }
}

/// GC7000: input register row `i` (`ShcViv::in_`) as the source names it
/// ([`varying_name`]).
#[cfg(feature = "gpu-vivante")]
pub fn viv_in_name(sh: &ShcShader, i: usize) -> &[u8] {
    match sh.viv.in_[..usize::from(sh.viv.num_in).min(SHC_VIV_MAX_IO)].get(i) {
        Some(io) => whole_name(long_names(sh).viv_in, i, &io.name),
        None => &[],
    }
}

/// GC7000: output register row `i` (`ShcViv::out`) as the source names it
/// ([`varying_name`]).
#[cfg(feature = "gpu-vivante")]
pub fn viv_out_name(sh: &ShcShader, i: usize) -> &[u8] {
    match sh.viv.out[..usize::from(sh.viv.num_out).min(SHC_VIV_MAX_IO)].get(i) {
        Some(io) => whole_name(long_names(sh).viv_out, i, &io.name),
        None => &[],
    }
}

/// Whether the in-process (online) compiler made `sh`. Its uniform rows are
/// one per array, element by element (`s[1].b[0].b`, the member's own
/// array), never the offline table's per-member flattening of an array of
/// structs (`A.B[0].C` standing for every element), and the GL core must
/// not read them as that (`program::build_locations`).
pub fn is_online(sh: &ShcShader) -> bool {
    #[cfg(feature = "shaderc-online")]
    {
        online::backend::is_ours(sh)
    }
    /* without the compiler, a precompiled row: the compiler made it, at
     * build time, with the same uniform rows */
    #[cfg(not(feature = "shaderc-online"))]
    {
        precompiled::view(sh).is_some()
    }
}

/// The shader back end of this build (`extern const struct shc_backend *g_shaderc;`).
/* The initialiser decides what the linker must keep. Naming the offline back
 * end here is what pulls the whole table into an image, so only a build that
 * asked for the Mesa reference as its table starts there; every other starts
 * at the in-process compiler. */
#[cfg(mesa_reference)]
#[no_mangle]
pub static mut g_shaderc: *const ShcBackend = &offline::SHC_OFFLINE;
/// See above: with no table there is nothing to fall back to, so the
/// in-process compiler is the back end from the first call.
#[cfg(all(not(mesa_reference), feature = "shaderc-online"))]
#[no_mangle]
pub static mut g_shaderc: *const ShcBackend = &online::SHC_ONLINE;
/// An image with neither: the precompiled shaders are the whole back end.
#[cfg(all(not(mesa_reference), not(feature = "shaderc-online"), feature = "precompiled-shaders"))]
#[no_mangle]
pub static mut g_shaderc: *const ShcBackend = &precompiled::SHC_PRECOMPILED;

/// The active shader back end.
///
/// With `shaderc-online` compiled in, the first call installs the in-process
/// compiler ([`online::select_once`]). Without it this is the table.
#[inline]
pub fn backend() -> Option<&'static ShcBackend> {
    #[cfg(feature = "shaderc-online")]
    online::select_once();
    // SAFETY: g_shaderc is null or points at a static table.
    unsafe { g_shaderc.as_ref() }
}

/// The GL core keeps one more copy of a compiled shader: the shader object's,
/// a program's snapshot at link, or a blend variant's.
///
/// Every copy the GL core keeps is paired with one [`release_shader`]. The
/// in-process compiler counts them: its output lives in a bounded region
/// that must be given back. It recognises its own shaders by where `priv`
/// points, so this is safe to call on any shader whichever back end is
/// current: the table's live in the image and own nothing.
#[inline]
pub fn retain_shader(sh: &ShcShader) {
    #[cfg(feature = "shaderc-online")]
    online::backend::retain(sh);
    let _ = sh;
}

/// The GL core lets go of one copy of a compiled shader (see
/// [`retain_shader`]). A zeroed `ShcShader` is nothing to release.
#[inline]
pub fn release_shader(sh: &ShcShader) {
    #[cfg(feature = "shaderc-online")]
    online::backend::release(sh);
    let _ = sh;
}

/* ---- 128-bit plane-join variants (GC7000, docs/notes/gc-128bit-texture-sampling.md) */

/// The per-draw key of a GC7000 stage's 128-bit look-ups: which bindings
/// hold an RGBA32F/UI/I texture as two G32R32 planes, and the slot of each
/// one's B,A plane.
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
pub use online::vivante::wide128::Planes as Wide128Planes;

/// The bindings of `sh` whose look-ups a 128-bit plane key would change
/// (bit `b`: binding `b`); 0 for a shader with none or one the in-process
/// compiler did not make. Asked once per linked program, as
/// `lod_sensitivity` is. The call contract is
/// [`online::backend::wide128_sensitivity`]'s.
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
pub fn wide128_sensitivity(sh: &ShcShader) -> u32 {
    online::backend::wide128_sensitivity(sh)
}

/// A stage's plane key for one draw: of the bindings in `sense` (its
/// [`wide128_sensitivity`]), those whose `companion[b]` is `Some(slot)`
/// ([`online::backend::wide128_planes`]). Empty when nothing is keyed.
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
pub fn wide128_planes(sense: u32, companion: &[Option<u8>]) -> Wide128Planes {
    online::backend::wide128_planes(sense, companion)
}

/// `sh` compiled again under the plane key `planes` and the sampler-state
/// key `lod`: 0 and `*out` filled, released by the caller with
/// [`release_shader`], or < 0 and a NUL-terminated line in `log`
/// ([`VARIANT_NO_ROOM`] when the compiler had no room now). An empty
/// `planes` is `sampler_variant(sh, lod)` exactly (`lod` 0: a copy of `sh`).
/// The compile's key is put back after the call. A fragment result is
/// linked by the caller as a sampler variant is
/// ([`online::backend::wide128_variant`]).
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
pub fn wide128_variant(
    sh: &ShcShader,
    planes: Wide128Planes,
    lod: LodKey,
    out: &mut ShcShader,
    log: &mut [c_char],
) -> i32 {
    online::backend::wide128_variant(sh, planes, lod, out, log)
}

/// `sh` compiled with the colour outputs on the targets of `rt` split into
/// their two plane stores ([`online::backend::rt_planes_variant`]). An empty
/// key is `sampler_variant(sh, lod)` exactly. The GL core reaches it through
/// [`wide128_rt_variant`].
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
pub fn rt_planes_variant(
    sh: &ShcShader,
    rt: online::vivante::wide128_rt::RtPlanes,
    lod: LodKey,
    out: &mut ShcShader,
    log: &mut [c_char],
) -> i32 {
    online::backend::rt_planes_variant(sh, rt, lod, out, log)
}

/// A fragment shader compiled with both its 128-bit sampler plane key
/// `planes` and its render-target plane key `rt` set
/// ([`online::backend::wide128_rt_variant`]). An empty `rt` is
/// [`wide128_variant`] exactly, an empty `planes` [`rt_planes_variant`].
#[cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]
pub fn wide128_rt_variant(
    sh: &ShcShader,
    planes: Wide128Planes,
    rt: online::vivante::wide128_rt::RtPlanes,
    lod: LodKey,
    out: &mut ShcShader,
    log: &mut [c_char],
) -> i32 {
    online::backend::wide128_rt_variant(sh, planes, rt, lod, out, log)
}

/* ---- the offline table's row types (blobs.rs is generated) ---------------- */

/// One precompiled shader: the SHA-256 of its GLSL source, the stage, and the
/// fully populated [`ShcShader`] (USC dwords + wiring metadata).
pub struct ShcBlob {
    pub sha256: [u8; 32],
    /// Source basename, for logs. NUL-terminated, so that
    /// [`shc_shader_source_name`] can hand C a `const char *` into the table
    /// (use [`ShcBlob::source_name`] on this side).
    pub name: &'static str,
    pub stage: u32,
    /// FS: the `shc_blend_key` this variant was built for (0 = none).
    pub blend_key: u32,
    pub shader: ShcShader,
}

impl ShcBlob {
    /// The source basename without the trailing NUL.
    pub fn source_name(&self) -> &'static str {
        match self.name.as_bytes().iter().position(|&b| b == 0) {
            Some(n) => &self.name[..n],
            None => self.name,
        }
    }
}

// SAFETY: the raw pointers in `shader` point at immutable statics.
unsafe impl Sync for ShcBlob {}

/// The offline table's row behind a compiled shader: `Some` only when its
/// `priv` points at a row of this build's table (what the offline back end
/// sets). Another back end's `priv` is its own: the in-process compiler's
/// points at its record in the keep region, which read as a table row gave
/// a name pointer of whatever bytes were there (a crash in the backend's
/// debug log, the first draw of an online image with `gl_debug=1`).
pub fn table_row_of(sh: &ShcShader) -> Option<&'static ShcBlob> {
    #[cfg(mesa_reference)]
    {
        let rows: &'static [ShcBlob] = &mesa_reference::SHC_BLOB_TABLE[..];
        let size = core::mem::size_of::<ShcBlob>();
        let off = (sh.priv_ as usize).checked_sub(rows.as_ptr() as usize)?;
        if off % size == 0 {
            return rows.get(off / size);
        }
    }
    let _ = sh;
    None
}

/// The source basename behind a compiled shader ("" when it is not a row of
/// the offline table: see [`table_row_of`]).
pub fn shader_source_name(sh: &ShcShader) -> &'static str {
    table_row_of(sh).map_or("", |b| b.source_name())
}

/// `shc_shader_source_name()`: the same for C, as a `const char *` into the
/// table (the empty string when the shader did not come from it).
///
/// # Safety
/// `sh` is null or a compiled shader this library handed out.
#[no_mangle]
pub unsafe extern "C" fn shc_shader_source_name(sh: *const ShcShader) -> *const c_char {
    // SAFETY: the caller's contract.
    let name = match unsafe { sh.as_ref() } {
        Some(sh) => shader_source_name_c(sh),
        None => "\0",
    };
    name.as_ptr() as *const c_char
}

/// The NUL-terminated table name behind `sh` ("\0" when there is none).
fn shader_source_name_c(sh: &ShcShader) -> &'static str {
    match table_row_of(sh) {
        Some(b) if b.name.as_bytes().last() == Some(&0) => b.name,
        _ => "\0",
    }
}

/// One link a precompiled table recorded (`SHC_PRECOMPILED_LINKS`,
/// yakogl-precompile): the program's vertex shader and fragment shader by
/// record key, and the record key of the fragment shader the link left in the
/// program -- the same as `fs` when it substituted nothing, another row when
/// it compiled the fragment shader again (a varying the vertex shader never
/// writes read as 0, or for a constant `gl_Position.w`). The link verdict
/// without the front end: `shaderc::precompiled`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ShcPrecompiledLink {
    pub vs: [u8; 32],
    pub fs: [u8; 32],
    /// The fragment shader's blend key (a variant is linked as its base).
    pub fs_blend_key: u32,
    pub linked_fs: [u8; 32],
}

/// The GLSL text a blob was built from, by source basename: what an
/// application must pass to glShaderSource byte for byte on an offline-only
/// target (`gles_offline_shader_source`). `text` ends in a NUL.
pub struct ShcSource {
    pub name: &'static str,
    pub text: &'static str,
}

/* ---- the precompiled table's row types (yakogl-precompile writes them) ---- */

/// What every record of one compile agrees on: its reflection. A precompiled
/// table holds one per compile, not one per row. A compile is a source, its
/// stage, and whether it left its attribute layout to the link
/// ([`ShcPrecompiledRow::layout_at_link`]), which is why a source can have two:
/// a vertex shader that defers is compiled once with no layout and again with
/// the link's map, and the two records differ exactly on the layout, which the
/// row holds.
///
/// A [`ShcShader`] is one of these plus a [`ShcPrecompiledRow`], and
/// [`precompiled::materialize`](precompiled::materialize) is the only thing
/// that joins them, so the tier and the proof read the same fields. What
/// proves the split loses nothing: `yakogl-precompile` refuses a compile whose
/// rows disagree on a field stored here (its own compile of the source says
/// it once), and the library's test compares every row and every variant the
/// table recorded against what the compiler makes of it with the table out of
/// the way ([`precompiled::materialize`](precompiled::materialize) included).
#[derive(Clone, Copy)]
pub struct ShcPrecompiledReflection {
    /// The lists below hold the source's own entries, unpadded; a
    /// [`ShcShader`] gets the fixed array of [`ShcShader::varyings`] and its
    /// count is this length.
    pub varyings: &'static [ShcVarying],
    pub uniforms: &'static [ShcUniform],
    pub uses_w: u8,
    pub uses_discard: u8,
    pub reads_front_facing: u8,
    pub meta_off: u16,
    pub fs_front_face_off1: u16,
    pub vs_output_size: u8,
    pub vs_psize_off: u8,
    pub vs_vertex_id_reg1: u8,
    pub vs_instance_id_reg1: u8,
    pub uniform_sh_dwords: u16,
    pub uses_pntc: u8,
    pub uses_z: u8,
    pub fragcoord_ytf_off1: u16,
    pub native_cube: u8,
    pub writes_depth: u8,
    /// The source's uniform blocks: what its `uniform` declarations are, which
    /// no variant of it changes.
    pub blocks: ShcBlocks,
}

/// One row of a precompiled table: the variant. Its code and the wiring that
/// differs between a source's variants; everything else the source's
/// [`ShcPrecompiledReflection`] already says.
#[derive(Clone, Copy)]
pub struct ShcPrecompiledRow {
    /// Its source: an index into `SHC_PRECOMPILED_SOURCES` (what the table's
    /// `SHC_PRECOMPILED_SOURCE` column used to be).
    pub source: u16,
    /// What the compiler made of this row's compile, shared by all of that
    /// compile's rows ([`ShcPrecompiledReflection`]).
    pub reflection: &'static ShcPrecompiledReflection,
    pub stage: u32,
    /// The identity [`precompiled::find`](precompiled::find) matches: FS, the
    /// `shc_blend_key` this variant was built for (0 = none).
    pub blend_key: u32,
    /// What the compiler wrote in the shader it made ([`ShcShader::blend_key`]),
    /// which [`precompiled::materialize`](precompiled::materialize) hands out.
    /// Not always the number above: the PowerVR records the variant's key
    /// there, the GC7000 leaves it 0 and puts the flip in its wiring, so a row
    /// carries both.
    pub shader_blend_key: u32,
    pub usc: &'static [u32],
    pub temps: u16,
    pub num_outputs: u8,
    /// The targets the program stores to tile buffers, and the shared
    /// register of the first buffer's address pair. Per row, not per source:
    /// the PowerVR's plain variant of a three-output shader writes three
    /// RGBA8 registers, its RGBA16F variant spills the third target.
    pub num_tile_buffers: u8,
    pub tile_buffer_sh: u16,
    pub uniform_dwords: u16,
    pub uses_fbfetch: u8,
    pub blend_consts_off: u8,
    /// The vertex attribute layout the record was compiled with, and whether
    /// the compile left it to the link. Per row, not per source: the GC7000
    /// compiles a vertex shader that declares more than its 16 attribute
    /// registers deferred (`layout_at_link` set, `attribs` empty, `declared`
    /// filled with no location) and compiles the same source again with the
    /// locations the link makes (`attribs` filled, `declared` empty), so one
    /// source has two records that differ here, and [`crate::gl`] reads all
    /// three to decide whether a program must be linked again.
    pub attribs: &'static [ShcAttrib],
    pub declared: &'static [ShcAttribBinding],
    pub layout_at_link: u8,
    /// The GC7000 register wiring and constant file. Per row, not per source:
    /// `ShcViv::vs_reg_of_in` is filled by a link, so it belongs to the
    /// program the source was linked into.
    #[cfg(feature = "gpu-vivante")]
    pub viv: ShcViv,
}

// SAFETY: the only pointers a row holds are `ShcViv`'s constant file, and a
// generated table defines those as immutable statics the row points at.
unsafe impl Sync for ShcPrecompiledRow {}

/// Pad a generated varying list to the fixed array of [`ShcShader`].
pub const fn pad_varyings<const N: usize>(v: [ShcVarying; N]) -> [ShcVarying; 16] {
    let mut out = [ShcVarying::ZERO; 16];
    let mut i = 0;
    while i < N {
        out[i] = v[i];
        i += 1;
    }
    out
}

/// Pad a generated register list to the fixed array of [`ShcViv`].
///
/// Beside `pad_attribs`/`pad_varyings` rather than in the generated table,
/// because `src/vivante/internal.rs` uses it and the clear shaders must
/// exist in a build that carries no table at all.
#[cfg(feature = "gpu-vivante")]
pub const fn pad_io<const N: usize>(io: [ShcVivIo; N]) -> [ShcVivIo; SHC_VIV_MAX_IO] {
    let mut out = [ShcVivIo::ZERO; SHC_VIV_MAX_IO];
    let mut i = 0;
    while i < N {
        out[i] = io[i];
        i += 1;
    }
    out
}

/// Pad a generated attribute list to the fixed array of [`ShcShader`].
pub const fn pad_attribs<const N: usize>(a: [ShcAttrib; N]) -> [ShcAttrib; 16] {
    let mut out = [ShcAttrib::ZERO; 16];
    let mut i = 0;
    while i < N {
        out[i] = a[i];
        i += 1;
    }
    out
}

#[cfg(test)]
mod key_tests {
    use super::*;

    /// The target part of a key: the classes the 2-bit field held keep the
    /// values they always had (so every row of the tables keeps its key),
    /// a one-channel class keeps red's mask bit only, and the sRGB class --
    /// every mask but all-off, the ISP's -- reads back as itself with its
    /// mask, on codes no other class or integer target has.
    #[test]
    fn srgb_keys_are_their_own_and_the_old_keys_are_unchanged() {
        let blends = [
            SHC_BLEND_KEY_REPLACE,
            shc_blend_key(SHC_BF_SRC_ALPHA, SHC_BF_INV_SRC_ALPHA, SHC_BF_ONE, SHC_BF_ZERO, 0, 0),
            shc_blend_key(
                SHC_BF_ONE,
                SHC_BF_ONE,
                SHC_BF_CONST_ALPHA,
                SHC_BF_INV_CONST_ALPHA,
                SHC_BLEND_MAX,
                SHC_BLEND_MAX,
            ),
        ];
        let mut others = std::collections::BTreeSet::new();
        let mut srgb = std::collections::BTreeSet::new();
        for b in blends {
            for off in 0..0xfu32 {
                for cls in [SHC_RT_RGBA8, SHC_RT_F16X4] {
                    let k = b | shc_blend_key_target(cls, off);
                    assert_eq!(k, b | shc_blend_key_mask_off(off) | shc_blend_key_rt(cls), "class {cls} off {off:#x}");
                    assert_eq!((shc_blend_key_class(k), shc_blend_key_masked(k)), (cls, off));
                    others.insert(k);
                }
                for cls in [SHC_RT_F16, SHC_RT_F32] {
                    let k = b | shc_blend_key_target(cls, off);
                    assert_eq!(
                        k,
                        b | shc_blend_key_mask_off(off & 1) | shc_blend_key_rt(cls),
                        "class {cls} off {off:#x}"
                    );
                    assert_eq!((shc_blend_key_class(k), shc_blend_key_masked(k)), (cls, off & 1));
                    others.insert(k);
                }
                let k = b | shc_blend_key_target(SHC_RT_SRGB, off);
                assert_eq!((shc_blend_key_class(k), shc_blend_key_masked(k)), (SHC_RT_SRGB, off), "sRGB off {off:#x}");
                assert_eq!(ShcIntRt::of_key(k), None, "not an integer target's");
                srgb.insert(k);
            }
        }
        /* integer targets' keys: replace only, any mask */
        for channels in [1, 2, 4] {
            for bits in [8, 16, 32] {
                for signed in [false, true] {
                    for off in 0..0xfu32 {
                        others.insert(
                            shc_blend_key_int_rt(ShcIntRt { channels, bits, signed }) | shc_blend_key_mask_off(off),
                        );
                    }
                }
            }
        }
        assert_eq!(srgb.len(), blends.len() * 15);
        assert!(srgb.is_disjoint(&others), "an sRGB key is no other target's");
        /* the encoded key of several sRGB attachments: the sRGB class, no
         * blend's and no other target's */
        let enc = SHC_BLEND_KEY_SRGB_ENCODED;
        assert_eq!((shc_blend_key_class(enc), shc_blend_key_masked(enc), enc & 0x3ff_ffff), (SHC_RT_SRGB, 0, 0));
        assert_eq!(ShcIntRt::of_key(enc), None);
        assert!(!srgb.contains(&enc) && !others.contains(&enc));
        /* the tag: the alpha mask bit on a one-channel class */
        assert_eq!(shc_blend_key_target(SHC_RT_SRGB, 0), 1 << 29 | SHC_RT_F16 << 30);
        assert_eq!(shc_blend_key_target(SHC_RT_SRGB, 0b1000), 1 << 29 | 3 << 30);
        assert_eq!(shc_blend_key_target(SHC_RT_SRGB, 0b0101), 0b101 << 26 | 1 << 29 | SHC_RT_F16 << 30);
    }
}
