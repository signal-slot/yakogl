// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arch-7 frame builder (src/mali/jm/) against `pf_tri`'s hand-built
//! frame (src/tri.rs, src/frame.rs), byte for byte: jm builds the same
//! triangle (tests/jm_tri_frame.rs) from the inputs a GL draw gives every arch's builder
//! (src/mali/draw.rs: the GL state, the vertex buffers, the target) and the
//! two programs' records as Mesa 26.2.1's Bifrost compiler describes the
//! committed shaders (src/tri_shaders.rs), at the same addresses.
//!
//! One placement differs, and the test states it: Mesa puts the varying
//! buffers in a GPU-only pool (`invisible_pool`,
//! src/gallium/drivers/panfrost/pan_cmdstream.c:2556-2570), and jm takes
//! them from a second arena for it, where `pf_tri` has them in its
//! descriptor buffer. The test lays that arena over `pf_tri`'s range for
//! them, so every address, and so every pointer, is the same; jm's
//! descriptor buffer holds zeros there, as `pf_tri`'s does (the GPU writes
//! the varyings).
//!
//! `cargo test -p yakogl-mali-panfrost --test jm_tri`

use yakogl_mali_panfrost::bundle::Bundle;
use yakogl_mali_panfrost::tri::{self, Addrs, HEAP_BYTES};

mod jm_programs;
mod jm_tri_frame;

/// `pf_tri`'s host addresses (src/tri.rs tests).
fn addrs() -> Addrs {
    Addrs {
        desc: 0xf7fe_0000,
        code: 0xf7ff_c000,
        color: 0xf7ff_0000,
        heap: yakogl_mali_panfrost::frame::HeapRange { base: 0xf800_0000, size: HEAP_BYTES },
        tiler_features: 0x209,
    }
}

#[test]
fn jm_builds_pf_tri_s_frame() {
    let a = addrs();
    let want = tri::build(&a, &Bundle::mesa_tri()).unwrap();
    let region = |name: &str| want.desc.region(name).unwrap_or_else(|| panic!("pf_tri has no region {name}"));
    let have = jm_tri_frame::build(&a, &want);

    /* each of pf_tri's regions, by name: the same address and bytes */
    for (name, at, mine) in &have.regions {
        let (gpu, bytes) = region(name);
        assert_eq!(*at, gpu, "{name}: address");
        assert_eq!(&mine[..], bytes, "{name}: bytes");
    }
    assert_eq!(have.tiler_context, Some(region("tiler context").0));
    /* the whole buffer: nothing else written, nothing placed elsewhere */
    assert_eq!(have.desc, want.desc.bytes, "the descriptor buffer");
    assert_eq!(have.vertex_tiler, want.idvs_job);
    assert_eq!(have.fragment, want.fragment_job);
}
