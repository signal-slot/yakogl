// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The boundary between the GL core and a GPU command backend (`backend.h`):
//! the contract itself is `yakogl-core`'s (src/core/backend.rs: [`GlesDraw`],
//! [`YakoglBackend`], the core's view of the table), re-exported here whole.
//! What is here is what names the GPU's back end: the table this build links
//! as [`g_backend`], and the answers that are not entries of the table.

pub use yakogl_core::backend::*;

/// The GPU backend of this build (`extern const struct yakogl_backend
/// *g_backend;`): the one the GPU feature selected, exactly one per build as
/// in the C (`-DYAKOGL_GPU_VIVANTE`). `yakogl-core` declares the symbol and
/// reads it. A host-test build has its null one instead (re-exported above):
/// the PowerVR table would pull the driver's C command generators into every
/// test binary, and a test installs its own table.
#[cfg(all(not(feature = "host-test"), feature = "gpu-powervr"))]
#[no_mangle]
pub static mut g_backend: *const YakoglBackend = &crate::pvr::backend::yakogl_backend_pvr;

/// The GPU backend of this build; see above.
#[cfg(all(not(feature = "host-test"), feature = "gpu-vivante"))]
#[no_mangle]
pub static mut g_backend: *const YakoglBackend = &crate::vivante::backend::yakogl_backend_vivante;

/// The V3D table a `gpu-v3d` build links as `g_backend`: the Raspberry Pi
/// 4's 4.2 table, or with `gpu-v3d71` (which implies `gpu-v3d`) the Pi 5's
/// 7.1 table (docs/notes/v3d71-gl-table.md section 4). Also in a host-test
/// build, where `g_backend` starts null, so a test can see the pick.
#[cfg(all(feature = "gpu-v3d", not(feature = "gpu-v3d71")))]
pub use crate::v3d::backend::yakogl_backend_v3d as v3d_table;
/// The V3D table a `gpu-v3d` build links as `g_backend`; see above.
#[cfg(feature = "gpu-v3d71")]
pub use crate::v3d::table71::yakogl_backend_v3d71 as v3d_table;

/// The GPU backend of this build; see above.
#[cfg(all(not(feature = "host-test"), feature = "gpu-v3d"))]
#[no_mangle]
pub static mut g_backend: *const YakoglBackend = &v3d_table;

/// The GPU backend of this build; see above.
#[cfg(all(not(feature = "host-test"), feature = "gpu-mali"))]
#[no_mangle]
pub static mut g_backend: *const YakoglBackend = &crate::mali::backend::yakogl_backend_mali;

/// Does this build's backend sample GL_LUMINANCE, GL_ALPHA and
/// GL_LUMINANCE_ALPHA textures stored narrow ([`GLES_TEXFMT_L8`] and the
/// others)? Every GPU does: the PowerVR and the GC7000 unless a `test-knobs`
/// build has selected their RGBA8 arm (`pvr_debug_set_narrow_la(0)`,
/// `gc_debug_set_narrow_la(0)`, gl_test 132); the V3D always, as the TMU's R8
/// and RG8 with a swizzle (Mesa's L8_UNORM, A8_UNORM and L8A8_UNORM rows;
/// the V3D's `texture::tmu_format`).
pub fn narrow_la_texels() -> bool {
    #[cfg(feature = "gpu-vivante")]
    {
        crate::vivante::backend::narrow_la_on()
    }
    #[cfg(feature = "gpu-v3d")]
    {
        true
    }
    #[cfg(feature = "gpu-powervr")]
    {
        crate::pvr::backend::narrow_la_on()
    }
    /* The Mali samples nothing yet (`mali::backend::SAMPLED_TEXFMTS`). */
    #[cfg(feature = "gpu-mali")]
    {
        false
    }
}

