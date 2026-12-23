// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The panthor build offers 4x framebuffer objects: the library this crate
//! links is built with the `msaa-fbo` feature (Cargo.toml beside this file),
//! so the Mali table's `max_samples`, which the GL core reads for
//! GL_MAX_SAMPLES and glRenderbufferStorageMultisample (src/gl/msaa.rs), is 4.
//! Without the feature it is 0 and gl_test 228 negapi_readpix_fmt skips its
//! multisample step on the board (tools/cts/log/2026-12-11-t6-sweep-750dec0b).
//!
//! The allocation of a 4x renderbuffer, its draw into the sample store and
//! the resolve are host-tested on the same table through the GL API by
//! tests/es3_msaa_mali.rs (its `msaa-fbo` row); this test pins only that
//! the board build is that build.
//!
//!   cargo test -p yakogl-mali-panthor --test msaa_fbo

#[test]
fn the_panthor_build_reports_four_samples() {
    assert_eq!(
        yakogl::mali::backend::yakogl_backend_mali.max_samples,
        4,
        "yakogl-mali-panthor links the library without `msaa-fbo`: glRenderbufferStorageMultisample is refused"
    );
}