/// Will this build's backend sample the depth its jobs rendered for GL
/// object `id` (a depth texture's [`GlesDraw::depth_id`] form, `w` x `h` at
/// its level 0) from its own depth buffer at the next draw, instead of the
/// texels? Asked by the GL core right before a draw that samples a depth
/// texture whose rendered depth is newer than its texels
/// (`gl::texture::depth_for_draw`). True: the GL core does not resolve the
/// depth into the texels (no CPU detile of the buffer, and no copy of the
/// texels for the texture unit) and gives the draw's binding
/// [`GlesTextureBind::depth_id`] `id`; the texels stay stale until a CPU
/// read or write of them resolves them, as before. False: the GL core
/// resolves as before ([`depth_resolve`]).
///
/// The caller has submitted the kick that rendered the depth ([`flush`])
/// so that the backend's record of what that job stored is complete; the
/// answer is a reading of that record, never a submit or a wait of its own.
///
/// The V3D's answer (`v3d_depth_sampled`): yes when the buffer owned by
/// `id` holds stored depth of that size, single-sampled. The PowerVR's
/// (`pvr_depth_sampled`): yes when the buffer owned by `id` holds depth a
/// submitted kick stored, single-sampled, at that size; the TPU reads the
/// ISP's packed D24S8 as X8U24 (docs/notes/pvr-depth-sample.md). The
/// Mali's (`mali_depth_sampled`): yes when the attachment pair's linear
/// D24S8 buffer holds the depth a submitted frame stored, at that size, on
/// a row stride its texture unit reads; the draw's texture reads it as
/// Z24X8 UNORM, as panfrost samples a depth resource and as the Mali's own
/// depth preload reads the same buffer. The GC7000 answers yes for a Live,
/// row-linear depth plane that covers the texture
/// (`vivante::depth_sample::gc_depth_sampled`): its product default, dtpu
/// mode 4, samples the surface in place as D24X8 behind a texture-cache
/// flush (gl_test `dtpu` verdict code 3 with check 7 failing, measured on the
/// Armadillo-X2; docs/notes/gc-depth-sample-wire.md). Its test knob also
/// selects mode 0 (the CPU resolve), modes 1 and 2 (in place, no flush) and
/// mode 3 (an RS copy the backend records before the draw, outcome (b).1).
/// Not an entry of
/// the table: the backends with an answer are named here, as
/// `DEPTH_ONLY_TARGETS` and `narrow_la_texels` name theirs, and the host
/// tests' mock tables (`testutil`) keep the resolve. Each answers only
/// while it is initialised, which it is only under its own table: the GL
/// suite runs with a mock table on every GPU build, and the answer there is
/// no. (The functions read their backend's state alone, so a test binary of
/// the GL core on the mock table links without the C job builders.)
pub fn samples_rendered_depth(id: u32, w: u32, h: u32) -> bool {
    #[cfg(feature = "gpu-v3d")]
    {
        crate::v3d::backend::v3d_depth_sampled(id, w, h)
    }
    #[cfg(feature = "gpu-powervr")]
    {
        crate::pvr::backend::pvr_depth_sampled(id, w, h)
    }
    #[cfg(feature = "gpu-vivante")]
    {
        crate::vivante::depth_sample::gc_depth_sampled(id, w, h)
    }
    #[cfg(feature = "gpu-mali")]
    {
        crate::mali::backend::mali_depth_sampled(id, w, h)
    }
    #[cfg(not(any(feature = "gpu-v3d", feature = "gpu-powervr", feature = "gpu-vivante", feature = "gpu-mali")))]
    {
        let _ = (id, w, h);
        false
    }
}

/// May the GL core leave a depth texture laid out with no pixels without its
/// R32F storage until something reads or writes its texels
/// (`gl::texture::ensure_storage`, docs/notes/v3d-depth-storage.md)? Only
/// where a draw samples rendered depth from the backend's own buffer
/// ([`samples_rendered_depth`]): the V3D and the PowerVR, while
/// initialised (`v3d_defers_depth_storage`, `pvr_defers_depth_storage`).
/// Everywhere else a draw samples the texels, resolved into them on the
/// CPU, and the storage is allocated at once as before. Not an entry of the
/// table, as [`samples_rendered_depth`] is not.
pub fn defers_depth_storage() -> bool {
    #[cfg(feature = "gpu-v3d")]
    {
        crate::v3d::backend::v3d_defers_depth_storage()
    }
    #[cfg(feature = "gpu-powervr")]
    {
        crate::pvr::backend::pvr_defers_depth_storage()
    }
    #[cfg(not(any(feature = "gpu-v3d", feature = "gpu-powervr")))]
    {
        false
    }
}

/// The GL core is about to read or write the texels of the 2D texture `b`
/// describes on the CPU: a backend that left level 0 of a render target in
/// its own image writes it into the storage first. The V3D's lazy raster
/// store (`v3d_storage_current`, docs/notes/v3d-lazy-raster.md): its jobs
/// store a sampled render target's render image alone. The GC's lazy TILED
/// shadow (`vivante::storage`, W10; nothing makes one yet) is written back
/// by its resolve engine. Not an entry of the table, as
/// [`samples_rendered_depth`] is not: the backends with work to do are named
/// here, and each does nothing unless it is initialised and holds such an
/// image (the mock tables of the host tests never initialise one).
pub fn storage_current(b: &GlesTextureBind) {
    #[cfg(feature = "gpu-v3d")]
    crate::v3d::backend::v3d_storage_current(b);
    #[cfg(feature = "gpu-vivante")]
    crate::vivante::storage::gc_storage_current(b);
    #[cfg(not(any(feature = "gpu-v3d", feature = "gpu-vivante")))]
    let _ = b;
}
